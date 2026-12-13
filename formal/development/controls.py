"""Destructive *in-memory* substitutions. Never modify, resume or sign a trial."""
from copy import deepcopy
import os
from pathlib import Path
import sys
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ledger import Refused, need, read  # noqa: E402
import post  # noqa: E402

ZERO = "0" * 64
CHANGES = [
    ("interrupted/incomplete", "address", ZERO),
    ("interrupted/incomplete", "members", {}),
    ("interrupted/incomplete", "version", 7),
    ("consumer/ack", "result.evidence.mode", "firstOnly"),
    ("consumer/ack", "result.evidence.actual", ZERO),
    ("consumer/ack", "result.evidence.ablation", ZERO),
    ("current/ack", "result.evidence.reads", 0),
    ("fresh/ack", "result.evidence.members", {}),
    ("rollback/ack", "result.old", ZERO),
    ("screen/ack", "mode", "serve"),
    ("current.exit", "time", 0),
    ("current.exit", "pid", -1),
    ("current.exit", "code", False),
    ("current.exit", "policy", ZERO),
    ("end", "receipt", ZERO),
    ("absent", "parent", 2),
    ("absent", "origin", 2),
    ("absent", "witness", 1),
    ("absent", "session", -1),
    ("absent", "plan", ZERO),
    ("absent", "at", 0),
    ("upgrade", "staleRejected", False),
    ("upgrade", "active", ZERO),
    ("upgrade", "generations", [8, 7, 8, 9]),
    ("worker.exit", "parent", 1),
    ("native/exercise/audit.json", "claims", 2),
    ("ac/released", "task", ZERO),
    ("ac/attached", "controller", 1),
    ("ac/workspace/developer/challenge", "nonce", ZERO),
    ("ac/workspace/developer/developed", "writer", 1),
    ("controller-start", "code", 0),
    ("receipt-5", "before", ZERO),
    ("optimization", "mode", "firstOnly"),
    ("ledger/journal", "spends", []),
    ("binding", "root", ZERO),
    ("plan", "permission", "revoked"),
    ("fixture", "seed", -1),
]


def handover_changes(run):
    first = read(run / "controller-start")
    second = read(run / "controller-attach")
    dev = "ac/workspace/developer/"
    status = read(run / "native/exercise/legacy.json")["status"]
    return [
        ("controller-attach", "code", False),
        ("controller-start", "code", -9.0),
        ("controller-attach", "time", float(second["time"])),
        (dev + "exit0", "code", False),
        (dev + "exit0", "log", ZERO),
        (dev + "engine0", "command", ZERO),
        (dev + "engine0", "pid", 1),
        ("ac/attached", "time", second["time"]),
        ("succession", "at", first["time"]),
        (dev + "accepted", "writer", float(first["writer"])),
        ("end", "pid", float(read(run / "worker.exit")["pid"])),
        ("exam", "checked.examples", float(read(run / "exam")["checked"]["examples"])),
        (dev + "developed", "attempt", False),
        (dev + "engine0", "time", first["time"]),
        ("native/exercise/legacy.json", "status", 501 if status == 500 else 500),
        (dev + "exit0", "hash", ZERO),
        (dev + "engine0", "writer", float(first["writer"])),
        ("ac/attached", "controller", float(second["pid"])),
    ]


def check(run, predicate):
    need(predicate()["deletedSourceFails"] is True, "no positive control")
    accepted = []
    changes = CHANGES + handover_changes(run)
    for name, path, bad in changes:
        target = run / name
        alternate = deepcopy(read(target))
        fields = path.split(".")
        cursor = alternate
        for key in fields[:-1]:
            cursor = cursor[key]
        old = cursor[fields[-1]]
        need(type(old) is not type(bad) or old != bad, "ineffective negative")
        cursor[fields[-1]] = bad

        def changed(p, alternate=alternate, target=target):
            return alternate if p == target else read(p)

        with patch.object(post, "read", changed), patch.object(post.host, "read", changed):
            try:
                predicate()
            except Refused:
                pass
            else:
                accepted.append([name, path])
    need(not accepted, f"unrecognized evidence substitutions {accepted!r}")
    return dict(total=len(changes), incorrect=accepted)


def archived():
    # Explicit offline audit at the recorded observation time, never a
    # current authorization. No completion files are written by this utility.
    import json
    from ledger import seal
    run = Path(sys.argv[1]).resolve(strict=True)
    need(run.parent == Path(__file__).resolve().parents[2] / "target" and
         run.name.startswith("ad-") and not (run / "pg/postmaster.pid").exists(), "archived run only")
    end, plan, db, fixture, worker, absent = [read(run / k) for k in
                                             ("complete", "plan", "database", "fixture", "worker.exit", "absent")]
    need(seal(plan) == end["plan"] == absent["plan"], "input plan")
    with patch.object(post, "time", SimpleNamespace(time_ns=lambda: end["at"])):
        def verify():
            return post.verify(run, db, plan, fixture, worker, absence=absent)
        print(json.dumps(dict(archived=plan["revision"], controls=check(run, verify),
                              reader=os.getpid())))


if __name__ == "__main__":
    archived()
