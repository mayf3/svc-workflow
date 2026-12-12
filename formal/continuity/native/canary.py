"""Execute only a pinned, synthetic v10 article in its own PG and verify native replay.

The trusted scheduler supplies the canonical digest of its exact synthetic call.
This test processes text through outline_review. Neither external delivery nor
another instance's progress can be inferred from these local receipts.
"""
from hashlib import sha256
import json
from uuid import UUID

from . import _require, _sha, laboratory
from .build import BASE, HERE, INPUT, digest
from .upgrade import _commands, _fixtures, _project, _sign


def _hash(text):
    return sha256(text.encode("utf-8")).hexdigest()


def _identity(value):
    return type(value) is str and str(UUID(value)) == value and UUID(value).int != 0


def _binding(call):
    _require(_sha(call) and len(set(call)) > 1, "expected a full synthetic call digest")


def _payloads(call):
    # Independent reconstruction of the material consumed by each native role.
    one = "屋顶的雨水经过滤网流入储水桶。"
    two = "园丁在晴天用收集的雨水浇灌花坛。"
    source = f"{one}\n{two}\n试验批次 {call}"
    outline = f"一、{one}\n二、{two}\n素材摘要 {_hash(source)}"
    text = dict(mode="text", sourcePath="fixture/source.txt", body=source, sha256=_hash(source))
    result = dict(mode="text", sourcePath="fixture/outline.txt", body=outline, sha256=_hash(outline))
    return (
        dict(title="雨水的第二次旅行", description="隔离测试稿", acceptanceCriteria="核实两段素材后生成提纲",
             sourceArtifactRef=text["sourcePath"], artifactTransport=text),
        dict(materialSummary=one + two, artifactTransport=text),
        dict(outlineRef=result["sourcePath"], outlineSha256=result["sha256"], artifactTransport=result),
    )


def _publication(plan, raw):
    a = raw["article"]
    old, new = raw["versions"]
    definitions = _fixtures("definitions.json")
    graphs = _fixtures("graphs.json")
    original = definitions["article9"]
    fixed = {n["node_key"]: n["fixed_principal_id"] for n in old["doc"]["nodes"]}
    actors = {fixed[n["key"]]: n["actor"] for n in original["nodes"]}
    _require(actors.get(None) == 0 and len(actors) == 6 and set(actors.values()) == set(range(6))
             and all(_identity(k) for k in actors if k is not None)
             and a["owner"] not in actors and a["scheduler"] not in actors
             and a["owner"] != a["scheduler"], "article roles changed")
    before, prior = _project(old, original, actors)
    after, graph = _project(new, definitions["article10"], actors)
    expected = {k: a[k] for k in ("domain", "owner", "definition", "definition_version")}
    expected.update(original_definition_version=old["id"], native_digest=new["native_digest"])
    _require(plan == expected and all(_identity(v) for k, v in expected.items() if k != "native_digest")
             and old["id"] != new["id"] == a["definition_version"]
             and old["number"] == 9 and new["number"] == 10 and old["roots"] == 0 and new["roots"] == 1
             and old["doc"]["definition_key"] == new["doc"]["definition_key"] == a["definition_key"]
             and new["publisher"] == a["owner"] and new["published_at"]
             and _sign(new["doc"]) == new["native_digest"] and before != after
             and prior == graphs["article9"] and graph == graphs["article10"], "unverified version")
    publication = _commands(raw["receipts"], a, new)
    return dict(**plan, **publication, definition_sha256=after, graph_sha256=_sign(graph),
                graph_version=new["number"]), fixed


def _trail(call, raw, fixed, publication):
    a, rows = raw["article"], raw["trail"]
    dv, root, context = a["definition_version"], a["root"], a["context"]
    ids = [root, context, a["scheduler"], *[publication[x + "_command"] for x in ("draft", "graph", "publish")]]
    key = f"oc-v10:{call}:{dv}"
    previous = None
    for idx, (row, body, node) in enumerate(zip(rows, _payloads(call),
                                               ("sourcing", "outlining", "outline_review"), strict=True)):
        seq = idx + 1
        ids.extend(row[k] for k in ("command", "event", "activation", "visit", "node_id"))
        transport = body["artifactTransport"].copy()
        contents = transport.pop("body")
        _require(row["body_bytes"] == len(contents.encode("utf-8"))
                 and row["body_sha256"] == _hash(contents) and row["transport"] == transport
                 and row["payload_sha256"] == _sign(body)
                 and row["reference"] == body.get("sourceArtifactRef", body.get("outlineRef"))
                 and row["outline_sha256"] == body.get("outlineSha256")
                 and row["summary_sha256"] == (_hash(body["materialSummary"]) if idx == 1 else None),
                 "unverified v10 transport or persisted payload")
        _require(row["node"] == node and row["context"] == context and row["sequence"] == seq
                 and row["assignee"] == (fixed[node] or a["owner"]), "v10 path or role changed")
        response = dict(workflowInstanceId=root, workflowStateVersion=seq, eventSequence=seq,
                        currentContextRevisionId=context, currentNodeVisitId=row["visit"])
        if idx == 0:
            _require(row["actor"] == a["owner"] and all(row[k] is None for k in
                     ("prior", "submission", "transition", "edge", "queued_kick")), "invalid creation")
            kind, label, op = "CREATE_WORKFLOW_INSTANCE", "INSTANCE_CREATED", key + ":create"
            request = dict(principal_id=a["owner"], domain_id=a["domain"], definition_version_id=dv,
                           execution_class=a["execution_class"], context_payload=body, metadata=a["metadata"],
                           external_reference=a["external_reference"], external_url=None)
            event = dict(definition_version_id=dv, definition_digest=publication["native_digest"],
                         initial_node_id=row["node_id"], assignee_resolution_type="WORKFLOW_CREATOR")
        else:
            ids.extend(row[k] for k in ("transition", "submission", "queued_kick"))
            _require(row["actor"] == previous["assignee"] and row["prior"] == previous["visit"]
                     and row["edge"] == ("advance-to-outlining" if idx == 1 else "advance-to-outline-review"),
                     "unbound prior visit or transition")
            kind, label = "EXECUTE_WORKFLOW_TRANSITION", "WORKFLOW_TRANSITION_COMMITTED"
            op = f"{key}:{root}:{row['prior']}:{row['transition']}"
            request = dict(principal_id=row["actor"], workflow_instance_id=root,
                           expected_workflow_state_version=idx, transition_definition_id=row["transition"],
                           submission_payload=body)
            response.update(sourceNodeVisitId=row["prior"], submissionId=row["submission"],
                            returnPolicyEscalation=None)
            event = dict(transition_definition_id=row["transition"], transition_key=row["edge"],
                         transition_effect="ADVANCE", source_node_id=previous["node_id"],
                         target_node_id=row["node_id"], source_node_visit_id=row["prior"],
                         target_node_visit_id=row["visit"], context_revision_id=context,
                         submission_payload_digest=row["payload_sha256"])
        envelope = dict(command_type=kind, command_schema_version="v1", route_parameters={}, request_body=request)
        _require(row["command_type"] == kind and row["event_type"] == label
                 and row["idempotency_sha256"] == _hash(op) and row["request_sha256"] == _sign(envelope)
                 and row["response_body"] == response and row["response_sha256"] == _sign(response)
                 and row["event_data"] == event and row["event_sha256"] == _sign(event),
                 "unbound command, event or receipt")
        previous = row
    _require(all(map(_identity, ids)) and len(ids) == len(set(ids))
             and a["current_visit"] == previous["visit"], "ambiguous native identifiers")
    return [{k: row[k] for k in ("actor", "sequence", "submission", "visit")} for row in rows]


