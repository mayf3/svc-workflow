"""Pure projection from a private readback to identifier-free test graphs."""
from pathlib import Path
import hashlib
import json
import re
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from routes import compare, FAMILY, require
from material import sha


def graph_inputs(raw):
    compare(raw)
    graphs = {}
    for doc in raw["graphs"]:
        key = FAMILY[doc["definition_key"]] + str(doc["v"])
        require(doc["semantic_model_version"] == 3 and not doc["auto_intake"], "not baseline")
        nodes = doc["nodes"]
        require(all(not n["metadataKeys"] and n["order"] == i for i,n in enumerate(nodes)), "node shape")
        edges = []
        for e in doc["edges"]:
            require(set(e["metadataKeys"]) <= {"m3_incident", "allowedActors"}, "edge metadata")
            require(len(e["permittedOrdinals"]) == (e["numAllowed"] or 0), "unmapped actor")
            edges.append({k:e[k] for k in ("key","from","to","effect","schema","permittedOrdinals")})
        graphs[key] = {"context":doc["ctx"], "nodes":nodes, "edges":edges}
    require(not re.search(r"(/Users/|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-)",json.dumps(graphs)), "private coordinates")
    return graphs


def compiled():
    """Build synthetic, structurally valid controls with no external semantics."""
    digest = sha(b"fixture note")
    values = {"outlineRef":"local.md", "outlineSha256":digest,
              "artifactTransport":{"sourcePath":"local.md","sha256":digest,"mode":"text","body":"fixture note"},
              "reviewVerdict":"pass", "verificationResult":"passed", "testExitCodeZero":True,
              "controlPlaneCheck":True, "acceptanceVerdict":"PASS", "gitCommitSha":"1"*40,
              "gitBranchOrPrUrl":"https://fixture.invalid/example", "draftSha256":digest,
              "selfCheck":{}, "sourceRefs":["fixture"], "materialRefs":["fixture"],
              "distributionInstances":[{"instanceId":"local-only","platform":"fixture"}],
              "evidenceRefs":[{"artifactId":"fixture", "sha256":digest, "mediaType":"text/plain"}],
              "url":"https://fixture.invalid/post","githubUrl":"https://fixture.invalid/source",
              "platform":"fixture", "contentVersion":"fixture-v1"}
    graphs=json.loads((HERE/"definitions.json").read_bytes())
    for key,g in graphs.items():
        g["fixtureContext"]={k:"fixture" for k in (g["context"] or {}).get("required",[])}
        if key=="distribution7":
            g["fixtureContext"]["sourceUrl"]="https://fixture.invalid/content"
        for edge in g["edges"]:
            if edge["effect"] == "RETURN":
                continue
            schema=edge["schema"] or {}
            edge["fixture"]={k:values.get(k,"fixture only") for k in schema.get("required",[])}
            if edge["key"]=="advance_1":
                edge["fixture"]={"summary":"local control"}
    return graphs


def sign(obj):
    return hashlib.sha256(json.dumps(obj,ensure_ascii=False,sort_keys=True,separators=(",",":")).encode()).hexdigest()


def run():
    import shutil
    import tempfile
    from svc_probe import b, isolate, REV

    b.setup()
    inputs = compiled()
    with tempfile.TemporaryDirectory(dir=b.WORK, prefix="proj-") as tmp:
        folder = Path(tmp)
        b.archive(REV, folder)
        tests = folder / "tests"
        support = tests / "fixture"
        support.mkdir()
        shutil.copyfile(tests / "25_workflow_assistance/helpers.rs", support / "mod.rs")
        (support / "all.json").write_text(json.dumps(inputs,ensure_ascii=False,sort_keys=True))
        shutil.copyfile(HERE / "reference.json", support / "reference.json")
        shutil.copyfile(HERE / "matrix.rs", support / "matrix.rs")
        (tests / "paths.rs").write_text((HERE/"paths.rs").read_text()+'\ninclude!("fixture/matrix.rs");\n')
        digest = b.build(folder, "commitments", ["paths"])["paths"]
        binary = b.WORK / "bin/commitments_paths"
        record, logs = isolate.run(binary, ("--exact","run_paths"), source=folder)
        if record["exit"] or record["failed"] or record["binary_sha256"] != digest:
            raise RuntimeError(logs[-1500:])
        rows = [json.loads(line.split("PATH ", 1)[1]) for line in logs.splitlines() if "PATH " in line]
        require(len(rows)==8 and len({r["mode"] for r in rows})==8,"incomplete path coverage")
        require(logs.count("CROSS thin_reference_rejected")==1,"reference check")
        record2, second = isolate.run(binary, ("--exact","recovery_matrix"), source=folder)
        if record2["exit"] or record2["failed"] or record2["binary_sha256"] != digest:
            raise RuntimeError(second[-2000:])
        runs=[json.loads(line.split("MATRIX ",1)[1]) for line in second.splitlines() if "MATRIX " in line]
        require([r["mask"] for r in runs] == list(range(16)), "missing recovery controls")
        print(json.dumps({"matrix":runs,"matrixTest":record2,"matrixHash":sha((HERE/"matrix.rs").read_bytes()),
                          "thinReferenceRejected":True,"rev":REV,"inputHash":sign(inputs),"record":record, "paths":rows,
                          "sourceHash":sha((HERE / "paths.rs").read_bytes())},indent=2))


if __name__ == "__main__":
    run()
