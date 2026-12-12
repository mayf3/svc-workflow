"""Controlled upgrade of an isolated two-Domain cohort created before migration 0036."""

from copy import deepcopy
from hashlib import sha256, sha384
import json

from . import ROOT, _binary, _correlate, _require, _sha
from .build import BASE, PRIOR, HERE, INPUT, PINS, PRODUCT, crate, digest
from .upgrade import _sign


# Each SQL inspection runs in its own read-only repeatable-read process.
# The failed attempts are followed by observations before any retry.
STEPS = (
    ("before", "read", 35),
    ("old", "sql", 35),
    ("fault", "conflict42", 44),
    ("partial", "sql", 41),
    ("old41", "old-check", 35),
    ("retry41", "sql", 41),
    ("resume", "migrate", 44),
    ("new", "sql", 44),
    ("old44", "old-check", 35),
    ("refusal44", "sql", 44),
    ("replay", "migrate", 44),
    ("retry44", "sql", 44),
    ("after", "read", 44),
    ("controls", "late-control", 44),
    ("held", "sql", 44),
    ("still", "read", 44),
)


def _query(tip):
    statement = (HERE / "history.sql").read_bytes()
    _require(statement.count(b"/*BIRTH*/") == 1, "unbound birth query")
    # The table does not exist at 35. Absence is different from a zero count.
    value = b"NULL" if tip == 35 else b"(SELECT count(*) FROM workflow_m5_case_births)"
    return statement.replace(b"/*BIRTH*/", value)


def build_pair(temp, info):
    # The manager has already verified the empty private cluster. Add the
    # fixed precursor without changing the current canary or the UDS policy.
    _, prior = _binary(temp, prior=True)
    info["historical"] = dict(prior=prior, current=deepcopy(info))


def migrate(lab):
    """Run once after four old request commits, before any Owner remedy."""
    h = lab._info["historical"]
    _require(lab._old and lab._split and "plan" not in h, "unexpected private migration")
    h.update(plan=deepcopy(lab._plan), trace=[], queries={}, verifier=digest(HERE / "history.py"))
    for name, phase, tip in STEPS:
        if name == "fault":
            lab._old = False
        if phase == "sql":
            phase = "prefix-" + name
            lab._queries[phase] = _query(tip)
            binary = h["queries"][phase] = sha256(lab._queries[phase]).hexdigest()
        else:
            binary = h["prior" if lab._old or phase == "old-check" else "current"]["binary_sha256"]
        result = lab._run(phase)
        h["trace"].append(dict(name=name, phase=phase, input=binary, result=_sign(result)))
        if phase in ("old-check", "conflict42"):
            (result,) = result
        h[name] = result
        if phase.startswith("prefix-"):
            _prefix(result, tip, h["old"], name)


def _prefix(snap, tip, first, name):
    expected = [[i, sha384(p.read_bytes()).hexdigest(), True]
                for i,p in enumerate(sorted((ROOT / "migrations").glob("*.sql"))[:tip], 1)]
    _require(len(expected) == tip and _sign(snap["migrations"]) == _sign(expected)
             and snap["readOnly"] == "on" and snap["isolated"] is True
             and snap["relation"] is (tip >= 39) and snap["cut"] is (tip >= 42)
             and snap["clearance"] is (tip >= 42), "wrong or torn SQLx migration prefix")
    _require(len(snap["roots"]) == 4 and all(_sign(snap[k]) == _sign(first[k])
             for k in ("pid", "database", "roots")), "database or original changed during upgrade")
    _require(snap["birth"] == (None if tip == 35 else 0)
             and snap["cohort"] == snap["designated"] == (2 if name == "held" else 0)
             and snap["routes"] == snap["questions"] == snap["escalations"] == 0
             and snap["instances"] == snap["cases"] == 4, "unexpected authority change")


def _equal(actual, expected, message):
    # Canonical bytes distinguish booleans from counts and preserve array order.
    _require(_sign(actual) == _sign(expected), message)


