"""Project SQL and process observations without borrowing the native view renderer.

Positive batches have already passed the independent SQL/Rust reconstruction
and their outer supervisor seal. Reuse the sealed sequence as the reference
for trace edits, but derive granted command pairs from the SQL receipts.
"""
from copy import deepcopy
from datetime import datetime, timedelta, timezone
import json
from pathlib import Path

from native import runs, views
from partition import PAST, SPLIT
from sources import encode, require, sha


def flag(value):
    require(type(value) is bool, "expected a flag")
    return str(value).lower()


def symbols():
    # Byte identity, not hashes. All values in one comparison use one table.
    table = {}

    def intern(value):
        return table.setdefault(encode(value), len(table) + 1)

    return intern


def stamp(micros):
    require(type(micros) is int, "bad dispatch epoch")
    when = datetime(1970, 1, 1, tzinfo=timezone.utc) + timedelta(microseconds=micros)
    text = when.isoformat().replace("+00:00", "Z")
    return text[:-4] + "Z" if text.endswith("000Z") and "." in text else text


def facts(row, past, token):
    # Render *all* potential scopes from graph/SQL. Lean selects which one
    # the observer may actually see, including previous participants.
    defs = Path(__file__).resolve().parents[1] / "unattended/commitments/definitions.json"
    edges = json.loads(defs.read_bytes())[row["family"]]["edges"]

    def op(name, **extra):
        return dict(operation=name, request_validation="REQUIRED_AT_EXECUTION", **extra)

    cancel = [op("cancel")]
    held = [op("resolve_assistance", assistance_case_id=row["case"]), *cancel]
    if not past:
        held.insert(0, op("escalate_assistance", assistance_case_id=row["case"]))
    active = sorted(
        (op("transition", transition_id=row["edge_ids"][e["key"]], transition_effect=e["effect"])
         for e in edges if e["from"] == row["node"]), key=lambda v: v["transition_id"]
    )
    active.append(op("request_assistance"))
    if row["owner"] == row["current_assignee"]:
        active.extend(cancel)
    root, visit, terminal = row["root"], row["current_visit"], row["terminal"]
    instance = dict(workflow_instance_id=root, workflow_state_version=row["version"], is_terminal=terminal,
                    current_node=dict(node_key=row["node"], node_type="TERMINAL" if terminal else "TASK"))
    current = dict(workflow_instance_id=root, node_visit_id=visit, assignee_principal_id=row["current_assignee"],
                   eligibility=dict(classification="ACTIONABLE_NOW"))
    sql = row["dispatch"]
    activation = None if terminal else dict(
        dispatchIntentId=sql["intent"], nodeVisitId=visit, ownerPrincipalId=row["current_assignee"],
        createdAt=stamp(sql["created"]), nextEligibleAt=stamp(sql["eligible"]), updatedAt=stamp(sql["updated"]),
    )
    fields = [
        token(root), token(instance), token(activation), token([visit, current]),
        flag(visit == row["visit"]), flag(row["assignee"] == row["current_assignee"]),
        flag(row["owner"] == row["current_assignee"]), flag(row["owner"] == row["assignee"]),
        flag(row["status"] == "OWNER_PENDING"), flag(terminal),
        token(held), token(active), token(cancel), token([op("archive")]), token([]),
    ]
    return "⟨" + ",".join(map(str, fields)) + "⟩"


def view(row, token):
    def due(obj):
        if obj is None:
            return "none"
        rest = dict(obj)
        root = rest.pop("workflowInstanceId")
        return f"some ({token(root)},{token(rest)})"

    def face(obj):
        if obj is None:
            return ".absent"
        detail = dict(obj["detail"])
        subject = token(detail.pop("instance"))
        if obj["visibility"] == "historical_participant":
            require(not detail, "former participant with details")
            return f".former {subject}"
        require(obj["visibility"] == "full", "unknown visibility")
        visit = token([detail.pop("current_node_visit_id"), detail.pop("current_visit")])
        actions = detail.pop("authorized_actions")
        status = detail.pop("authorized_actions_status")
        require(not detail and status == ("AVAILABLE" if actions else "NONE_FOR_ACTOR"), "wrong action status")
        return f".shown {subject} {visit} {token(actions)}"

    return "⟨" + ",".join((due(row["due"]), due(row["current_due"]), face(row["detail"]),
                            face(row["current_detail"]), str(token(row["owner_actions"])))) + "⟩"


