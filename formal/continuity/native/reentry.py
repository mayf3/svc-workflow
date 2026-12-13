"""Independent readback of two distinct assistance cases at one repair visit."""
from hashlib import sha256

from . import _require
from .build import HERE, digest
from .history import _IDENTITY, _row, _verify, distinct_identities, native_identities
from .runs import SQL_ONLY, _Journal, _key
from .upgrade import _sign
from .views import _detail, _stamp, _uuid, equal, owner

REQUEST = "REQUEST_WORKFLOW_ASSISTANCE"
RESOLVE = "RESOLVE_WORKFLOW_ASSISTANCE"
ESCALATE = "ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN"


def query():
    sql = (HERE / "read.sql").read_bytes()
    marker = b"AND (SELECT count(*) FROM workflow_assistance_cases)=4"
    tail = b"SELECT coalesce(jsonb_agg(to_jsonb(observed) ORDER BY slot),'[]'::jsonb) FROM observed;\nCOMMIT;\n"
    _require(sql.count(marker) == 1 and sql.endswith(tail), "unknown original reader")
    # This private control alone expects five cases on four roots. The
    # original projection remains strict about identities and submissions.
    head = sql.removesuffix(tail).replace(marker, marker[:-1] + b"5 AND b.assistance_case_id IS NULL")
    return head + (HERE / "reentry.sql").read_bytes()


def _assistance(kind, actor, key, version, payload, visit=None):
    route = dict(workflowInstanceId=key) if kind == REQUEST else dict(assistanceCaseId=key)
    body = dict(expectedWorkflowStateVersion=version)
    if kind == REQUEST:
        body.update(currentNodeVisitId=visit, request=payload)
    elif kind == RESOLVE:
        body.update(resolution=payload)
    else:
        body.update(escalation=payload)
    return dict(commandType=kind, commandSchemaVersion="v1", routeParameters=route,
                requestBody=dict(principalId=actor, body=body))


def _reply(row, case, status, version, created):
    return dict(assistanceCaseId=case, workflowInstanceId=row["root"], nodeVisitId=row["visit"],
                workflowStateVersion=version, eventSequence=version, status=status, createdAt=_stamp(created))


def _command(record, key, actor, envelope, code, body, event=None):
    _uuid(record["command"])
    return dict(purpose=key.split(":")[0], command=record["command"], actor=actor,
                type=envelope.get("commandType", envelope.get("command_type")), request_sha256=_sign(envelope),
                idempotency_sha256=_key(key), status="COMPLETED", response=code, body=body,
                response_sha256=_sign(body), completed=record["completed"], event=event)


def _event(row, ident, reply, actor, payload, resolved=False):
    _uuid(ident)
    version = reply["workflowStateVersion"]
    data = dict(assistanceCaseId=reply["assistanceCaseId"], newStatus=reply["status"],
                previousStatus="OWNER_PENDING" if resolved else None, payloadDigest=_sign(payload))
    return dict(id=ident, root=row["root"], visit=row["visit"], target=row["visit"],
                actor=actor, sequence=version, before=version-1, after=version, submission=None, data=data,
                sha256=_sign(data), type="ASSISTANCE_RESOLVED" if resolved else "ASSISTANCE_REQUESTED")


def _cases(rows, first, resolved, opened, resolution, payload, new):
    result = []
    for row, initial in zip(rows, first["roots"], strict=True):
        request = dict(message="synthetic blocked precondition")
        claimed = row["request"]
        created = initial["requested_at"]
        envelope = _assistance(REQUEST, row["assignee"], row["root"], row["baseline"], request, row["visit"])
        reply = _reply(row, row["case"], "OWNER_PENDING", row["version"], created)
        _require(_sign(envelope) == claimed["request_sha256"] and _sign(reply) == claimed["response_sha256"],
                 "wrong historical request")
        original = dict(slot=row["slot"], root=row["root"], visit=row["visit"], case=row["case"],
                        created=created, status="OWNER_PENDING", requested=claimed["command"],
                        requester=row["assignee"], request_digest=_sign(request), opted=True, birth=None,
                        intakes=0, children=0, escalation=None, resolution_digest=None, resolved=None, resolver=None)
        if row["slot"] == 0:
            result.append(dict(original, status="RESOLVED", resolved=resolved["command"],
                               resolution_digest=_sign(resolution), resolver=row["owner"]))
            birth = dict(domain_id=row["domain"], workflow_instance_id=row["root"], node_visit_id=row["visit"],
                         assistance_case_id=new, request_command_id=opened["command"], initial_owner_id=row["owner"],
                         source=REQUEST, rule_version=1, managed=True)
            result.append(dict(original, case=new, requested=opened["command"], created=opened["completed"],
                               request_digest=_sign(payload), birth=birth))
        else:
            result.append(original)
    return result


