"""Replay private publication evidence outside the executing process.

The captured inputs are isolated SQL rows. Trust the pinned collector and
the observer's sealed artifacts. No trust in a detached release projection,
its public graph digest alone, or a successful cron invocation.
"""

from datetime import datetime
import json
import os
import stat
from uuid import UUID

from native.upgrade import verify_upgrade
from partition import SPLIT
from sources import HERE, encode, require, sha


def _private(info, directory=False):
    require(
        info.st_uid == os.getuid()
        and stat.S_IMODE(info.st_mode) == (0o700 if directory else 0o600)
        and (stat.S_ISDIR(info.st_mode) if directory else stat.S_ISREG(info.st_mode))
        and (directory or (info.st_nlink == 1 and 0 < info.st_size <= 131072)),
        "invalid private SQL capture",
    )


def _reopen(local):
    with_dir = os.open(local, os.O_DIRECTORY | os.O_NOFOLLOW | os.O_RDONLY)
    try:
        _private(os.fstat(with_dir), directory=True)
        name = "publication.json"
        _private(os.stat(name, dir_fd=with_dir, follow_symlinks=False))
        fd = os.open(name, os.O_NOFOLLOW | os.O_NONBLOCK | os.O_RDONLY, dir_fd=with_dir)
        with os.fdopen(fd, "rb") as stream:
            before = os.fstat(fd)
            _private(before)
            raw = stream.read(131073)
            after = os.stat(name, dir_fd=with_dir, follow_symlinks=False)
            require(
                os.path.samestat(before, after) and len(raw) == before.st_size == after.st_size
                and before.st_ctime_ns == after.st_ctime_ns and before.st_mtime_ns == after.st_mtime_ns,
                "SQL evidence changed on reopen",
            )
            return raw
    finally:
        os.close(with_dir)


def _instant(text):
    require(type(text) is str, "missing native instant")
    value = datetime.fromisoformat(text.replace("Z", "+00:00"))
    require(value.utcoffset() is not None, "missing offset")
    return value


def _typed(row):
    require(set(row) == {"article", "versions", "receipts"}, "unexpected SQL input")
    a = row["article"]
    require(a["immutable"] is True and all(
        type(a[k]) is int for k in (
            "slot", "cases", "instances", "enrolled", "article_enrolled", "original_graph_version"
        )
    ), "untyped population")
    for v in row["versions"]:
        require(
            v["no_extras"] is True and str(UUID(v["id"])) == v["id"]
            and all(type(v[k]) is int for k in ("number", "roots", "model")),
            "untyped version",
        )
    commands = row["receipts"]
    require(
        len({r["command_id"] for r in commands}) == len(commands)
        and all(str(UUID(r["command_id"])) == r["command_id"] and type(r["separators"]) is int
                and type(r["response_status"]) is int for r in commands),
        "untyped command",
    )


def reconstruct(pair, batch):
    """Derive the projection without reading the worker's release or public fields."""
    require(set(pair) == {"before", "after"}, "missing SQL checkpoint")
    before, after = pair["before"], pair["after"]
    _typed(before)
    _typed(after)
    rows = batch["opened"]
    repair = rows[0] if batch["scenario"] in SPLIT else None
    require(
        verify_upgrade(before, rows[1], repair) is None
        and encode(before["article"]) == encode(after["article"])
        and encode(before["versions"]) == encode(after["versions"][:1]),
        "replaced article baseline",
    )
    final = verify_upgrade(after, rows[1], repair)
    # split-held deliberately observes a pre-existing release in the second
    # domain. It conveys no authority to the blocked first domain.
    require((final is None) == (batch["scenario"] == "held"), "wrong publication cardinality")
    if final is not None:
        (published,) = (r for r in after["receipts"] if r["purpose"] == "oc-v10-publish")
        require(
            _instant(published["response_body"]["published_at"]) == _instant(final["published_at"]),
            "publication instant mismatch",
        )

    build = batch["build"]
    for field, src in (("upgrade_sql_sha256", "upgrade.sql"), ("upgrade_verifier_sha256", "upgrade.py"),
                       ("module_sha256", "__init__.py"), ("upgrade_sha256", "upgrade.rs")):
        require(build[field] == sha((HERE / "native" / src).read_bytes()), "different verifier")
    trace = build["processes"]
    writes = [x for x in trace if x["phase"] == "upgrade"]
    expected = [dict(phase="upgrade", exit=0, rejected_updates=["23000"] * 6)] if final else []
    boundaries = [x["phase"] for x in trace if x["phase"].startswith("upgrade")]
    require(
        encode(writes) == encode(expected) and len(boundaries) >= 2
        and boundaries[0] == boundaries[-1] == "upgrade-sql"
        and all(type(x["exit"]) is int and x["exit"] == 0 for x in trace),
        "missing independent immutability checks",
    )
    return dict(
        snapshots=sha(encode(pair)), projection=final, receipts=len(after["receipts"]),
        immutableRefusals=6 * len(writes),
    )


def read_publication(local, batch):
    raw = _reopen(local)
    pair = json.loads(raw)
    require(encode(pair) == raw, "ambiguous SQL capture")
    return reconstruct(pair, batch)


def match(projection, witness):
    # Bytes distinguish booleans from integers, including in nested fields.
    return encode(projection) == encode(witness["projection"])
