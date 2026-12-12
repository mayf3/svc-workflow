"""Compare SQL facts with frozen redacted graphs independently of the native publisher."""
from hashlib import sha256
import json

from .build import OLD, PINS


def _require(ok, note):
    if not ok:
        raise RuntimeError(note)


def _sign(value):
    # The frozen fixtures contain no floating point or non-BMP object keys.
    # For this input subset this also gives the exact Svc canonical digest.
    return sha256(json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def _fixtures(name):
    value = (OLD / name).read_bytes()
    _require(sha256(value).hexdigest() == PINS[name], "article fixture drift")
    return json.loads(value)


def _project(version, definition, actors):
    """Recover node roles and edge endpoints without trusting caller-supplied labels."""
    doc = version["doc"]
    _require(version["status"] == "PUBLISHED" and version["model"] == 3 and version["no_extras"]
             and doc["version_number"] == version["number"] and doc["validator_version"] is None
             and doc["json_schema_dialect"] is None, "wrong article lifecycle or fields")
    nodes, edges = [], []
    for n in sorted(doc["nodes"], key=lambda n: n["order_index"]):
        _require(n["display_name"] == n["node_key"] and n["assignee_input_key"] is None
                 and n["instructions"] is None and n["metadata"] is None
                 and n["fixed_principal_id"] in actors, "unexpected article node or principal")
        nodes.append(dict(key=n["node_key"], order=n["order_index"], type=n["node_type"],
                          by=n["assignee_ref_type"], actor=actors[n["fixed_principal_id"]],
                          primary=n["primary_advance_transition_key"], metadataKeys=[]))
    keys = [n["key"] for n in nodes]
    for t in doc["transitions"]:
        _require(t["transition_key"] == t["display_name"] and t["metadata"] is None
                 and t["source_node_key"] in keys and t["target_node_key"] in keys, "unexpected article edge")
        edges.append({"key": t["transition_key"], "from": t["source_node_key"], "to": t["target_node_key"],
                      "effect": t["transition_effect"], "schema": t["submission_schema"], "permittedOrdinals": []})
    edges.sort(key=lambda e: (keys.index(e["from"]), e["effect"]))
    projected = dict(context=doc["context_schema"], nodes=nodes, edges=edges)
    _require(projected == definition, "article role, primary transition, context or schema changed")
    graph = dict(nodes=keys, terminal=[n["key"] for n in nodes if n["type"] == "TERMINAL"],
                 edges=sorted([keys.index(e["from"]), keys.index(e["to"]), e["effect"]] for e in edges))
    return _sign(projected), graph


def _commands(receipts, scope, current):
    dv, native = current["id"], current["native_digest"]
    specs = {
        "DEFINITION_CREATE_DRAFT": ("draft", scope["definition"], {"workflowDefinitionId": scope["definition"]}),
        "DEFINITION_REPLACE_DRAFT": ("graph", dv, {"definitionVersionId": dv}),
        "DEFINITION_PUBLISH": ("publish", dv, {"definitionVersionId": dv, "expectedRevision": native}),
    }
    _require(len(receipts) == len({r["command_id"] for r in receipts}) == 3 and
             {r["command_type"] for r in receipts} == set(specs), "incomplete governance trail")
    result = {}
    for r in receipts:
        kind = r["command_type"]
        prefix, target, command = specs[kind]
        response = r["response_body"]
        _require(r["receipt_status"] == "COMPLETED" and r["response_status"] == 200
                 and r["completed_at"] and r["principal_id"] == scope["owner"] and r["separators"] == 1
                 and r["purpose"] == "oc-v10-" + prefix and r["target"] == target
                 and _sign(dict(command=command, commandType=kind)) == r["request_hash"]
                 and _sign(response) == r["response_digest"], "unbound governance receipt")
        result[prefix + "_command"] = r["command_id"]
        if prefix == "graph":
            _require(response is None, "wrong graph response")
            continue
        _require(response["id"] == dv and response["workflow_definition_id"] == scope["definition"]
                 and response["version_number"] == 10 and response["semantic_model_version"] == 3
                 and response["context_schema"] == current["doc"]["context_schema"], "wrong version receipt")
        if prefix == "draft":
            _require(response["version_status"] == "DRAFT" and response["definition_digest"] is None,
                     "wrong draft receipt")
        else:
            _require(response["version_status"] == "PUBLISHED" and response["definition_digest"] == native
                     and response["published_by_principal_id"] == scope["owner"], "wrong publisher or digest")
            result.update(publish_request_sha256=r["request_hash"], publish_response_sha256=r["response_digest"])
    return result


def verify_upgrade(raw, original, repair=None):
    scope, versions, receipts = raw["article"], raw["versions"], raw["receipts"]
    _require(scope and original["slot"] == scope["slot"] == 1 and original["family"] == "article9"
             and scope["instances"] == scope["enrolled"] == scope["cases"] == 4 and scope["immutable"]
             and all(scope[k] == original[k] for k in ("domain", "root", "owner", "definition"))
             and scope["original_definition_version"] == original["definition_version"]
             and scope["original_graph_version"] == original["graph_version"] == 9
             and [v["number"] for v in versions] in ([9], [9, 10]), "article or denominator changed")
    scope = scope.copy()
    other = repair if repair is not None else original
    local = scope.pop("article_enrolled")
    _require(local == (3 if repair else 4) and scope.pop("repair_domain") == other["domain"]
             and scope.pop("repair_owner") == other["owner"] and
             (not repair or (other["slot"] == 0 and other["owner"] != original["owner"]
                             and other["domain"] != original["domain"])), "article scope changed")
    definitions, graphs = _fixtures("definitions.json"), _fixtures("graphs.json")
    old = versions[0]
    _require(old["id"] == original["definition_version"] and old["roots"] == 1
             and old["doc"]["definition_key"] == scope["definition_key"], "v9 root changed")
    # The pinned v9 assignments define five distinct principals. Repeated
    # roles must map to the same principal on every v9 and v10 occurrence.
    fixed = {n["node_key"]: n["fixed_principal_id"] for n in old["doc"]["nodes"]}
    actors = {fixed[n["key"]]: n["actor"] for n in definitions["article9"]["nodes"] if n["key"] in fixed}
    _require(actors.get(None) == 0 and len(actors) == 6 and set(actors.values()) == set(range(6)),
             "missing original role")
    before, prior_graph = _project(old, definitions["article9"], actors)
    _require(prior_graph == graphs["article9"], "original topology changed")
    if len(versions) == 1:
        _require(not receipts, "missing published graph")
        return None
    new = versions[1]
    _require(new["id"] != old["id"] and new["roots"] == 0 and new["publisher"] == scope["owner"]
             and new["published_at"] and new["doc"]["definition_key"] == scope["definition_key"]
             and _sign(new["doc"]) == new["native_digest"], "unverified publication")
    after, graph = _project(new, definitions["article10"], actors)
    _require(before != after and graph == graphs["article10"], "wrong article10 graph")
    if repair:
        # Same draft and CAS input, opposite Owner. The 404 is a distinct
        # failed publication receipt and cannot substitute for a success.
        denied = [r for r in receipts if r["principal_id"] == repair["owner"]]
        receipts = [r for r in receipts if r["principal_id"] != repair["owner"]]
        _require(len(denied) == 1, "missing foreign publication refusal")
        row = denied[0]
        expected = dict(commandType="DEFINITION_PUBLISH", command=dict(
            definitionVersionId=new["id"], expectedRevision=new["native_digest"]))
        _require(row["command_type"] == expected["commandType"] and row["request_hash"] == _sign(expected)
                 and row["receipt_status"] == "COMPLETED" and row["response_status"] == 404
                 and row["response_body"] == {"error": "definition_not_found"}
                 and row["response_digest"] == _sign(row["response_body"]) and row["completed_at"]
                 and row["purpose"] == "oc-foreign-publish" and row["target"] == new["id"]
                 and row["separators"] == 1, "wrong foreign publication refusal")
        scope.update(article_enrolled=local, foreign_publish_command=row["command_id"],
                     foreign_publish_response=row["response_status"], foreign_publish_error=row["response_body"]["error"])
    return dict(**scope, family="article10", definition_version=new["id"], graph_version=new["number"],
                status=new["status"], published_at=new["published_at"], new_instances=new["roots"],
                native_digest=new["native_digest"], original_definition_sha256=before, definition_sha256=after,
                graph_sha256=_sign(graph), **_commands(receipts, scope, new))