def reentry_identities(report):
    """Add the resolution and subsequent commands once, across all rereads."""
    ids = native_identities(report["opening"])
    for record in report["after"]["commands"]:
        ids["commands"].append(record["command"])
        if record["event"] is not None:
            ids["events"].append(record["event"]["id"])
    return ids


def _actions(report, rows, grant, first):
    row = rows[0]
    old, root, visit, actor, holder = (row[k] for k in ("case", "root", "visit", "assignee", "owner"))
    foreign = rows[1]["owner"]
    recorded = report["after"]["commands"]
    done, refused, asked, stale, other, escalation = recorded
    new = report["request"]["first"]["assistanceCaseId"]
    _uuid(new)
    _require(new not in {r["case"] for r in rows}, "case key reused")
    version = row["version"] + 1
    transition = row["edge_ids"]["advance_2"]
    equal(report["missing"], dict(transition=transition, root=root, visit=visit, version=version,
          actor=actor, error="submission_required"), "missing negative transition control")
    previous = dict(message="Isolated exercise only. No external publication or human approval.",
                    supportingPayload=dict(isolatedReceiptSha256=grant))
    denied = dict(command_schema_version="v1", command_type="EXECUTE_WORKFLOW_TRANSITION", route_parameters={},
                  request_body=dict(principal_id=actor, workflow_instance_id=root, expected_workflow_state_version=version,
                                    transition_definition_id=transition, submission_payload=None))
    question = dict(message="Isolated repair still requires a submission.",
                    supportingPayload=dict(previousCase=old, refusedCommand=refused["command"]))
    reply = _reply(row, old, "RESOLVED", version, first["roots"][0]["requested_at"])
    answer = _reply(row, new, "OWNER_PENDING", version+1, asked["completed"])
    resolution = report["resolved"]["resolution"]
    expected = [
        _command(done, f"oc-resolve:{old}:{grant}", holder,
                 _assistance(RESOLVE, holder, old, version-1, previous), 200, reply,
                 _event(row, resolution["event"], reply, holder, previous, resolved=True)),
        _command(refused, f"reentry-missing:{old}", actor, denied, 422, dict(error="submission_required")),
        _command(asked, f"reentry-request:{old}", actor,
                 _assistance(REQUEST, actor, root, version, question, visit), 201, answer,
                 _event(row, asked["event"]["id"], answer, actor, question)),
        _command(stale, f"reentry-stale:{new}", holder, _assistance(RESOLVE, holder, new, version, previous), 409,
                 dict(error="workflow_state_version_conflict", expected=version, actual=version+1)),
        _command(other, f"reentry-foreign:{new}", foreign,
                 _assistance(RESOLVE, foreign, new, version+1, dict(message="Isolated foreign Owner refusal.")),
                 403, dict(error="not_domain_owner")),
        _command(escalation, f"reentry-ask:{new}", holder,
                 _assistance(ESCALATE, holder, new, version+1, dict(message="Isolated missing routing refusal.")),
                 422, dict(error="decision_routing_guard_failed")),
    ]
    equal(recorded, expected, "unbound command, denial or event")
    _require(distinct_identities(reentry_identities(report)), "invalid or reused reentry command or event")
    keys = [r["request"]["idempotency_sha256"] for r in rows] + [c["idempotency_sha256"] for c in recorded]
    _require(len(set(keys)) == len(keys), "reused original idempotency key")
    proof = {k: done[k] for k in ("command", "actor", "idempotency_sha256", "request_sha256",
                                 "response", "response_sha256")}
    equal(resolution, dict(proof, event=done["event"]["id"], sequence=version, type="ASSISTANCE_RESOLVED",
                           visit=visit, test_receipt=grant), "different Owner resolution")
    equal(report["request"], dict(first=answer, retry=answer, first_replayed=False, retry_replayed=True),
          "different retry on the new request")
    equal(report["controls"], dict(old_reply=reply, replayed=True, target=new, actor=holder,
          conflict=["idempotency_conflict", 409], stale=["workflow_state_version_conflict", 409],
          foreign=["not_domain_owner", 403], foreign_actor=foreign, escalation=["decision_routing_guard_failed", 422]),
          "wrong action controls or old receipt applied to the new case")
    return _cases(rows, first, done, asked, previous, question, new)


