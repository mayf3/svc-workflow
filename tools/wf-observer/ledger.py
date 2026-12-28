"""Read only selected WEC metadata from a stable prefix of an append-only file."""

import hashlib
import json
import os
from pathlib import Path
import re
import stat


_KINDS = {"attempt_planned", "run_delivered", "readback_checked"}
_FIELDS = set(
    "kind workflowInstanceId nodeVisitId dispatchIntentId ownerPrincipalId attemptId "
    "expectedAttemptId expectedGeneration generation requestId atMs agentId category "
    "sessionId reconciliationHandle retryReason status ts result expectedReadbackRevision observedAtMs observationBaseline".split()
)
_OBS = {"kind", "source", "version", "observedAtMs"}
_SIGNALS = {
    b'"target_identity_unavailable"': "target_identity_unavailable",
    b'"instance_detail_unavailable"': "instance_detail_unavailable",
}
# Validate JSON string escapes and UTF-8 even when skipping a payload.
_TOKEN = re.compile(
    rb"""[ \t\r\n]*(
    "(?: [\x20-\x21\x23-\x5b\x5d-\x7f]++ | \\(?:["\\/bfnrt]|u[0-9a-fA-F]{4})
    | [\xc2-\xdf][\x80-\xbf]
    | (?:\xe0[\xa0-\xbf]|[\xe1-\xec\xee-\xef][\x80-\xbf]|\xed[\x80-\x9f])[\x80-\xbf]
    | (?:\xf0[\x90-\xbf]|[\xf1-\xf3][\x80-\xbf]|\xf4[\x80-\x8f])[\x80-\xbf]{2} )*+"
    | [{}\[\],:] | null | true | false | -?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?
)""",
    re.VERBOSE,
)


def _require(condition):
    if not condition:
        raise ValueError("invalid ledger record or unstable prefix")


def _select(line, selected, router=False):
    offset = 0

    def token():
        nonlocal offset
        match = _TOKEN.match(line, offset)
        _require(match)
        offset = match.end()
        return match[1]

    def value(first, depth, fields=None):
        _require(depth < 96)
        if first == b"{":
            data, seen = {}, set()
            key = token()
            if key == b"}":
                return data
            while True:
                _require(key.startswith(b'"'))
                name = json.loads(key)
                _require(name not in seen and token() == b":")
                seen.add(name)
                child = token()
                nested = _OBS if fields is _FIELDS and name == "observationBaseline" else None
                raw = value(child, depth + 1, nested)
                if fields and name in fields:
                    data[name] = raw
                elif fields is _FIELDS and name == "reason":
                    data["signal"] = _SIGNALS.get(child, "other_unavailable")
                sep = token()
                if sep == b"}":
                    return data
                _require(sep == b",")
                key = token()
        if first == b"[":
            item = token()
            if item != b"]":
                while True:
                    value(item, depth + 1)
                    sep = token()
                    if sep == b"]":
                        break
                    _require(sep == b",")
                    item = token()
            return None
        _require(first not in (b"]", b"}", b":", b","))
        return first

    def scalar(raw):
        _require(isinstance(raw, bytes) and len(raw) <= 512)
        return json.loads(raw)

    _require(token() == b"{")
    row = value(b"{", 0, _FIELDS)
    _require(not line[offset:].strip(b" \t\r\n") and "kind" in row)
    kinds, field = ({"deliver"}, "requestId") if router else (_KINDS, "nodeVisitId")
    if scalar(row["kind"]) not in kinds or field not in row or scalar(row[field]) not in selected:
        return None
    signal = row.pop("signal", "other_unavailable")
    baseline = row.pop("observationBaseline", None)
    result = {key: scalar(raw) for key, raw in row.items()}
    if baseline is not None:
        _require(isinstance(baseline, dict))
        result["observationBaseline"] = {key: scalar(raw) for key, raw in baseline.items()}
    if result.get("result") == "unavailable":
        result["signal"] = signal
    return result


def read_ledger(path: Path, visits: set[str], *, router=False) -> list[dict]:
    """Preserve WAL order and prior plans. Allow appends beyond the initial byte extent."""
    if not visits:
        return []
    path = path.absolute()
    _require(all(not p.is_symlink() for p in path.parents))
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        start = os.fstat(fd)
        _require(stat.S_ISREG(start.st_mode))
        rows, digest = [], hashlib.sha256()
        remaining = start.st_size
        while remaining:
            line = stream.readline(min(remaining, 4 * 1024 * 1024))
            _require(line.endswith(b"\n"))
            remaining -= len(line)
            digest.update(line)
            row = _select(line, visits, router)
            if row is not None:
                rows.append(row)
        stream.seek(0)
        remaining, second = start.st_size, hashlib.sha256()
        while remaining:
            part = stream.read(min(remaining, 1024 * 1024))
            _require(part)
            remaining -= len(part)
            second.update(part)
        end = path.lstat()
        _require(
            os.path.samestat(start, end)
            and end.st_size >= start.st_size
            and digest.digest() == second.digest()
        )
    return rows
