"""One trusted host, one durable journal. No direct business writes or ambient authority."""
from dataclasses import dataclass
from enum import IntEnum
import fcntl
import hashlib
import json
import os
import stat
import time
import uuid


class Refused(ValueError):
    pass


def need(ok, cause):
    if not ok:
        raise Refused(cause)


def pack(x):
    return json.dumps(x, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def seal(x):
    return sha(pack(x))


def safe_dir(path):
    need(path.is_absolute() and path.resolve(strict=True) == path, "indirect directory")
    st = path.stat()
    need(stat.S_ISDIR(st.st_mode) and st.st_uid == os.getuid() and not st.st_mode & 0o077,
         "nonprivate directory")


def regular(path, flags):
    safe_dir(path.parent)
    fd = os.open(path, flags | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    st = os.fstat(fd)
    if not (stat.S_ISREG(st.st_mode) and st.st_nlink == 1 and st.st_uid == os.getuid()):
        os.close(fd)
        raise Refused("nonprivate evidence")
    return fd


def read_bytes(path, maximum=4_000_000):
    with os.fdopen(regular(path, os.O_RDONLY), "rb") as src:
        body = src.read(maximum + 1)
    need(len(body) <= maximum, "excessive evidence")
    return body


def decode(raw):
    def unique(pairs):
        obj = dict(pairs)
        need(len(obj) == len(pairs), "ambiguous evidence")
        return obj

    def invalid(_):
        raise Refused("non-finite evidence")

    return json.loads(raw, object_pairs_hook=unique, parse_constant=invalid)


def read(path):
    return decode(read_bytes(path))


def store(path, value, *, replace=False):
    """Only the holder of the host lock can replace the journal."""
    payload = value if type(value) is bytes else pack(value)
    safe_dir(path.parent)
    tmp = path.parent / (".pending-" + uuid.uuid4().hex)
    with os.fdopen(regular(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL), "wb") as out:
        out.write(payload)
        out.flush()
        os.fsync(out.fileno())
    if replace:
        os.replace(tmp, path)
    else:
        os.link(tmp, path, follow_symlinks=False)
        tmp.unlink()
    fd = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


class Route(IntEnum):
    HOLD = 0
    ATTACH = 1
    CONSUME = 2
    REPLACE = 3


def recovery(dead, bound, same_writer, live, committed, absent):
    """dead describes the old controller. live describes the developer."""
    if any(type(x) is not bool for x in (dead, bound, same_writer, live, committed, absent)):
        return Route.HOLD
    if not (dead and bound and same_writer) or (committed and absent):
        return Route.HOLD
    if live:
        return Route.ATTACH
    if committed:
        return Route.CONSUME
    return Route.REPLACE if absent else Route.HOLD


@dataclass(frozen=True)
class Permit:
    plan: str
    root: str
    domain: str
    actor: str
    expires: int
    enabled: bool = True
    audit: bool = True


def authorize(pinned, now, observed):
    need(type(observed) is Permit and type(pinned) is Permit and observed == pinned and
         observed.enabled is True and observed.audit is True and type(observed.expires) is int and
         type(now) is int and 0 < now < observed.expires and
         all(type(x) is str and x.strip() for x in
             (observed.plan, observed.root, observed.domain, observed.actor)), "authority missing")


def batch(frozen, deliveries):
    """Never take a count, prefix, duplicated ID or proper subset for coverage."""
    return (bool(frozen) and all(type(x) is str and x for x in frozen)
            and len(set(frozen)) == len(frozen) and set(deliveries) == set(frozen)
            and all(v is True for v in deliveries.values()))


def disposition(*, required, personal, alternative):
    return "PERSON" if required is True and personal is True and alternative is False else "OPEN"


# No automatic restart from an empty directory. Every change uses the current
# grant, the expected predecessor digest and a stable installation lock.
def initialize(folder, grant, baseline):
    safe_dir(folder)
    authorize(grant, time.time_ns(), grant)
    need(not any(folder.iterdir()), "refuse to initialize an occupied journal")
    store(folder / "lock", b"")
    start = dict(seq=0, scope=seal(vars(grant)), active=baseline, previous=baseline,
                 high=0, spends=[], pending=None, stage="enrolled", events=[])
    store(folder / "journal", start)
    return seal(start)


def digest_id(ref):
    return (type(ref) is str and len(ref) == 64 and ref != "0" * 64
            and all(c in "0123456789abcdef" for c in ref))


def advance(s, event, ref, proof):
    """Pure validated successor. An unknown operation stays pending until reconciliation."""
    need(digest_id(ref), "unbound event")
    n = s["seq"] + 1
    t = {**s, "seq": n}
    if event == "reserve":
        need(s["pending"] is None and ref not in s["spends"] and len(s["spends"]) < 24,
             "spent, pending or over budget")
        t.update(pending=ref, spends=[*s["spends"], ref])
    elif event == "settle":
        need(s["pending"] == ref and proof.get("observed") is True
             and set(proof) == {"evidence", "observed"} and digest_id(proof.get("evidence")),
             "unreconciled")
        t.update(pending=None)
    elif event == "attach":
        need(s["pending"] == ref and recovery(**proof) == Route.ATTACH, "cannot take over")
    elif event == "trial":
        need(s["pending"] is None and s["stage"] in ("enrolled", "restored")
             and proof.get("checked") == ref and proof.get("prior") == s["active"], "bad stage")
        t.update(previous=s["active"], active=ref, stage="trial", high=n)
    elif event == "restore":
        need(s["stage"] == "trial" and s["previous"] == ref and proof.get("compatible") == ref,
             "no safe rollback")
        t.update(active=ref, stage="restored", high=n)
    elif event == "publish":
        need(s["stage"] == "trial" and s["active"] == ref and s["pending"] is None
             and proof.get("verified") == ref and type(proof.get("generation")) is int
             and proof["generation"] == s["high"], "not verified for current release")
        t.update(stage="active", high=n)
    else:
        raise Refused("unknown operation")
    t.update(events=[*s["events"], dict(seq=n, event=event, ref=ref, previous=seal(s),
                                        proof=seal(proof))])
    return t


class Journal:
    """Authority and last witnessed head are supplied by the outside supervisor."""
    def __init__(self, folder, grant, current):
        self.folder, self.grant, self.current = folder, grant, current

    def access(self, head, event=None, ref=None, **proof):
        authorize(self.grant, time.time_ns(), self.current())
        with os.fdopen(regular(self.folder / "lock", os.O_RDWR), "r+b") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            s = read(self.folder / "journal")
            need(s["scope"] == seal(vars(self.grant)) and seal(s) == head, "stale head")
            if event is not None:
                s = advance(s, event, ref, proof)
                authorize(self.grant, time.time_ns(), self.current())
                store(self.folder / "journal", s, replace=True)
            authorize(self.grant, time.time_ns(), self.current())
            return s


def release_file(folder, digest):
    need(type(digest) is str and len(digest) == 64
         and set(digest) <= set("0123456789abcdef"), "bad image coordinate")
    path = folder / digest
    data = read_bytes(path)
    need(sha(data) == digest, "mixed or changed release")
    return decode(data)