def _views(report, row, cases):
    current = dict(row, version=row["version"]+2)
    allowed = owner(cases[1]["case"], False)
    pair = [dict(case=c["case"], root=row["root"], domain=row["domain"], visit=row["visit"],
                 current=row["visit"], node=row["node"], status=c["status"], version=current["version"],
                 requester=row["assignee"], resolver=c["resolver"], escalator=None, binding=None, obligation=None)
            for c in cases[:2]]
    expected = dict(owner=row["owner"], actor=row["assignee"], cases=pair,
                    owner_detail=_detail(current, allowed, current["version"]),
                    actor_detail=_detail(current, [], current["version"]),
                    readonly="MISSING_EXECUTE_SCOPE", readonly_actions=[], due=[],
                    old_resume=dict(evidence=None), next_resume=dict(evidence=None),
                    foreign=["assistance_case_not_found_or_not_visible", 404],
                    route=["decision_routing_not_found", 404], managed=["owner_obligation_not_managed", 404])
    for phase in ("views", "reread"):
        equal(report[phase], expected, "wrong native authority, stale resume or unexpected dispatch")


def _snapshots(report, rows, cases, build):
    first = build["historical"]["held"]
    record = report["after"]
    times = [first["observed"], *(c["completed"] for c in record["commands"][:3]),
             report["before"]["observed"], *(c["completed"] for c in record["commands"][3:]),
             record["observed"], report["end"]["observed"]]
    _require(all(type(t) is int for t in times) and times == sorted(set(times)), "stale or displaced observation")
    # Keep the previous case's resolution and immutable visit, but compare
    # both against the *current* state version after the second request.
    original = [{k: v for k, v in r.items() if k not in SQL_ONLY} for r in [report["resolved"], *rows[1:]]]
    original[0].update(version=rows[0]["version"]+2, event_count=rows[0]["version"]+2)
    counts = dict(roots=4, domains=2, cases=5, unresolved=4, events=sum(r["event_count"] for r in original),
                  visits=sum(r["baseline"] for r in rows), submissions=sum(r["submission_count"] for r in rows),
                  births=1, migrations=44, managed=0, intakes=0, children=0, approvals=0, routing=0, questions=0,
                  custody=0, deliveries=0, attempted=0, delivered=0)
    new = cases[1]
    msg = dict(workflowInstanceId=new["root"], nodeVisitId=new["visit"], assistanceCaseId=new["case"],
               ownerPrincipalId=rows[0]["owner"])
    forum, wake = [x["id"] for x in record["queued"]]
    _uuid(forum)
    _uuid(wake)
    _require(forum != wake, "duplicate outbox entry")
    pending = dict(root=new["root"], attempts=0, delivered=None)
    queued = [
        dict(pending, id=forum, kind="FORUM_EVENT", key="assistance_requested:"+new["case"],
             payload=dict(msg, eventType="assistance_requested")),
        dict(pending, id=wake, kind="OWNER_ASSISTANCE_WAKE", key="owner-assistance:"+new["case"],
             payload=dict(msg, reason="ASSISTANCE_REQUESTED")),
    ]
    for name in ("before", "after", "end"):
        receipts = record["commands"][:3] if name == "before" else record["commands"]
        expected = build["cross_domain"]["before_receipts"] + 4 + len(receipts)
        equal(report[name], dict(database=first["database"], pid=first["pid"], readOnly="on", isolated=True,
              observed=report[name]["observed"], counts=dict(counts, receipts=expected), originals=original,
              commands=receipts, cases=cases, queued=queued), "unverified cohort, delivery or intervening change")


