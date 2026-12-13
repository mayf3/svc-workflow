"""Check the complete command/event domains and detached lab handoff against Lean."""
from itertools import product
import json
import re

from lineup_check import literal, flag, symbols
from sources import HERE, encode, require, scratch


def identities(ids):
    from native.history import distinct_identities

    def encode_ids(values):
        token = symbols()
        result = []
        for value in values:
            valid = (type(value) is str and re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", value)
                     and any(c not in "0-" for c in value))
            result.append(token(value) if valid else 0)
        return literal(result)

    cmd, evt = (encode_ids(ids[k]) for k in ("commands", "events"))
    return "Autonomy.recorded " + cmd + " " + evt, distinct_identities(ids)


def native_vectors(ids):
    expr, actual = identities(ids)
    require(actual, "inconsistent primary keys")
    yield "distinct-facts", expr, True
    for table, values in ids.items():
        require(len(values) > 2, "insufficient identity controls")
        samples = ([], [None], ["0" * 32], ["00000000-0000-0000-0000-000000000000"],
                   [*values[:-1], values[0]], [*values[:-1], values[len(values)//2]])
        for changed in samples:
            expr, rejected = identities({**ids, table: changed})
            require(not rejected, "duplicate or missing native identity accepted")
            yield "reused-" + table, expr, False


def start_term(issuer, worker, observed):
    args = [issuer, worker, observed["parent"], observed["session"],
            flag(observed["closedInput"]), flag(observed["sealed"])]
    return "⟨" + ",".join(map(str, args)) + "⟩"


def local_vectors():
    from absence import detached

    for issuer, worker, parent, session, closed, fixed in product(
            (1, 2), (1, 2, 3), (1, 2), (2, 3), (True, False), (True, False)):
        fact = dict(parent=parent, session=session, closedInput=closed, sealed=fixed)
        result = detached(dict(issuer=issuer, pid=worker), fact)
        yield "exit-gate", "Autonomy.detached " + start_term(issuer, worker, fact), result
    u = "00000000-0000-0000-0000-000000000001"
    v = "00000000-0000-0000-0000-000000000002"
    for cmd, evt in product(([u], [v, u], [u, u], [], [True]), repeat=2):
        expr, result = identities({"commands": cmd, "events": evt})
        yield "namespace", expr, result


def observed_vectors(launch, observation, summary, order):
    """A verified tick finishes one *experiment*. No tick alone finishes business."""
    from absence import detached

    worker, issuer = launch["pid"], launch["issuer"]
    for sample in (observation, dict(observation, parent=issuer), dict(observation, session=issuer),
                   dict(observation, sealed=False), dict(observation, closedInput=False)):
        yield "actual-exit", "Autonomy.detached " + start_term(issuer, worker, sample), detached(launch, sample)
    start = start_term(issuer, worker, observation)
    queue = literal(range(len(order)))
    complete = []
    for index, name in enumerate(order):
        entry = summary["runs"][name]
        recorded, credit = entry["run"], entry["result"]["account"]
        require(recorded["exit"] == 0 and recorded["closedInput"] and recorded["sameInputs"]
                and credit["total"] == 4 and credit["remaining"] == credit["total"] - credit["accepted"],
                "incomplete run")
        complete.append(".verified")
        expr = f"Autonomy.fulfilled {start} [{index}] [.verified] {credit['remaining']}"
        yield "business-vs-run", expr, credit["clear"]
    for ticks, accepted in ((complete, True), (complete[:-1], False), ([".failed"] * len(order), False),
                            ([".idle"] * len(order), False), ([".issuer", *complete], False)):
        yield "exit-progress", f"Autonomy.independent {start} {queue} {literal(ticks)}", accepted


def readback(folder, digest):
    from absence import BASE, ORDER, admitted, raw, verify
    from verify_models import compare, lean

    receipt = verify(folder, digest)
    launch, _ = admitted(folder, digest)
    summary = json.loads(raw(BASE / receipt["batch"], "run.json"))
    with scratch() as tmp:
        source = (HERE / "Autonomy.lean").read_bytes()
        (tmp / "Autonomy.lean").write_bytes(source)
        require(not lean(tmp, "-o", "Autonomy.olean", "Autonomy.lean"), "compiler diagnostics")
        cases = list(observed_vectors(launch, receipt["observed"], summary, ORDER))
        receipt["difference"] = compare(tmp, "import Autonomy\n", cases)
    return encode(receipt) + b"\n"
