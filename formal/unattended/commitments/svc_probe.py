"""Compare real pinned transition handling in a temporary, isolated test cluster."""
import hashlib
import json
from pathlib import Path
import shutil
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import build_local as b
import isolate

REV = "6ba73344cb572ccdff78e2bf5221cba350fb7002"


def probe(include_suites=False):
    b.setup()
    suites = ["25_workflow_assistance", b.OWNER, b.ADH, "08_responsibility_register_guards",
              "41_responsibility_lease_and_archive"] if include_suites else []
    with tempfile.TemporaryDirectory(dir=b.WORK, prefix="comp-") as tmp:
        folder = Path(tmp)
        b.archive(REV, folder)
        tests = folder / "tests"
        support = tests / "fixture"
        support.mkdir()
        source = (tests / "25_workflow_assistance/helpers.rs").read_text()
        for before, after in (
            ("version_status, context_schema)", "version_status, semantic_model_version, context_schema)"),
            ("1,'DRAFT','{", "1,'DRAFT',3,'{"),
            ("'Draft',0,'DRAFT','WORKFLOW_CREATOR'", "'Draft',0,'TASK','WORKFLOW_CREATOR'"),
        ):
            if source.count(before) != 1:
                raise RuntimeError("fixture adapter no longer matches")
            source = source.replace(before, after)
        (support / "mod.rs").write_text(source)
        shutil.copyfile(HERE / "schemas.json", support / "schemas.json")
        for test in ("compare.rs", "worker.rs"):
            shutil.copyfile(HERE / test, tests / test)
        digests = b.build(folder, "commitments", ["compare", "worker", *suites])
        result = {"rev": REV, "fixture_sha256": hashlib.sha256(source.encode()).hexdigest(),
                  "inputs": {name: hashlib.sha256((HERE / name).read_bytes()).hexdigest()
                             for name in ("schemas.json", "compare.rs", "worker.rs")}, "checks": {}}
        for name, digest in digests.items():
            record, logs = isolate.run(b.WORK / "bin" / ("commitments_" + name), source=folder)
            if record["exit"] or record["failed"] or record["binary_sha256"] != digest:
                raise RuntimeError(logs[-1800:])
            if name == "compare":
                rows = [json.loads(line.split("DRN ", 1)[1]) for line in logs.splitlines() if "DRN " in line]
                if len(rows) != 20 or len({x["probe"] for x in rows}) != len(rows):
                    raise RuntimeError("missing or duplicate results")
                result["probes"] = rows
            if name == "worker":
                rows = [json.loads(line.split("WPB ", 1)[1]) for line in logs.splitlines() if "WPB " in line]
                if len(rows) != 13:
                    raise RuntimeError("worker coverage")
                result["worker"] = rows
            result["checks"][name] = record
        print(json.dumps(result, indent=2))


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser()
    parser.add_argument("--suites", action="store_true")
    probe(parser.parse_args().suites)