def _steps(report, grant):
    journal = _Journal(report["opening"])
    journal.command(0, "resolve", grant, report["resolved"], False)
    journal.observe()  # no original delivery. The authorized host refuses to advance.
    journal.rust("reentry-missing", [report["missing"]])
    journal.observe()  # no business change or new case before the denial
    journal.rust("reentry-request", [report["request"]])
    sql = sha256(query()).hexdigest()
    for name, operation in (("before", "sql"), ("views", "read"), ("controls", "control"),
                            ("after", "sql"), ("reread", "read"), ("end", "sql")):
        if operation == "sql":
            journal.sql("reentry-sql", _sign(report[name]), sql)
        else:
            journal.rust("reentry-"+operation, [report[name]])
    equal(report["steps"], journal.steps, "missing, repeated or reordered native process")


def _inspect(report):
    start = report["opening"]
    build, rows = start["build"], start["opened"]
    _require(set(start) == {"build", "opened"} and _verify(dict(start, after=rows), at_open=True)
             and all(r["delivery_sha256"] is None and r["source_binding"] is None for r in rows),
             "expected four historical originals without delivery")
    initial, resolved = rows[0], report["resolved"]
    _row(0, resolved, True)
    for key in (*_IDENTITY, "dispatch", "submissions"):
        equal(resolved[key], initial[key], "old case or visit changed")
    _require(resolved["status"] == "RESOLVED" and resolved["original_due"] is True
             and resolved["current_visit"] == initial["visit"] and resolved["resume"] is not None
             and resolved["version"] == initial["version"]+1, "missing same-visit bridge")
    grant = _sign(["test authorization", ["resolve", *(initial[k] for k in (
        "domain", "root", "intent", "visit", "case", "version", "current_visit", "owner", "assignee",
        "delivery_sha256", "source_binding"))]])
    cases = _actions(report, rows, grant, build["historical"]["old"])
    _views(report, initial, cases)
    _snapshots(report, rows, cases, build)
    _steps(report, grant)
    old, new = report["after"]["cases"][:2]
    counts, control = report["after"]["counts"], report["controls"]
    last = report["after"]["originals"][0]
    commands = report["after"]["commands"]
    refused = {"missing": commands[1]["response"]}
    refused.update({key: control[key][1] for key in ("conflict", "stale", "foreign", "escalation")})
    return dict(slot=old["slot"], domain=initial["domain"], owner=initial["owner"], requester=new["requester"],
                root=old["root"], visit=old["visit"], intent=initial["intent"],
                old_case=old["case"], new_case=new["case"], old_status=old["status"], new_status=new["status"],
                old_birth=last["birth"], new_birth="managed", managed_instance=last["managed"],
                ingress=new["birth"]["source"], rule_version=new["birth"]["rule_version"],
                opening_version=initial["version"], resolved_version=resolved["version"], final_version=last["version"],
                submissions_before=initial["submission_count"], submissions_after=last["submission_count"],
                origin_submissions=last["origin_submissions"], submitted=last["origin_submissions"] > 0,
                roots=counts["roots"], domains=counts["domains"], cases=counts["cases"],
                unresolved=counts["unresolved"], old_unproven=sum(c["birth"] is None for c in cases),
                new_intakes=new["intakes"], old_resume=report["reread"]["old_resume"]["evidence"] is not None,
                current_due=bool(report["reread"]["due"]), residual=counts["unresolved"],
                delivered=counts["delivered"] > 0 or counts["deliveries"] > 0,
                owner_wakes=sum(q["kind"] == "OWNER_ASSISTANCE_WAKE" for q in report["after"]["queued"]),
                owner_actions=[a["operation"] for a in report["reread"]["owner_detail"]["detail"]["authorized_actions"]],
                old_receipt_reused=control["old_reply"]["assistanceCaseId"] == new["case"],
                old_replay_status=commands[0]["response"], rejected=refused)


def verify_reentry(report):
    """Reconstruct the observed boundary. No live approval or business credit is implied."""
    try:
        fields = {"opening", "resolved", "missing", "request", "before", "views", "controls", "after", "reread",
                  "end", "steps", "sources", "summary"}
        _require(type(report) is dict and set(report) == fields, "different reentry evidence")
        equal(report["sources"], {name: digest(HERE/name) for name in
              ("check_reentry.py", "reentry.py", "reentry.sql")}, "different test reader")
        result = _inspect(report)
        equal(report["summary"], result, "changed original-case verdict")
        return result
    except (AttributeError, IndexError, KeyError, OSError, OverflowError, TypeError, ValueError) as exc:
        raise RuntimeError("malformed reentry report") from exc
