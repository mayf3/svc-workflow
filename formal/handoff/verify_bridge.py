#!/usr/bin/env python3
"""Verify all 6 Lean 4.19 handoff formal models (zero warnings, zero sorryAx).

Covers both the original CTR-ADH-001..007 foundation modules and the cross-repo
HUMAN_REQUIRED <-> personal bridge modules:
  1. DirectedHandoff.lean
  2. DecisionEligibility.lean
  3. TechnicalCustody.lean
  4. QuestionRevision.lean (multi-revision lifecycle & 24h deadline immutability)
  5. DecisionAuthority.lean (6-role authority & revocation-epoch matrix)
  6. T7ClassificationComposition.lean (WPBC-T7 <-> CTR-ADH-007 reconciliation)
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

MODELS = Path(__file__).resolve().parent

MODULES = {
    "DirectedHandoff": {
        "at_most_one_original_start",
        "resume_requires_committed_resolve",
        "directed_human_chain",
    },
    "DecisionEligibility": {
        "ask_requires_verified_new_reason",
        "ordinary_or_unclassified_creates_no_escalation",
        "opposite_channels_cannot_overwrite",
    },
    "TechnicalCustody": {
        "every_trace_has_exactly_one_holder",
        "every_trace_is_rediscoverable",
        "release_before_acceptance_loses_duty",
        "independent_command_keeps_own_budget",
    },
    "QuestionRevision": {
        "initQuestion_wellFormed",
        "transition_preserves_identity_and_deadline",
        "transition_preserves_wellFormed",
        "stale_revision_rejected",
        "closed_case_rejects_answer",
        "submit_never_auto_resolves",
        "supersede_retires_old_and_preserves_answer",
        "decline_blocks_subsequent_choose",
        "committed_answer_immutable",
    },
    "DecisionAuthority": {
        "global_coordinator_has_zero_decision_authority",
        "domain_owner_cannot_forge_human_answer",
        "human_or_personal_obo_cannot_resolve",
        "missing_verifier_proof_blocks_answer",
        "verifier_proof_mismatch_rejects_answer",
        "revoked_human_epoch_invalidates_read_and_answer",
        "revoked_designation_invalidates_read_and_answer",
        "managed_case_rejects_ordinary_resolve",
        "managed_case_without_valid_effect_rejects_resolve",
        "positive_authorized_paths_reachable",
    },
    "T7ClassificationComposition": {
        "legacy_t7_allows_technical_retry_exhaustion",
        "legacy_t7_fails_open_on_oracle_outage",
        "rounds_exhaustion_never_creates_personal_card",
        "technical_failure_stays_owner_pending_despite_kmax_or_outage",
        "oracle_outage_fails_closed_for_unverified_packets",
        "verified_personal_decision_reaches_personal_card_immediately",
        "broker_fast_reject_never_blocks_verified_personal",
        "concrete_reconciliation_witnesses",
    },
}

ALLOWED_AXIOMS = {"propext", "Quot.sound"}


def find_lean(explicit: str | None = None) -> str:
    if explicit:
        return explicit
    elan = shutil.which("elan") or str(Path.home() / ".elan" / "bin" / "elan")
    if Path(elan).is_file():
        env = dict(os.environ)
        env["ELAN_TOOLCHAIN"] = "leanprover/lean4:v4.19.0"
        res = subprocess.run([elan, "which", "lean"], env=env, capture_output=True, text=True)
        if res.returncode == 0 and res.stdout.strip():
            return res.stdout.strip()
    return shutil.which("lean") or "lean"


def audit_module(module: str, lean_bin: str) -> dict:
    src = MODELS / f"{module}.lean"
    body = src.read_text(encoding="utf-8")
    names = re.findall(r"^theorem (\w+)\b", body, re.M)
    required = MODULES[module]
    missing = required - set(names)
    if missing:
        raise RuntimeError(f"Missing required theorem(s) in {src.name}: {sorted(missing)}")
    if len(names) != len(set(names)):
        raise RuntimeError(f"Duplicate theorem names in {src.name}")

    # Strip any existing #print axioms lines so we audit every declared theorem uniformly.
    cleaned = "\n".join(
        line for line in body.splitlines() if not line.strip().startswith("#print axioms")
    )
    qualified = [f"Proposed.{module}.{n}" for n in names]
    audit_src = cleaned + "\n" + "\n".join(f"#print axioms {q}" for q in qualified) + "\n"

    with tempfile.TemporaryDirectory() as tmp:
        audit_file = Path(tmp) / f"{module}_Audit.lean"
        audit_file.write_text(audit_src, encoding="utf-8")
        res = subprocess.run(
            [lean_bin, "-DwarningAsError=true", str(audit_file)],
            capture_output=True,
            text=True,
            check=False,
        )
    output = res.stdout + "\n" + res.stderr
    if res.returncode != 0:
        raise RuntimeError(f"Lean check failed for {module} (exit {res.returncode}):\n{output}")
    if "sorryAx" in output:
        raise RuntimeError(f"Unexpected sorryAx in {module}:\n{output}")

    pattern = r"'([^']+)' (?:does not depend on any axioms|depends on axioms:\s*\[([^\]]*)\])"
    records = re.findall(pattern, output)
    observed_names = {name for name, _ in records}
    if observed_names != set(qualified):
        raise RuntimeError(
            f"Theorem axiom audit mismatch in {module}: "
            f"missing={sorted(set(qualified) - observed_names)}"
        )
    deps = {dep.strip() for _, listed in records for dep in listed.split(",") if dep.strip()}
    unexpected = deps - ALLOWED_AXIOMS
    if unexpected:
        raise RuntimeError(f"Unexpected axiom(s) in {module}: {sorted(unexpected)}")
    return {"theorems": len(names), "axioms": sorted(deps)}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lean", default=None, help="Explicit Lean 4.19 binary path")
    args = parser.parse_args()
    lean_bin = find_lean(args.lean)
    summary = {}
    total = 0
    for module in MODULES:
        info = audit_module(module, lean_bin)
        summary[module] = info
        total += info["theorems"]
    print(
        json.dumps(
            {
                "status": "PASS",
                "total_theorems": total,
                "modules": summary,
            },
            ensure_ascii=False,
        )
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
