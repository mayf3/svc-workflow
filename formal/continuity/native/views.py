"""Reconcile fixture actors, authorized projections and dispatches with independent SQL."""
from datetime import UTC, datetime, timedelta
from hashlib import sha256
from uuid import UUID

from . import _require
from .upgrade import _fixtures, _sign


NATIVE = ("case", "current_detail", "current_due", "current_visit", "detail", "due", "original_due",
          "owner_actions", "owner_resolve", "readonly", "readonly_actions", "resume", "root", "version")


def equal(actual, expected, message):
    # Canonical JSON distinguishes integer counts from booleans.
    _require(_sign(actual) == _sign(expected), message)


def action(operation, case=None):
    item = dict(operation=operation, request_validation="REQUIRED_AT_EXECUTION")
    if case is not None:
        item["assistance_case_id"] = case
    return item


def owner(case, escalate):
    actions = [action("escalate_assistance", case)] if escalate else []
    return actions + [action("resolve_assistance", case), action("cancel")]


def _uuid(key):
    _require(type(key) is str and str(UUID(key)) == key and UUID(key).int, "invalid fixture identity")


def _stamp(micros):
    # SQL epochs have microsecond precision. Chrono's automatic RFC3339
    # representation omits trailing groups of three zeroes.
    _require(type(micros) is int and micros > 0, "invalid activation instant")
    when = datetime(1970, 1, 1, tzinfo=UTC) + timedelta(microseconds=micros)
    precision = "microseconds" if micros % 1000 else "milliseconds" if micros % 1000000 else "seconds"
    return when.isoformat(timespec=precision).replace("+00:00", "Z")


def _due(row):
    sql = row["dispatch"]
    if row["terminal"]:
        _require(sql is None, "dispatch at a terminal visit")
        return None
    _uuid(sql["intent"])
    _require(set(sql) == {"intent", "created", "eligible", "updated"} and
             (sql["intent"] == row["intent"]) == (row["current_visit"] == row["visit"]),
             "wrong dispatch for this visit")
    return dict(dispatchIntentId=sql["intent"], workflowInstanceId=row["root"],
                nodeVisitId=row["current_visit"], ownerPrincipalId=row["current_assignee"],
                createdAt=_stamp(sql["created"]), nextEligibleAt=_stamp(sql["eligible"]),
                updatedAt=_stamp(sql["updated"]))


def _graph(row):
    graph = _fixtures("definitions.json")[row["family"]]
    actors, ids = row["node_actors"], row["edge_ids"]
    _require(set(actors) == {n["key"] for n in graph["nodes"]}
             and set(ids) == {e["key"] for e in graph["edges"]}
             and len(set(ids.values())) == len(ids), "different graph membership")
    for key in ids.values():
        _uuid(key)
    roles = {"DOMAIN_OWNER": row["owner"], "WORKFLOW_CREATOR": row["creator"], None: None}
    for node in graph["nodes"]:
        actor = actors[node["key"]]
        if node["by"] == "FIXED_PRINCIPAL":
            _uuid(actor)
            role = node["actor"]
            _require(actor == roles.setdefault(role, actor), "different fixed actor")
        else:
            _require(actor == roles[node["by"]], "different assigned role")
    _require(len(roles) == len(set(roles.values())) and actors[row["origin_node"]] == row["assignee"]
             and actors[row["node"]] == row["current_assignee"], "assignee outside the original graph")
    primary = {n["key"]: n["primary"] for n in graph["nodes"]}
    for edge in row["submissions"]:
        _require(edge["actor"] == actors[edge["source"]] and edge["transition"] == ids[primary[edge["source"]]],
                 "submission used a different actor or transition")
    return sorted([dict(action("transition"), transition_id=ids[e["key"]], transition_effect=e["effect"])
                   for e in graph["edges"] if e["from"] == row["node"]], key=lambda t: t["transition_id"])


def _detail(row, operations, version):
    instance = dict(workflow_instance_id=row["root"], workflow_state_version=version,
                    is_terminal=row["terminal"], current_node=dict(
                        node_key=row["node"], node_type="TERMINAL" if row["terminal"] else "TASK"))
    if operations is None:
        return dict(visibility="historical_participant", detail=dict(instance=instance))
    visit = dict(workflow_instance_id=row["root"], node_visit_id=row["current_visit"],
                 assignee_principal_id=row["current_assignee"], eligibility=dict(classification="ACTIONABLE_NOW"))
    return dict(visibility="full", detail=dict(
        instance=instance, current_node_visit_id=row["current_visit"], current_visit=visit,
        authorized_actions=operations, authorized_actions_status="AVAILABLE" if operations else "NONE_FOR_ACTOR"))


def _available(row, transitions):
    active = transitions + [action("request_assistance")]
    if row["current_assignee"] == row["owner"]:
        active.append(action("cancel"))
    return active


def planning(row):
    """Expected pre-request view of this same visit, reconstructed from opened SQL."""
    at = {k: row[k] for k in ("slot", "family", "goal", "domain", "root", "owner", "assignee",
          "intent", "visit", "attempt", "definition", "definition_version", "graph_version",
          "baseline", "source_binding", "creator", "context_sha256", "platform", "node",
          "current_visit", "current_assignee")}
    due = _due(row)
    detail = _detail(row, _available(row, _graph(row)), row["baseline"])
    return dict(at, version=row["baseline"], delivery_sha256=None, due=due,
                current_due=due, detail=detail, current_detail=detail)


def check(row, past):
    for key in ("slot", "version", "baseline", "graph_version", "event_count", "submission_count",
                "before_submissions", "origin_submissions", "intakes", "children", "sent", "approvals"):
        _require(type(row[key]) is int, "untyped native count")
    for key in ("terminal", "original_active", "owner_resolve", "original_due"):
        _require(type(row[key]) is bool, "untyped native status")
    for key in ("root", "visit", "current_visit", "domain", "creator", "owner", "case", "intent",
                "definition", "definition_version"):
        _uuid(row[key])
    _require(row["attempt"] == "wfeat-" + sha256(row["visit"].encode()).hexdigest()[:24],
             "mixed dispatch attempt")
    transitions = _graph(row)
    pending = row["status"] == "OWNER_PENDING"
    current = row["current_assignee"]
    if pending:
        scope = owner(row["case"], not past)
        ops = scope if current == row["owner"] else []
    elif row["terminal"]:
        scope = [action("archive")]
        ops = None
    else:
        ops = _available(row, transitions)
        scope = ops if current == row["owner"] else [action("cancel")]
    original = ops if row["assignee"] == current else scope if row["assignee"] == row["owner"] else None
    scoped = _detail(row, ops, row["version"]) if current is not None else None
    equal(row["owner_actions"], scope, "wrong original Owner scope")
    equal(row["detail"], _detail(row, original, row["version"]), "wrong original actor view")
    equal(row["current_detail"], scoped, "wrong current actor view")
    active = _due(row)
    visible = None if pending else active
    equal(row["due"], visible if row["current_visit"] == row["visit"] else None, "wrong original due item")
    equal(row["current_due"], visible, "wrong current due item")
