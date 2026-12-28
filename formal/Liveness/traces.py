"""Decode committed PostgreSQL projections to closed Lean expressions.

Only integers, booleans and sequences of integers come from the database.
Action names, row bindings, ordering and expected lifecycle are fixed here.
"""
import hashlib
import json
import os
import re

KINDS = {
    "effect_unknown": "unknown", "effect_observed": "observed",
    "missing_precondition_or_auth": "missing", "trusted_not_executed": "trusted",
}
ACTIONS = {
    "insert": "", "duplicate": ".register", "noProof": ".closeAC 1 0",
    "race": ".claim 1 0 1 true,.claim 1 0 2 true",
    "wrongActor": ".ack 1 1 2", "early": ".takeover 1 2 false", "expired": ".takeover 1 2 true",
    "late": ".ack 1 1 1", "first": ".rewind 1 1", "replay": ".rewind 1 1",
    "retired": ".ack 1 2 2", "reconnect": ".restart", "nextRow": ".register",
    "claimAgain": ".claim 2 0 1 true", "oldRow": ".ack 1 1 1",
    "originalCommand": ".rewind 2 1", "freshCommand": ".rewind 2 2", "stillOpen": ".closeAC 2 1",
    "advance": ".transition", "close": ".closeAC 2 1", "repeatClose": ".closeAC 2 1",
}
OTHERS = {("worker", "caseWake"), ("worker", "lockedPage"), ("dispatch", "tiedPage")}


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def decode(rows, run):
    expected = {(k, a) for k in KINDS for a in ACTIONS} | OTHERS
    observed = {}
    for row in rows:
        require(type(row) is list and len(row) == 4 and row[0] == run, "missing or stale run")
        require(type(row[1]) is str and type(row[2]) is str, "invalid trace label")
        key = row[1], row[2]
        require(key in expected and key not in observed, "unknown or duplicate checkpoint")
        observed[key] = row[3]
    require(observed.keys() == expected, "incomplete native trace")
    require([key for key in observed if key not in OTHERS] == [(k, a) for k in KINDS for a in ACTIONS],
            "lifecycle reordered")
    return observed


def nat(n):
    require(type(n) is int and 0 <= n <= 1024, "invalid count")
    return str(n)


def vector(xs):
    require(type(xs) is list and len(xs) <= 10, "invalid vector")
    return "[" + ",".join(nat(n) for n in xs) + "]"


def state(values):
    require(type(values) is list and len(values) == 9, "bad projection")
    require(all(type(b) is bool for b in values[3:6]), "unknown outcome")
    fields = [nat(x) for x in values[:3]] + [str(b).lower() for b in values[3:6]]
    fields.extend([nat(values[6]), vector(values[7]), nat(values[8])])
    return "⟨" + ",".join(fields) + "⟩"


def checks(observed):
    statements = []
    for kind, ev in KINDS.items():
        actions = []
        for label, action in ACTIONS.items():
            if action:
                actions.append(action)
            rhs = state(observed[kind, label])
            statements.append(f"run .{ev} {{}} [{','.join(actions)}] = {rhs}")
    wakes = nat(observed["worker", "caseWake"])
    statements.append("wakeCount false [.noTarget,.eligible,.restart,.newRow,.eligible] = " + wakes)
    ranks = vector(observed["dispatch", "tiedPage"])
    statements.append("scan 2 4 [0,1,2,3,4,5,6] = " + ranks)
    page = observed["worker", "lockedPage"]
    require(type(page) is list and len(page) == 3, "bad worker page")
    held, count, epoch = map(nat, page)
    statements.append(f"{held} = 256 ∧ {count} = 257 ∧ {epoch} = 1 ∧ "
                      f"(scan {held} 2 (List.range {count})).getLast? = some {held}")
    return "".join(f"example : {s} := by decide\n" for s in statements)


def compare(path, source, lean):
    run = os.environ.get("SVC_LIVENESS_RUN", "")
    require(re.fullmatch("[0-9a-f]{32}", run), "expected fresh SVC_LIVENESS_RUN")
    payload = path.read_bytes()
    rows = [json.loads(line) for line in payload.splitlines()]
    observed = decode(rows, run)
    for broken in [rows[:-1], rows + rows[:1], [["stale", *rows[0][1:]], *rows[1:]],
                   [*rows[:1], [run, "unknown", "unknown", None], *rows[2:]]]:
        try:
            decode(broken, run)
        except ValueError:
            continue
        raise ValueError("invalid trace accepted")
    code = source + "\nopen UnifiedLiveness\nset_option maxRecDepth 2048\n" + checks(observed)
    require(not lean(code), "unexpected trace output")
    return {"run": run, "trace_sha256": hashlib.sha256(payload).hexdigest(),
            "checkpoints": len(rows), "invalid_envelopes_rejected": 4}
