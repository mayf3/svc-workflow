"""Project a redacted graph and emit checkable path and potential certificates."""
import json
from collections import Counter, deque
from pathlib import Path

HERE = Path(__file__).resolve().parent
FAMILY = {
    "bip_article_pipeline_v5_blog_author_202609": "article",
    "global-stall-governance-recovery-v1": "repair",
    "single_platform_dist_v1": "distribution",
}
SCHEMAS = {"advance-to-outline-review": "outline", "verified": "verdict",
           "authorized_publish": "consent", "verify_done": "readback",
           "advance-to-publishing": "approval"}
# "approval" is the pre-publication boundary, not evidence that a human consented.
OBJECTIVES = {
    "repair": ("repair9", "step_2", "done"),
    "article": ("article9", "outline_review", "completed"),
    "review": ("article9", "outline_review", "approval"),
    "candidate": ("article10", "outline_review", "completed"),
    "distribution": ("distribution7", "waiting_authorization", "done"),
    "failed": ("distribution7", "waiting_authorization", "publish_failed"),
}
SAMPLE = ["repair", "article", "distribution", "distribution"]


def require(condition, note):
    if not condition:
        raise ValueError(note)


def project(raw):
    require(raw["readOnly"] == "on", "not a read-only observation")
    shape, schemas = {}, {}
    for g in raw["graphs"]:
        family = FAMILY[g["definition_key"]] + str(g["v"])
        require(g["version_status"] == "PUBLISHED" and family not in shape, family)
        nodes = [n["key"] for n in g["nodes"]]
        require(nodes and len(nodes) == len(set(nodes)), "unique node names required")
        edges = []
        for e in g["edges"]:
            edges.append([nodes.index(e["from"]), nodes.index(e["to"]), e["effect"]])
            if e["key"] in SCHEMAS:
                key = SCHEMAS[e["key"]] + str(g["v"])
                require(key not in schemas and e["schema"], "missing schema " + key)
                schemas[key] = e["schema"]
        shape[family] = {"nodes": nodes, "edges": sorted(edges),
                         "terminal": [n["key"] for n in g["nodes"] if n["type"] == "TERMINAL"]}
    targets = raw["targets"]
    require(len({r["key"] for r in targets}) == len(targets), "ambiguous targets")
    require(all(r["assistance"] == "OWNER_PENDING" and not r["cancelled"] and
                not r["archived"] and r["visit"] is not None for r in targets), "recalculate cuts")
    require(raw["pendingAuthority"]["liveOrigins"] == len(SAMPLE), "recount business cohort")
    require(Counter((FAMILY[r["family"]] + str(r["v"]), r["entry"]) for r in targets)
            == Counter(OBJECTIVES[k][:2] for k in SAMPLE), "new case shape")
    return shape, schemas


def compare(raw):
    graphs, schemas = project(raw)
    require(schemas == json.loads((HERE / "schemas.json").read_bytes()), "schema changed")
    require(graphs == json.loads((HERE / "graphs.json").read_bytes()), "graph changed")


def certificate(g, source, end):
    nodes = g["nodes"]
    s, t = map(nodes.index, (source, end))
    edges = [(a,b) for a,b,e in g["edges"]]
    require(all(e in ("RETURN","ADVANCE","TERMINATE") for _,_,e in g["edges"]), "edge classification")
    queue, back, rank = deque([t]), {}, {t: 0}
    while queue:
        k = queue.popleft()
        for a,b in edges:
            if b == k and a not in rank:
                back[a], rank[a] = b, rank[k] + 1
                queue.append(a)
    path = []
    i = s
    while i != t:
        i = back[i]
        path.append(i)
    return s, t, edges, [rank.get(i, len(nodes)) for i in range(len(nodes))], path


def generate():
    graphs = json.loads((HERE / "graphs.json").read_text())
    lines = ["import Route", "", "set_option autoImplicit false", "namespace Routes", "open Route", ""]
    signatures = {}
    for name, (family, source, end) in OBJECTIVES.items():
        g = graphs[family]
        require((end in g["terminal"]) == (name != "review"), "unexpected endpoint type")
        s,t,edges,rank,path = certificate(g, source, end)
        signatures[name] = f"{name}G {s} {t}"
        lines += [
            f"-- {family}  {source} → {end}",
            f"def {name}G : Graph := {edges}",
            f"def {name}R (i : Nat) : Nat := ({rank} : List Nat)[i]?.getD 0",
            f"theorem {name}_distance : Exact {signatures[name]} {len(path)} := by",
            f"  exact exact_distance {name}R {path} (by decide) (by decide)",
            "    (by decide) (by decide) (by decide)", ""]
    lines += ["theorem cohort_lower {a b c d u v w x : Nat}"]
    for k,n,m in zip(SAMPLE,"abcd","uvwx"):
        lines += [f"    (h{n} : Ordinary {signatures[k]} {n} {m})"]
    lines += ["    : 16 ≤ a+b+c+d ∧ 4 ≤ u+v+w+x ∧ 20 ≤ a+b+c+d+u+v+w+x := by"]
    for k,n in zip(SAMPLE,"abcd"):
        lines += [f"  have p{n} := resolved_bound {k}_distance h{n}"]
    lines += ["  omega", "", "end Routes", ""]
    return "\n".join(lines)


if __name__ == "__main__":
    print(generate(), end="")