def projections(batch):
    past = batch["scenario"] in PAST
    opened = batch["opened"]
    for row in [*opened, *batch["resolved"].values(), *batch["after"]]:
        table = symbols()
        expected = facts(row, past, table)
        views.check(row, past)
        yield "bound-view", "Lineup.check " + expected + " " + view(row, table), True
        other = opened[2 if row["slot"] == 1 else 1]
        wrong = deepcopy(row)
        if row["current_due"]:
            # Keep both reads mutually consistent while changing a root.
            for key in ("current_due", "due"):
                if wrong[key]:
                    wrong[key]["workflowInstanceId"] = other["root"]
            kind = "substituted-due"
        elif row["status"] == "OWNER_PENDING":
            for key in ("detail", "current_detail", "owner_actions"):
                wrong[key] = other[key]
            kind = "substituted-scope"
        else:
            wrong["detail"] = other["detail"]
            kind = "substituted-terminal"
        try:
            views.check(wrong, past)
        except RuntimeError:
            yield kind, "Lineup.check " + expected + " " + view(wrong, table), False
        else:
            raise RuntimeError("unbound native view")


def pairs(batch, token):
    # The second domain runs first in a split batch. Each grant covers
    # exactly one native process, even if it commits several transitions.
    for slot in ([1, 2, 3, 0] if batch["scenario"] in SPLIT else range(4)):
        resolved = batch["resolved"].get(str(slot))
        if resolved is None:
            continue
        start = batch["opened"][slot]
        first = batch["after"][slot]["submissions"][start["before_submissions"]]
        grants = []
        for step, state, receipt in (("resolve", start, resolved["resolution"]),
                                     ("advance", resolved, first)):
            keys = [state[k] for k in ("root", "case", "current_visit", "version")]
            grants.append(token([step, slot, keys, receipt["test_receipt"]]))
        yield f"({grants[0]},{grants[1]})"


def literal(items):
    return "[" + ",".join(map(str, items)) + "]"


def journal(batch):
    require("loss_control" not in batch["build"], "standalone loss is outside the mission")
    token = symbols()
    plan = batch["build"]["processes"]
    grants = literal(pairs(batch, token))
    sealed = literal(map(token, plan))
    keys = ("phase", "slot", "expected", "test_receipt")

    def vector(name, steps, accepted):
        trace = literal(map(token, steps))
        writes = literal(token([s[k] for k in keys]) for s in steps if s["phase"] in ("resolve", "advance"))
        trial = {**batch, "build": {**batch["build"], "processes": steps}}
        try:
            runs.verify_runs(trial, False)
            ok = True
        except RuntimeError:
            ok = False
        require(ok is accepted, "changed process history classification")
        return name, f"Lineup.audit {grants} {sealed} {trace} {writes}", ok

    yield vector("sealed-steps", plan, True)
    yield vector("truncated-observation", plan[:-1], False)
    commands = [i for i, s in enumerate(plan) if s["phase"] in ("resolve", "advance")]
    if commands:
        yield vector("removed-grants", [s for i, s in enumerate(plan) if i not in commands], False)
        swap = plan.copy()
        a, b = commands[:2]
        swap[a], swap[b] = swap[b], swap[a]
        yield vector("displaced-grants", swap, False)
        change = deepcopy(plan)
        change[a]["test_receipt"] = plan[b]["test_receipt"]
        yield vector("changed-grant", change, False)
    else:
        row, build = batch["opened"][0], batch["build"]
        for action in ("resolve", "advance"):
            step = dict(phase=action, slot=0, exit=0, test_receipt=sha(encode(["absent", action])),
                        svc=build["svc"], binary_sha256=build["binary_sha256"], result_sha256=sha(encode([])),
                        expected=[row[k] for k in ("root", "case", "current_visit", "version")])
            yield vector("extra-grant", [*plan, step], False)


def native_vectors(batch):
    yield from projections(batch)
    yield from journal(batch)