def _build(record, prior):
    rev = PRIOR if prior else BASE
    files = ("driver", "upgrade", "canary", "prior") if prior else (
        "driver", "upgrade", "canary", "controls", "history")
    helpers = {name: digest(ROOT / name) for name in ("tests/common/mod.rs", "tests/common/admission.rs")}
    helpers["tests/fixture/mod.rs"] = digest(ROOT / "tests/25_workflow_assistance/helpers.rs")
    names = sorted((ROOT / "migrations").glob("*.sql"))[:35 if prior else 44]
    migrations = {p.name: digest(p) for p in names}
    _require(_sha(record["binary_sha256"]), "missing native executable")
    expected = dict(svc=rev, binary_sha256=record["binary_sha256"], graph_sha256=INPUT,
                    fixture_sha256=PINS["definitions.json"], product_sha256=PRODUCT[rev],
                    crate_sha256=sha256(crate(prior).encode()).hexdigest(),
                    build_sha256=digest(HERE / "build.py"), support=helpers,
                    migration_set_sha256=sha256(json.dumps(migrations, sort_keys=True).encode()).hexdigest())
    expected.update({name + "_sha256": digest(HERE / (name + ".rs")) for name in files})
    _equal(record, expected, "different archived reader or test adapter")


def _sequence(build, h):
    _build(h["prior"], True)
    _build(h["current"], False)
    _equal({k: build[k] for k in h["current"]}, h["current"], "post-upgrade reader changed")
    _require(h["current"]["binary_sha256"] != h["prior"]["binary_sha256"]
             and build["isolated"] is True and build["postgres"].startswith("16")
             and h["verifier"] == digest(HERE / "history.py")
             and build["module_sha256"] == digest(HERE / "__init__.py")
             and build["sql_sha256"] == digest(HERE / "read.sql")
             and build["split_sql_sha256"] == digest(HERE / "split.sql"), "wrong observation source")
    _equal(h["fault"], dict(blocked=42, code="55P03", durable=41), "wrong migration failure")
    for tip in (41, 44):
        _equal(h[f"old{tip}"], dict(denied="VersionMissing", version=36, tip=tip),
               "old migrator did not refuse the first missing version")
    _require(h["resume"] == h["replay"] == [], "unexpected migration output")
    trace, queries = [], {}
    stamp = h["old"]["pid"]
    _require(type(stamp) is int and stamp > 0 and type(h["old"]["database"]) is int
             and h["old"]["database"] > 0, "missing original cluster")
    for name, phase, tip in STEPS:
        value = h[name]
        if phase == "sql":
            phase = "prefix-" + name
            fingerprint = queries[phase] = sha256(_query(tip)).hexdigest()
            _prefix(value, tip, h["old"], name)
            _require(type(value["observed"]) is int and value["observed"] > stamp,
                     "reordered SQL observation")
            stamp = value["observed"]
            _require(all(type(value[k]) is int for k in
                         ("cohort", "designated", "questions", "routes", "escalations", "instances", "cases"))
                     and (tip == 35 or type(value["birth"]) is int), "malformed SQL count")
            if name != "held":
                _require(value["late"] == value["denials"] == [], "pre-existing test settings")
        else:
            fingerprint = h["prior" if tip == 35 else "current"]["binary_sha256"]
        result = [value] if phase in ("old-check", "conflict42") else value
        trace.append(dict(name=name, phase=phase, input=fingerprint, result=_sign(result)))
    _equal(h["trace"], trace, "substituted migration process or output")
    _equal(h["queries"], queries, "different SQL reader")
    processes = build["processes"]
    phases = [step["phase"] for step in processes]
    start = phases.index("open")
    expected = ["prepare"] + ["plan"] * (start - 1) + ["open"] + [s["phase"] for s in trace]
    expected += ["sql", "read", "split-sql", "split-check", "split-sql", "sql", "read"]
    openings = ["prepare", "plan", "open", "read", "old-check", "old-check"]
    old = [step for step in processes if "svc" in step]
    old_phases = openings[:1] + ["plan"] * (start - 1) + openings[2:]
    reports = [[], *([h["plan"]] * (start - 1)), [], h["before"], [h["old41"]], [h["old44"]]]
    _equal(old, [dict(phase=phase, exit=0, svc=PRIOR, binary_sha256=h["prior"]["binary_sha256"],
                      result_sha256=_sign(report)) for phase, report in zip(old_phases, reports, strict=True)],
           "unverified old command or substituted reader")
    _require(start >= 2 and phases[:len(expected)] == expected and
             not any(p in set(expected) - {"sql", "read"} for p in phases[len(expected):])
             and all(type(p["exit"]) is int and p["exit"] == 0 for p in processes),
             "missing process, repeated migration or early remedy")