def verify_canary(report, call_sha256):
    """Verify persisted facts against an independently supplied schedule-call digest."""
    _binding(call_sha256)
    try:
        raw, info = report["raw"], report["provenance"]
        a = raw["article"]
        _require(info["svc"] == BASE and info["isolated"] is True and info["postgres"].startswith("16")
                 and info["graph_sha256"] == INPUT and _sha(info["binary_sha256"])
                 and info["canary_sha256"] == digest(HERE / "canary.rs")
                 and info["canary_sql_sha256"] == digest(HERE / "canary.sql")
                 and info["canary_verifier_sha256"] == digest(HERE / "canary.py")
                 and info["processes"] == [dict(phase=p, exit=0) for p in (
                     "v10-plan", "v10-apply", "canary-sql", "v10-apply", "canary-sql")],
                 "missing private process or source evidence")
        counts = dict(queued=2, kicks=2, forum=0, wakes=0, attempted=0, delivered=0, sent=0,
                      instances=1, contexts=1, visits=3, events=3, submissions=2, commands=6, cases=0, version=3)
        _require(all(type(a[k]) is int and a[k] == v for k, v in counts.items())
                 and a["execution_class"] == "NON_BUSINESS_TEST" and a["goal"] == "outline_review"
                 and a["metadata"] == {"syntheticCallSha256": call_sha256}
                 and a["external_reference"] == "oc-v10:" + call_sha256,
                 "changed call, extra write, wrong goal or delivery")
        publication, fixed = _publication(report["plan"], raw)
        trail = _trail(call_sha256, raw, fixed, publication)
        expected = dict(call_sha256=call_sha256, root=a["root"], context=a["context"],
                        definition_version=a["definition_version"], scheduler=a["scheduler"],
                        owner_denied=True, business_due=[0, 0, 0, 0], trail=trail)
        _require(_sign(report["first"]) == _sign(expected) == _sign(report["replay"])
                 and report["replay_sql_sha256"] == _sign(raw), "changed native replay")
        rows = raw["trail"]
        return dict(**publication, **counts, root=a["root"], call_sha256=call_sha256, goal=a["goal"],
                    execution_class=a["execution_class"], business_due=expected["business_due"][-1],
                    due_counts=expected["business_due"], owner_denied=True, replayed=len(trail),
                    content_sha256=rows[0]["body_sha256"], outline_sha256=rows[-1]["body_sha256"],
                    command_ids=[r["command"] for r in rows], request_sha256=[r["request_sha256"] for r in rows],
                    idempotency_sha256=[r["idempotency_sha256"] for r in rows],
                    payload_sha256=[r["payload_sha256"] for r in rows], readback_sha256=_sign(raw))
    except (ValueError, KeyError, TypeError, IndexError, AttributeError):
        raise RuntimeError("malformed canary observations") from None


def run_canary(call_sha256):
    """The only input is a trusted, complete synthetic call coordinate."""
    _binding(call_sha256)
    with laboratory(lambda *_: None) as lab:
        lab._queries["canary-sql"] = (HERE / "canary.sql").read_bytes()
        plan, = lab._run("v10-plan")
        extra = dict(OC_CANARY_CALL=call_sha256, OC_EXPECTED=json.dumps(plan))
        first, = lab._run("v10-apply", extra)
        raw = lab._run("canary-sql")
        replay, = lab._run("v10-apply", extra)
        after = lab._run("canary-sql")
        info = lab.provenance
        info.update(canary_sql_sha256=sha256(lab._queries["canary-sql"]).hexdigest(),
                    canary_verifier_sha256=digest(HERE / "canary.py"))
        report = dict(plan=plan, first=first, replay=replay, raw=raw,
                      replay_sql_sha256=_sign(after), provenance=info)
        verify_canary(report, call_sha256)
        return report
