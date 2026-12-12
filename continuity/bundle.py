"""Immutable, installer-approved, inert data. No loader, URI or command parser."""

from __future__ import annotations

import hashlib
import json
import os
import stat
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable

SLOTS = ("workbench", "infrastructure", "workflow", "optimizer")


class Unsafe(Exception):
    """Untrusted storage or a broken invariant. Never expose external details."""


def require(condition: bool) -> None:
    if not condition:
        raise Unsafe()


def encode(value: object) -> bytes:
    return json.dumps(value, ensure_ascii=True, separators=(",", ":"), sort_keys=True,
                      allow_nan=False).encode("ascii")


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def digest(*parts: object) -> str:
    """Canonical digest of JSON coordinates. Objects must use string field names."""
    def validate(item: object) -> None:
        if type(item) in (tuple, list):
            for x in item:
                validate(x)
        elif type(item) is dict:
            for k, v in item.items():
                require(type(k) is str)
                validate(v)
        else:
            require(item is None or type(item) in (str, bool, int))

    validate(parts)
    return sha(encode(parts))


@dataclass(frozen=True, slots=True, repr=False)
class Bundle:
    workbench: bytes
    infrastructure: bytes
    workflow: bytes
    optimizer: bytes
    hashes: tuple[str, ...] = field(init=False)
    key: str = field(init=False)

    def __post_init__(self) -> None:
        require(all(type(x) is bytes and x for x in self.values))
        hashes = tuple(sha(x) for x in self.values)
        object.__setattr__(self, "hashes", hashes)
        object.__setattr__(self, "key", digest("four-slots-v1", dict(zip(SLOTS, hashes, strict=True))))

    @property
    def values(self) -> tuple[bytes, ...]:
        return tuple(getattr(self, name) for name in SLOTS)


def identity(info: os.stat_result) -> tuple[int, int]:
    return info.st_dev, info.st_ino


def _open(path: Path) -> int:
    """Pin every directory component. The host supplies an existing 0700 leaf."""
    require(isinstance(path, Path) and path.is_absolute() and ".." not in path.parts)
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    fd = os.open("/", flags)
    try:
        for part in path.parts[1:]:
            child = os.open(part, flags, dir_fd=fd)
            os.close(fd)
            fd = child
        info = os.fstat(fd)
        require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700)
        return fd
    except BaseException:
        os.close(fd)
        raise


class Private:
    """All data access is relative to a checked descriptor, with fixed leaf names."""

    def __init__(self, path: Path):
        self.path = path
        self.fd = _open(path)
        self.identity = identity(os.fstat(self.fd))

    def __enter__(self) -> Private:
        return self

    def __exit__(self, *args: object) -> None:
        os.close(self.fd)

    def verify(self) -> None:
        with Private(self.path) as current:
            require(current.identity == self.identity)

    def info(self, name: str) -> os.stat_result | None:
        require(name and name not in (".", "..") and "/" not in name)
        try:
            info = os.stat(name, dir_fd=self.fd, follow_symlinks=False)
        except FileNotFoundError:
            return None
        modes = (0o400, 0o600) if name == ".writing" else (0o400,)
        require(stat.S_ISREG(info.st_mode) and info.st_uid == os.geteuid()
                and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) in modes)
        return info

    def read(self, name: str, size: int | None = None) -> bytes:
        info = self.info(name)
        require(info is not None and (size is None or info.st_size == size))
        flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
        with os.fdopen(os.open(name, flags, dir_fd=self.fd), "rb") as fp:
            require(identity(os.fstat(fp.fileno())) == identity(info))
            value = fp.read(info.st_size + 1)
        require(len(value) == info.st_size and identity(self.info(name)) == identity(info))
        return value

    def replace(self, name: str, data: bytes) -> None:
        """Install one synced private file. A torn scratch file is never an input."""
        self.verify()
        scratch = ".writing"
        if self.info(scratch) is not None:
            os.unlink(scratch, dir_fd=self.fd)
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
        with os.fdopen(os.open(scratch, flags, 0o600, dir_fd=self.fd), "wb") as fp:
            fp.write(data)
            fp.flush()
            os.fchmod(fp.fileno(), 0o400)
            os.fsync(fp.fileno())
            require(identity(os.fstat(fp.fileno())) == identity(self.info(scratch)))
        self.rename(scratch, name)

    def rename(self, source: str, dest: str) -> None:
        self.verify()
        require(self.info(source) is not None)
        self.info(dest)
        os.replace(source, dest, src_dir_fd=self.fd, dst_dir_fd=self.fd)
        os.fsync(self.fd)


def slot_name(bundle: Bundle, name: str) -> str:
    # One immutable physical copy per tuple and role. A corrupt staged slot
    # must never damage a predecessor or an independent, equal-content option.
    require(name in SLOTS)
    return f"slot-{bundle.key}-{name}-{bundle.hashes[SLOTS.index(name)]}"


def stage(directory: Private, bundle: Bundle, staged: Callable[[str], None]) -> None:
    require(bundle == Bundle(*bundle.values))
    for slot, value in zip(SLOTS, bundle.values, strict=True):
        name = slot_name(bundle, slot)
        if directory.info(name) is None:
            directory.replace(name, value)
        require(directory.read(name, len(value)) == value)
        staged(slot)


def load(directory: Private, bundle: Bundle) -> Bundle:
    directory.verify()
    parts = (directory.read(slot_name(bundle, slot), len(value))
             for slot, value in zip(SLOTS, bundle.values, strict=True))
    actual = Bundle(*parts)
    require(actual == bundle)
    return actual