def _action(op, case=None):
    item = dict(operation=op, request_validation="REQUIRED_AT_EXECUTION")
    if case is not None:
        item["assistance_case_id"] = case
    return item


def _owner(case, escalate):
    actions = [_action("escalate_assistance", case)] if escalate else []
    return actions + [_action("resolve_assistance", case), _action("cancel")]


NATIVE = ("case", "current_detail", "current_due", "current_visit", "detail", "due", "original_due",
          "owner_actions", "owner_resolve", "readonly", "readonly_actions", "resume", "root", "version")


def _row(i, row, past):
    # Recheck the durable request, blocked path, submissions and resume witness.
    projection = {k: row[k] for k in NATIVE}
    _equal(_correlate(i, dict(row), projection, past), row, "substituted row")
    _require(past or type(row["rule_version"]) is int, "incorrect rule version")
    if row["status"] == "OWNER_PENDING":
        actions = _owner(row["case"], not past)
        own = row["detail"]["detail"]
        _equal(row["detail"], row["current_detail"], "changed current actor")
        _equal(own["authorized_actions"], actions if i >= 2 else [], "crossed actor and Owner")
        _require(own["authorized_actions_status"] == ("AVAILABLE" if i >= 2 else "NONE_FOR_ACTOR")
                 and own["current_node_visit_id"] == row["visit"] == own["current_visit"]["node_visit_id"]
                 and own["current_visit"]["assignee_principal_id"] == row["assignee"]
                 and own["instance"]["workflow_instance_id"] == row["root"]
                 and own["instance"]["workflow_state_version"] == row["version"],
                 "different actor or activation")
    elif row["terminal"]:
        actions = [_action("archive")]
    elif row["current_assignee"] == row["owner"]:
        actions = row["current_detail"]["detail"]["authorized_actions"]
        _require([x["operation"] for x in actions] == ["transition", "request_assistance", "cancel"],
                 "unexpected active Owner operations")
    else:
        actions = [_action("cancel")]
    _equal(row["owner_actions"], actions, "wrong original Owner scope")
    return projection


def _origin(row, old, snap):
    request = row["request"]
    actual = snap["roots"][row["slot"]]
    registered, acknowledged, created = (actual[k] for k in ("registered", "acknowledged", "requested_at"))
    _require(type(registered) is type(created) is int and snap["pid"] <= registered <= created <= snap["observed"]
             and (acknowledged is None if row["delivery_sha256"] is None else
                  type(acknowledged) is int and registered <= acknowledged <= created),
             "delivery or original request chronology changed")
    root = {k: row[k] for k in ("slot", "domain", "root", "case", "owner", "visit", "intent", "attempt",
            "definition_version", "baseline", "status", "version", "node", "delivery_sha256",
            "blocked_command", "adoption_command", "children", "sent", "origin_submissions")}
    root.update({k: request[k] for k in ("event", "request_sha256", "response_sha256",
                                        "response", "idempotency_sha256")})
    root.update(actor=row["assignee"], requested=request["command"], events=row["event_count"],
                visits=row["baseline"], submissions=row["before_submissions"], adopted=0, managed=0,
                registered=registered, acknowledged=acknowledged, requested_at=created)
    _equal(actual, root, "different pre-upgrade request or identity")
    expected = {k: row[k] for k in ("slot", "family", "goal", "domain", "root", "owner", "assignee",
                "intent", "visit", "attempt", "definition", "definition_version", "graph_version",
                "baseline", "source_binding", "creator", "context_sha256", "platform", "node",
                "current_visit", "current_assignee")}
    due = old["due"]
    _require(due["dispatchIntentId"] == row["intent"] and due["workflowInstanceId"] == row["root"]
             and due["nodeVisitId"] == row["visit"] and due["ownerPrincipalId"] == row["assignee"],
             "different pre-request obligation")
    detail = old["detail"]
    instance = detail["detail"]["instance"]
    _require(instance["workflow_instance_id"] == row["root"]
             and instance["workflow_state_version"] == row["baseline"]
             and detail["detail"]["current_node_visit_id"] == row["visit"], "wrong planning baseline")
    expected.update(version=row["baseline"], delivery_sha256=None, due=due,
                    current_due=due, detail=detail, current_detail=detail)
    _equal(old, expected, "different plan or mixed authority")


