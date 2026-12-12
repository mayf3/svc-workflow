"""Single entry point. Rebuild both products, check all gates, then run a fresh mission.

Outputs go to a new directory under this checkout's target/ only. Failing an
assertion stops admission. No calls to a production endpoint, no cloud agent.
"""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import baseline
import check_lean
import compatibility
import differential
import native
import inspect_evidence
from build_local import ADH, BASE, OWNER, PAIRED, ROOT, T7_PROBE, WORK, candidate, git, reference, setup
from isolate import require, run

MODULES = ["Attention", "Progress", "Isolation", "Witness", "Continuity", "Recovery", "Readback", "Vectors"]
LEDGER = "46da7fb159605b214252098efc03378c8d18fb28:formal/m5distributed/autonomy/round4/accepted/compare/fixed.tsv.gz"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def stamp():
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def current():
    return git("rev-parse", "HEAD").decode().strip()


def freeze():
    require(not git("status", "--porcelain", "--untracked-files=normal"), "use a clean project checkout")
    require(not git("diff", BASE, "--", "docs/specs", ".agents", "docs/architecture", "docs/product",
                    "PRODUCT-BOUNDARY.md", "Cargo.toml", "Cargo.lock"), "authority or dependencies changed")
    paths = git("ls-files", "-z", "--", "Cargo.toml", "Cargo.lock", "build.rs", "src", "tests", "migrations",
                "formal/handoff", "formal/unattended/*.py", "formal/unattended/model", "formal/unattended/fixtures",
                "formal/unattended/evidence/third_failed.json",
                "docs/evidence/human-executor-normalization-v2/exact-17-plan.tsv").decode().split("\0")
    files = {}
    for name in filter(None, paths):
        file = ROOT / name
        require(file.is_file() and not file.is_symlink(), f"non-file input {name}")
        files[name] = digest(file.read_bytes())
    return dict(commit=current(), base=BASE, source_count=len(files), paired={k: files[k] for k in PAIRED},
                input_sha256=digest(json.dumps(files, sort_keys=True).encode()),
                ledger=LEDGER, ledger_blob=git("rev-parse", "HEAD:formal/unattended/fixtures/fixed.tsv.gz").decode().strip(),
                rust=sp.check_output(["rustc", "-V"], text=True).strip(), python=sys.version.split()[0],
                schema_file="0044_decision_handoff_continuity.sql",
                schema_sha256=files["migrations/0044_decision_handoff_continuity.sql"])


def failure_control(builds):
    checks = {}
    for name, filters, cases in [(ADH, ["five_nonpersonal", "end_to_end_assistance_decision"], 2),
                                 (OWNER, ["review_not_accepted_has_no_resolve"], 1)]:
        r, logs = run(native.binary(name), filters, transport=name == OWNER, unavailable=True)
        (WORK / "log" / f"oracle-{name}.log").write_text(logs)
        require(r["binary_sha256"] == builds[name] and r["exit"] == 0 and r["passed"] == cases,
                "oracle control did not exercise the expected cases")
        obs = r["observations"]
        if name == ADH:
            negative = [x for x in obs if x["phase"] == "route"]
            require(len(negative) == 5 and sum(x["attempts"] for x in negative) == 10 and
                    all(x["cards"] == x["escalations"] == 0 for x in negative) and
                    r["oracle_unavailable_calls"] == 0 and
                    any(x["phase"] == "open" and x["list"] == x["exact"] == 1 for x in obs),
                    "managed controls should be independent of the legacy oracle")
        else:
            require(r["oracle_unavailable_calls"] == 1 and
                    obs == [dict(phase="legacy_review", cards=0, escalations=1)],
                    "legacy unavailable control changed")
        checks[name] = r
    # Run this after the real workflow vectors. Never pre-warm a failing
    # native gate or retry a lost verdict in the same acceptance run.
    r, logs = run(native.binary(T7_PROBE))
    (WORK / "log" / "oracle-paired.log").write_text(logs)
    require(r["binary_sha256"] == builds[T7_PROBE] and not r["exit"] and
            r["passed"] == 1 and len(r["observations"]) == 1, "oracle timing control failed")
    trial = r["observations"][0]
    require(trial["phase"] == "paired-oracle" and trial["timeout_ms"] == 500 and
            trial["delayed"]["result"] == "timeout" and len(trial["pairs"]) == 24,
            "missing oracle latency or timeout controls")
    require(all(p["fixed"]["result"] == ("locked" if p["node"] == "task" else "allow")
                for p in trial["pairs"]), "normal fixture unavailable")
    checks[T7_PROBE] = r
    return checks


