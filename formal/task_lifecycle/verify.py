"""Build the five-state model and audit its compiled declarations using the repository verifier."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parent
AUDITOR = ROOT.parent / "wake" / "verify.py"
MODULES = ("FiveState", "Census", "FloorChecks")
REQUIRED = {
    "FiveState": {"cancelled_requires_prior_escalation_and_authorized_consent", "task_identity_stable",
                  "cancel_has_later_issuance_exact_scope_and_signer", "no_authorized_cancel_unreachable",
                  "authorized_over_continuous_source_window", "completed_requires_trusted_original_acceptance",
                  "deferral_requires_trusted_personal_approval", "due_tick_restores_and_marks_recheck",
                  "personal_defer_keeps_other_designated_recipient", "terminal_phase_absorbs_every_trace",
                  "consumed_fact_replay_is_noop", "conflicting_receipt_ref_rejected",
                  "reachable_archive_requires_terminal_source_observation", "tick_never_changes_archive",
                  "same_number_replacement_cannot_reuse_original_facts",
                  "answered_newer_question_blocks_late_old_question_and_cancel"},
    "Census": {"five_counts_sum", "counts_for_sixty", "census_after_traces", "report_cannot_omit_original",
               "report_cannot_invent_status", "faithful_has_unique_ids", "sixty_verified_rows",
               "rows_match_original_statuses", "all_traces_preserve_register", "same_id_substitution_breaks_register"},
    "FloorChecks": {"silence_cannot_cancel", "postpone_does_not_authorize_cancellation",
                    "archive_must_preserve_business_status", "valid_cancel_is_reachable",
                    "original_acceptance_is_required"},
}


def fingerprint(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lean", default="lean")
    parser.add_argument("--out", type=Path, help="Optional path for the JSON verification receipt")
    args = parser.parse_args()
    lean = shutil.which(args.lean)
    if not lean:
        parser.error("Lean executable not found")
    # Retain the elan proxy name when it is a symlink. Its argv[0] selects the tool.
    lean = os.path.abspath(lean)
    pinned = (ROOT / "lean-toolchain").read_text().strip()
    version = subprocess.check_output([lean, "--short-version"], cwd=ROOT, text=True).strip()
    if pinned != "leanprover/lean4:v" + version:
        raise ValueError(f"Expected {pinned}, got Lean {version}")
    # Compile only the snapshotted modules and the pinned toolchain's standard library.
    env = {k: v for k, v in os.environ.items() if k not in {"LEAN_PATH", "LEAN_SRC_PATH", "LEAN_SYSROOT"}}
    auditor = runpy.run_path(str(AUDITOR))
    inputs = [ROOT / (module + ".lean") for module in MODULES]
    inputs += [ROOT / "lean-toolchain", ROOT / "verify.py", AUDITOR]
    snapshots = {path: path.read_bytes() for path in inputs}
    names = []
    groups = {}
    with tempfile.TemporaryDirectory(prefix="workflow-lifecycle-") as directory:
        work = Path(directory)
        (work / "lean-toolchain").write_bytes(snapshots[ROOT / "lean-toolchain"])
        env["LEAN_PATH"] = str(work)
        for module in MODULES:
            filename = module + ".lean"
            data = snapshots[ROOT / filename]
            source = auditor["without_comments"](data.decode())
            found = re.findall(r"^theorem\s+(\w+)\b", source, re.M)
            if not REQUIRED[module].issubset(found) or len(set(found)) != len(found):
                raise ValueError(f"Missing or duplicated public property in {filename}")
            if re.search(r"\b(sorry|admit|axiom|native_decide|run_tac|run_elab|implemented_by)\b", source):
                raise ValueError(f"Disallowed proof shortcut in {filename}")
            groups[module] = len(found)
            names.extend("Proposed.FiveState." + n for n in found)
            (work / filename).write_bytes(data)
            subprocess.run([lean, "-DwarningAsError=true", "-o", module + ".olean", filename],
                           check=True, cwd=work, env=env, timeout=180)
        audit = auditor["audit_source"](list(MODULES), names)
        (work / "AxiomAudit.lean").write_text(audit)
        output = subprocess.check_output([lean, "-DwarningAsError=true", "AxiomAudit.lean"],
                                         text=True, cwd=work, env=env, timeout=180)
        named, compiled = auditor["parse_audit"](output, list(MODULES), names)
    if any(path.read_bytes() != data for path, data in snapshots.items()):
        raise RuntimeError("Verification inputs changed during the build")
    receipt = {"result": "PASS_MODEL", "lean_version": version, "public_theorems": groups,
               "compiled_declarations_audited": len(compiled["declarations"]),
               "named_axioms": named,
               "sha256": {os.path.relpath(path, ROOT): fingerprint(data) for path, data in snapshots.items()}}
    if args.out:
        args.out.write_text(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n")
    print(f"PASS_MODEL: {len(names)} named theorems, {len(compiled['declarations'])} compiled declarations")


if __name__ == "__main__":
    main()