def _remedies(row, prior, proof, denial):
    expected = deepcopy(prior)
    expected["owner_actions"] = _owner(row["case"], True)
    if row["assignee"] == row["owner"]:
        for key in ("detail", "current_detail"):
            expected[key]["detail"]["authorized_actions"] = expected["owner_actions"]
    control = dict(slot=row["slot"], case=row["case"], root=row["root"], state=row["version"],
                   ownerActions=prior["owner_actions"], escalation=["unavailable", 503],
                   route=["managed_routing_not_applicable", 409], intake=["assistance_status_conflict", 409],
                   noEscalationReceipt=True)
    _equal(proof, control, "late configuration created authority")
    body = dict(currentNodeVisitId=row["visit"], expectedWorkflowStateVersion=row["version"])
    request = dict(commandSchemaVersion="v1", commandType="ADOPT_STOCK_OWNER_INTAKE",
                   routeParameters=dict(assistanceCaseId=row["case"]),
                   requestBody=dict(principalId=row["owner"], body=body))
    error = "assistance_status_conflict"
    _equal(denial, [row["slot"], denial[1], row["owner"], 409, error, _sign(request),
                    _sign(dict(error=error))], "missing durable adoption denial")
    return expected


def _verify(batch):
    build = batch["build"]
    history = build.get("historical")
    past = "historical" in build
    opened = batch["opened"]
    _require(len(opened) == len(batch["after"]) == 4 and
             all(len({r[field] for r in opened}) == 4 for field in
                 ("root", "visit", "case", "intent", "attempt", "blocked_command", "adoption_command")),
             "missing or duplicate original")
    native = []
    for i, (row, final) in enumerate(zip(opened, batch["after"], strict=True)):
        _require(row["status"] == "OWNER_PENDING" and (row["assignee"] == row["owner"]) == (i >= 2),
                 "wrong initial remedy")
        native.append(_row(i, row, past))
        resolved = batch.get("resolved", {}).get(str(i))
        for later in (final,) if resolved is None else (resolved, final):
            _row(i, later, past)
            _equal({k: later[k] for k in _IDENTITY}, {k: row[k] for k in _IDENTITY}, "original replaced")
    if not past:
        _require(not any(step["phase"].startswith("prefix-") or "svc" in step
                         for step in build["processes"]), "missing historical record")
        return False
    h = history
    _sequence(build, h)
    _equal(h["after"], native, "wrong authority after upgrade")
    _equal(h["still"], native, "late opt-in changed the case")
    held = h["held"]
    _require(len(h["plan"]) == len(h["controls"]) == len(held["denials"]) == 4 and
             len({r[1] for r in held["denials"]}) == 4, "incomplete native denial")
    owners = {r["domain"]: r["owner"] for r in opened}
    _require(len(owners) == len(set(owners.values())) == len(held["late"]) == 2
             and [(d, o) for d, o, _, epoch in held["late"] if type(epoch) is int and epoch == 1]
             == sorted(owners.items()) and len({r[2] for r in held["late"]}) == 2,
             "wrong domain or designation")
    prior = []
    for i, row in enumerate(opened):
        _require(row["owner"] == owners[row["domain"]] and
                 (row["domain"] == opened[0]["domain"]) == (i == 0), "wrong historical domain")
        _origin(row, h["plan"][i], h["old"])
        prior.append(_remedies(row, native[i], h["controls"][i], held["denials"][i]))
    _equal(h["before"], prior, "different pre-upgrade authorization")
    return True


_IDENTITY = ("domain", "root", "case", "owner", "request", "visit", "intent", "baseline", "attempt",
             "assignee", "requester", "definition", "definition_version", "blocked_command",
             "adoption_command", "creator", "platform", "context_sha256", "source_binding", "delivery_sha256")


def verify_history(batch):
    """Independently verify private evidence. True iff this is a proved pre-0036 batch."""
    try:
        return _verify(batch)
    except (AttributeError, IndexError, KeyError, OSError, TypeError, ValueError) as exc:
        raise RuntimeError("malformed historical evidence") from exc
