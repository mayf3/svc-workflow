#!/usr/bin/env python3
"""Audit the Svc projection and exercise its exact compiled JSON entry point."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent
REPO = ROOT.parents[1]
sys.path.insert(0, str(ROOT.parent))
sys.path.insert(0, str(ROOT))
from cases import trials
from owner_followup.verify import audit_source, hashes, parse_audit, without_comments


MODEL = "SvcRefinement"
NAMES = """binding sameEpoch replayAppend failedPrefix noDuplicateStep freshCons simulate
Trace.size Trace.rowAt Trace.contiguous Trace.ordered Trace.edges forwardOnly accepts_sound wrongSize escalationAnchor
resolutionAnchor check_sound freshTail realize check_complete""".split()
INPUTS = [
    "formal/chain_refinement/SvcRefinement.lean",
    "formal/chain_refinement/cases.py",
    "formal/chain_refinement/verify.py",
    "formal/owner_followup/verify.py",
    "docs/specs/SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md",
    "docs/specs/SVC_WORKFLOW_EXECUTION_CONTROL_V3.md",
    "docs/specs/SVC_WORKFLOW_ASSISTANCE_CHAIN_CONFORMANCE_V1.md",
    "migrations/0001_identity_domain.sql",
    "migrations/0004_workflow_events.sql",
    "src/domain/workflow_instance/events.rs",
    "migrations/0005_command_audit.sql",
    "src/store/postgres/workflow_instance_repository/create_transaction/facts.rs",
    "src/store/postgres/workflow_instance_repository/assistance_transaction.rs",
    "src/store/postgres/workflow_instance_repository/transition_helpers.rs",
    "src/store/postgres/workflow_instance_repository/query_owner_assistance_resume_evidence.rs",
    "src/store/postgres/decision_handoff.rs",
]
DRIVER = """
import SvcRefinement
open Lean

def main : IO Unit := do
  let input ← IO.getStdin
  repeat
    let line ← input.getLine
    if line.isEmpty then break
    let .ok lane := Json.parse line | throw (IO.userError "Invalid test JSON")
    IO.println (Chain.Svc.check lane)
"""


def run(lean, work, *args, data=None):
    env = {**os.environ, "LEAN_PATH": str(work)}
    for key in ("LEAN_SRC_PATH", "LEAN_SYSROOT"):
        env.pop(key, None)
    p = subprocess.run([lean, *args], cwd=work, env=env, text=True, capture_output=True, input=data, timeout=180)
    if p.returncode:
        raise RuntimeError(p.stdout[-1800:] + p.stderr[-1800:])
    return p.stdout


def verify(lean, work):
    version = run(lean, work, "--short-version").strip()
    if version != "4.19.0":
        raise ValueError(f"Need Lean 4.19.0, got {version}")
    source = ROOT / f"{MODEL}.lean"
    text = without_comments(source.read_text())
    if re.findall(r"^import\s+(.+)$", text, re.M) != ["Lean"]:
        raise ValueError("Unexpected imports")
    if re.search(r"\b(sorry|admit|axiom|unsafe|partial|native_decide|implemented_by|run_elab|run_tac)\b", text):
        raise ValueError("Unsupported declaration or proof step")
    if re.findall(r"^theorem\s+(\S+)", text, re.M) != NAMES:
        raise ValueError("Check declared theorem inventory")
    shutil.copyfile(source, work / source.name)
    names = ["Chain.Svc." + name for name in NAMES]
    (work / "Audit.lean").write_text(audit_source([MODEL], names))
    (work / "Driver.lean").write_text(DRIVER)
    run(lean, work, "-DwarningAsError=true", "-o", MODEL + ".olean", source.name)
    results = run(lean, work, "-DwarningAsError=true", "Audit.lean")
    named, compiled = parse_audit(results, [MODEL], names)
    labels, controls, expected = zip(*trials())
    if len(set(labels)) != len(labels) or not any(expected) or all(expected):
        raise ValueError("Missing, duplicate or one-sided controls")
    data = "".join(json.dumps(row, separators=(",", ":")) + "\n" for row in controls)
    actual = run(lean, work, "-DwarningAsError=true", "--run", "Driver.lean", data=data).splitlines()
    for label, response, want in zip(labels, actual, expected, strict=True):
        if response != str(want).lower():
            raise ValueError(f"Unexpected check result for {label}")
    return dict(lean=version, theorems=len(named), axioms=named,
                declarations=len(compiled["declarations"]), accepted=sum(expected),
                rejected=len(expected)-sum(expected), controls_sha256=hashlib.sha256(data.encode()).hexdigest())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lean", default="lean", help="Lean 4.19.0 executable")
    parser.add_argument("--out", type=Path, help="Optional directory for the verification receipt")
    args = parser.parse_args()
    lean = shutil.which(args.lean)
    if not lean:
        raise ValueError("Lean not found")
    inputs = [REPO / p for p in INPUTS]
    before = hashes(inputs, REPO)
    with tempfile.TemporaryDirectory(prefix="svc-refinement-") as scratch:
        report = verify(str(Path(lean).absolute()), Path(scratch))
    if before != hashes(inputs, REPO):
        raise ValueError("Proof or reference inputs changed during verification")
    report.update(status="PASS_SVC_LANE_PROJECTION", inputs=before)
    if args.out:
        args.out.mkdir(parents=True, exist_ok=True)
        (args.out / "verification.json").write_text(json.dumps(report, sort_keys=True, indent=2) + "\n")
    print(json.dumps({k: v for k, v in report.items() if k not in ("axioms", "inputs")}))


if __name__ == "__main__":
    main()
