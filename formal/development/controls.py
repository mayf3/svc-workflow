"""Destructive *in-memory* substitutions. Never modify, resume or sign a trial."""
from copy import deepcopy
import os
from pathlib import Path
import sys
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ledger import Refused, decode, need, pack, read, read_bytes, seal  # noqa: E402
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
        (dev + "engine0", "time", read(run / "baseline.exit")["time"] - 1000),
        ("baseline.exit", "time", read(run / dev / "engine0")["time"] + 1000),
        ("discovery", "at", read(run / "baseline.exit")["time"]),
        ("discovery", "gap", ZERO),
        (dev + "exit0", "at", second["time"] + 1000),
        (dev + "exit0", "at", first["time"] - 1000),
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
    log = run / "ac/.local/share/chatgpt-local-controller/tasks/5102.log"
    events = [decode(line) for line in read_bytes(log).splitlines()]
    for bad in [0, read(run / "baseline.exit")["time"] // 1_000_000,
                read(run / "controller-attach")["time"] // 1_000_000]:
        need(events[0]["timestamp"] != bad, "ineffective log corruption")
        wrong = pack({**events[0], "timestamp": bad}) + b"\n" + pack(events[1]) + b"\n"

        def changed_log(path, wrong=wrong, log=log):
            return wrong if path == log else read_bytes(path)

        with patch.object(post.checks, "read_bytes", changed_log):
            try:
                predicate()
            except Refused:
                pass
            else:
                accepted.append(["turn.started", bad])
    need(not accepted, f"unrecognized evidence substitutions {accepted!r}")
    return dict(total=len(changes) + 3, incorrect=accepted)


def match_archive(end, negative, database, plan, absence, result, negatives):
    # Only the reader PID differs for a later offline calculation. Recover
    # the live reader from the independently checked session lineage.
    recomputed = {**result, "reviewPid": absence["witness"]}
    need(type(end["at"]) is int and type(database["postgres"]) is str
         and database["postgres"].isdigit() and 160000 <= int(database["postgres"]) < 170000
         and database["plan"] == seal(plan) and plan["created"] < end["at"] < plan["expires"],
         "unknown time or database")
    expected = dict(result=recomputed, version=database["postgres"], at=end["at"], plan=seal(plan),
                    elapsedNs=end["at"] - plan["created"], workerExit=0,
                    disposition="ISOLATED_NATIVE_ACCEPTANCE")
    post.exact(end, expected, "archived completion diverged")
    post.exact(negative, negatives, "archived controls diverged")


def archived():
    # Explicit offline audit at the recorded observation time, never a
    # current authorization. No completion files are written by this utility.
    import json
    run = Path(sys.argv[1]).resolve(strict=True)
    need(run.parent == Path(__file__).resolve().parents[2] / "target" and
         run.name.startswith("ad-") and not (run / "pg/postmaster.pid").exists(), "archived run only")
    end, plan, db, fixture, worker, absent = [read(run / k) for k in
                                             ("complete", "plan", "database", "fixture", "worker.exit", "absent")]
    need(seal(plan) == end["plan"] == absent["plan"], "input plan")
    with patch.object(post, "time", SimpleNamespace(time_ns=lambda: end["at"])):
        def verify():
            return post.verify(run, db, plan, fixture, worker, absence=absent)
        recalculated = verify()
        negatives = check(run, verify)
        match_archive(end, read(run / "negative"), read(run / "service.version"),
                      plan, absent, recalculated, negatives)
        print(json.dumps(dict(archived=plan["revision"], controls=negatives, completion=seal(end),
                              reader=os.getpid())))


if __name__ == "__main__":
    archived()
