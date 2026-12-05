#!/usr/bin/env python3
"""Replay the handoff proofs and check that each negative control fails for its intended reason."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

MODELS = Path(__file__).resolve().parent
LEAN_CHECKS = {
    "DirectedHandoff": {"at_most_one_original_start", "resume_requires_committed_resolve", "directed_human_chain"},
    "DecisionEligibility": {"ask_requires_verified_new_reason", "ordinary_or_unclassified_creates_no_escalation",
                            "opposite_channels_cannot_overwrite"},
    "TechnicalCustody": {"every_trace_has_exactly_one_holder", "every_trace_is_rediscoverable",
                         "release_before_acceptance_loses_duty", "independent_command_keeps_own_budget",
                         "same_command_consumes_carried_remainder", "same_command_budget_never_increases",
                         "page_shared_deadline_rejects_timely_second_command"},
}
INVARIANTS = {"Types", "AtMostOnce", "OriginalWire", "ExactDuty", "SafeHuman"}
PROPERTIES = {"FirstAdmission", "TechnicalGetsRepair", "CommitReadback", "PersonSeesDuty",
              "AnswerCanResume", "NoFalseSuccess"}

# Some TLC runs report a generic temporal violation. In that case the config must name just one property.
TEMPORAL_ERRORS = {"LostDuty": "FirstAdmission", "TechnicalGate": "TechnicalGetsRepair"}
INVARIANT_ERRORS = {
    "LostReceipt": "AtMostOnce", "WrongAnswer": "SafeHuman",
    "WrongIntent": "OriginalWire", "Witness": "NoPositiveWitness",
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(args, workdir, log):
    result = subprocess.run(args, cwd=workdir, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, text=True, timeout=300)
    log.write_text(result.stdout)
    return result.returncode, result.stdout


def check_positive_config(case, config):
    if case not in ("", "Safety"):
        return
    expected = {
        "SPECIFICATION": {"SafetySpec" if case else "Spec"},
        "CONSTANT": {"Variant", "=", '"normal"'},
        "INVARIANTS": INVARIANTS,
        "PROPERTIES": {"NoFalseSuccess"} if case else PROPERTIES,
    }
    actual = {}
    for line in config.read_text().splitlines():
        if line.strip():
            directive, *values = line.split()
            if directive in actual:
                raise RuntimeError(f"Duplicate directive in {config.name}: {directive}")
            actual[directive] = set(values)
    if expected != actual:
        raise RuntimeError(f"Positive configuration does not check the required obligations: {config.name}")


def check_lean(module, lean, results):
    source = MODELS / (module + ".lean")
    body = source.read_text()
    names = re.findall(r"^theorem (\w+)\b", body, re.M)
    if not LEAN_CHECKS[module].issubset(names) or len(names) != len(set(names)):
        raise RuntimeError(f"Missing or duplicate named theorem in {source}")
    qualified = [f"Proposed.{module}.{name}" for name in names]
    with tempfile.TemporaryDirectory() as workdir:
        audit = Path(workdir) / "Audit.lean"
        audit.write_text(body + "\n" + "\n".join(f"#print axioms {name}" for name in qualified) + "\n")
        log = results / (module + ".log")
        code, output = run([str(lean), "-DwarningAsError=true", audit.name], workdir, log)
    pattern = r"'([^']+)' (?:does not depend on any axioms|depends on axioms:\s*\[([^\]]*)\])"
    records = re.findall(pattern, output)
    deps = {dep.strip() for _, listed in records for dep in listed.split(",") if dep.strip()}
    if code or {name for name, _ in records} != set(qualified) or deps - {"propext", "Quot.sound"}:
        raise RuntimeError(f"Lean theorem/axiom audit failed for {module}; see {log}")
    return {"sha256": digest(source), "theorems": len(names), "axioms": sorted(deps)}


def check_tlc(case, jar, results):
    model = MODELS / "DurableHandoff.tla"
    config = MODELS / f"DurableHandoff{case}.cfg"
    check_positive_config(case, config)
    log = results / f"{case or 'normal'}.log"
    with tempfile.TemporaryDirectory() as workdir:
        shutil.copy(model, workdir)
        shutil.copy(config, workdir)
        code, output = run(["java", "-cp", str(jar), "tlc2.TLC", "-workers", "1",
                            "-seed", "20261202", "-fp", "0", "-noGenerateSpecTE",
                            "-config", config.name, model.name], workdir, log)
    count = re.search(r"(\d+) states generated, (\d+) distinct states found, (\d+) states left on queue", output)
    success = code == 0 and "No error has been found" in output and count is not None and count[3] == "0"
    if case in TEMPORAL_ERRORS:
        properties = re.findall(r"^PROPERT(?:Y|IES)\s+(.+)$", config.read_text(), re.M)
        success = (properties == [TEMPORAL_ERRORS[case]] and code == 13
                   and (f"Temporal property {TEMPORAL_ERRORS[case]} was violated" in output
                        or "Temporal properties were violated" in output))
    if case in INVARIANT_ERRORS:
        success = code == 12 and f"Invariant {INVARIANT_ERRORS[case]} is violated" in output
    actions = re.findall(r"^State \d+: <(\w+)", output, re.M)
    if case == "Witness":
        remaining = iter(actions)
        required = ["AcceptA", "Admit", "Show", "BadAnswer", "Answer", "Resolve", "Resume"]
        success = success and all(step in remaining for step in required) and "AckOriginal" in actions
    if not success or not count or int(count[2]) < 2:
        raise RuntimeError(f"Unexpected {case or 'normal'} result (exit {code}); see {log}")
    return {"exit": code, "generated": int(count[1]), "distinct": int(count[2]),
            "config_sha256": digest(config), "trace": actions}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lean", required=True, type=Path, help="Path to the Lean 4.19 binary")
    parser.add_argument("--tla-jar", required=True, type=Path, help="Path to the local tla2tools.jar")
    parser.add_argument("--out", required=True, type=Path, help="A new directory for logs and results")
    args = parser.parse_args()
    results = args.out.resolve()
    results.mkdir(parents=True, exist_ok=False)
    lean = args.lean.resolve(strict=True)
    jar = args.tla_jar.resolve(strict=True)
    version = subprocess.check_output([str(lean), "--version"], text=True).strip()
    receipt = {"lean_version": version, "tla_jar_sha256": digest(jar),
               "model_sha256": digest(MODELS / "DurableHandoff.tla"), "lean": {}, "tlc": {}}
    for module in LEAN_CHECKS:
        receipt["lean"][module] = check_lean(module, lean, results)
    for case in ("", "Safety", *TEMPORAL_ERRORS, *INVARIANT_ERRORS):
        receipt["tlc"][case or "normal"] = check_tlc(case, jar, results)
    report = results / "results.json"
    report.write_text(json.dumps(receipt, indent=2) + "\n")
    print(report)


if __name__ == "__main__":
    main()