def main():
    setup()
    out = Path(tempfile.mkdtemp(dir=WORK, prefix="unattended-"))
    print(out, flush=True)
    start = stamp()
    hashes = {}

    def save(name, value):
        data = (json.dumps(value, indent=2, sort_keys=True, ensure_ascii=False) + "\n").encode()
        target = out / ("index.pending" if name == "index" else name + ".json")
        with target.open("xb") as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        hashes[name + ".json"] = digest(data)

    source = freeze()
    summary_regression = native.summary_regression()
    save("source", source)
    prior_proof, _ = differential.compare_model(
        check_lean.check(MODULES, run_cases=True, revision=check_lean.ORIGINAL), scope=False)
    summary, model = differential.compare_model(check_lean.check([*MODULES, "Scope"], run_cases=True))
    require(summary["sha256_of_canonical_rows"] == prior_proof["sha256_of_canonical_rows"],
            "base drift changed the vector behavior")
    save("original_proof", prior_proof)
    controls = differential.ablation()
    save("proof", summary)
    save("controls", controls)
    prior = reference()
    old = baseline.measure()
    require(all(old[k]["binary_sha256"] == prior[k] for k in old), "frozen test substitution")
    save("baseline", old)
    built = candidate()
    stable = native.execute(built)
    require(stable["passed"] == 455, "native coverage changed")
    save("native", stable)
    comparison = differential.compare_native(old[ADH], stable["partitions"][ADH], model)
    require(comparison["new"]["wrong_pairs"] == 0, "stale projection")
    save("comparison", comparison)
    save("oracle", failure_control(built))
    cohorts = compatibility.comparison(prior, built)
    require(cohorts["new"]["passed"] == 73 and cohorts["new"]["failed"] == 0,
            "historical regression coverage changed")
    save("compatibility", cohorts)
    save("history", compatibility.check_history(source["commit"], old, stable, cohorts))
    require(freeze() == source, "input drift before launch")
    # Single isolated start. No node-specific decisions in this verifier.
    launched = stamp()
    record, _ = run(native.binary(ADH), exercise=True, timeout=600)
    stopped = stamp()
    negatives = differential.compare_exercise(record, controls, built[ADH], prior[ADH])
    require(len(negatives) == len(set(negatives)) == 14, "missing adverse controls")
    save("independent", record["independent"])
    save("provenance_controls", dict(rejected=negatives, summary_regression=summary_regression))
    require(freeze() == source, "input drift during exercise")
    save("mission", record)
    for name, h in hashes.items():
        require(digest((out / name).read_bytes()) == h, f"receipt mismatch {name}")
    save("index", dict(start=start, launch=launched, stop=stopped, end=stamp(), sha256=hashes.copy(),
                       source_commit=source["commit"], isolated="PASS", production="NOT_RUN",
                       business_acceptance="UNKNOWN", external_delivery="NOT_RUN",
                       policy="finite-catalogue; synthetic actors; no external authorization inferred",
                       supervision="one launcher; bounded restarts; no manual advance API"))
    inspect_evidence.inspect(out, hashes["index.json"], pending=True)
    require(freeze() == source, "input drift during archive replay")
    (out / "index.pending").replace(out / "index.json")
    fd = os.open(out, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)
    print("Isolated checks and original submission verified.", flush=True)
    print("Index SHA-256", hashes["index.json"], flush=True)


if __name__ == "__main__":
    main()
