"""Check the compiled HIA model and record its exact implementation context."""
import argparse
import json
from pathlib import Path
import re
import shutil
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parents[1]
sys.path.insert(0, str(ROOT.parent))
from chain_refinement.verify import run
from owner_followup.verify import audit_source, hashes, parse_audit, without_comments

CORE = """
managed_write reject_other_case clock_cannot_impersonate no_owner_no_birth recovery
no_parallel_case owner_reappears old_owner_loses_access rejected_stays_actionable
no_clock_reuse exact_admission same_domain_other_person regrant_does_not_restore
no_question_fallback step_never_admits prior_single_choice hint_cannot_answer
no_stale_question original_and_gate_survive no_loss_no_spurious exact_group unique_group
alerts_keep_both incomplete_never_zero repeated_key_fails later_requires_cut no_mixed_cut
equal_count_is_not_a_generation complete_cut exact_partition all_pages
round_covers_every_row
""".split()
HISTORY = """
read_conditions misbound_legacy_refused responsible_reader_unchanged mixed_page_exact
still_no_question
""".split()
CONTEXT = """
.github/workflows/formal-proofs.yml
formal/human_inbox/Admission.lean
formal/human_inbox/verify.py
formal/human_inbox/accept.py
tests/68_p0_human_inbox.rs
formal/owner_followup/verify.py
formal/chain_refinement/verify.py
docs/specs/SVC_WORKFLOW_HUMAN_INBOX_ADMISSION_V1.md
docs/specs/SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md
src/auth/jwks_verifier.rs
src/http/handlers/human_inbox.rs
src/store/postgres/human_inbox.rs
src/store/postgres/human_inbox/projection.rs
src/store/postgres/decision_handoff.rs
src/store/postgres/decision_handoff/actionable.rs
src/store/postgres/decision_handoff/escalation.rs
src/store/postgres/workflow_instance_repository/assistance_transaction/query.rs
src/store/postgres/workflow_instance_repository/assistance_transaction/write.rs
src/store/postgres/workflow_instance_repository/execution_escalation.rs
src/timer_reconciler.rs
migrations/0039_m5_assistance.sql
migrations/0044_decision_handoff_continuity.sql
migrations/0047_workflow_timer_escalation_v1.sql
""".split()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lean", default="lean")
    parser.add_argument("--out", type=Path, required=True)
    options = parser.parse_args()
    lean = shutil.which(options.lean)
    if lean is None:
        raise RuntimeError("Lean 4.19.0 is required")
    paths = [REPO / path for path in CONTEXT]
    before = hashes(paths, REPO)
    source = ROOT / "Admission.lean"
    text = without_comments(source.read_text())
    if re.findall(r"^import\s+(.+)$", text, re.M) != ["Std"]:
        raise ValueError("Unexpected imports")
    if re.search(r"\b(sorry|admit|axiom|unsafe|partial|native_decide|implemented_by|run_elab|run_tac)\b", text):
        raise ValueError("Unsupported declaration or proof step")
    if re.findall(r"^theorem\s+(\S+)", text, re.M) != CORE + HISTORY:
        raise ValueError("Unexpected human inbox theorem inventory")
    names = ["HumanInbox." + n for n in CORE] + ["HumanInbox.History." + n for n in HISTORY]
    with tempfile.TemporaryDirectory(prefix="svc-inbox-") as scratch:
        work = Path(scratch)
        version = run(lean, work, "--short-version").strip()
        if version != "4.19.0":
            raise ValueError("Lean 4.19.0 is required")
        shutil.copyfile(source, work / source.name)
        (work / "Audit.lean").write_text(audit_source(["Admission"], names))
        run(lean, work, "-DwarningAsError=true", "-o", "Admission.olean", source.name)
        output = run(lean, work, "-DwarningAsError=true", "Audit.lean")
        axioms, compiled = parse_audit(output, ["Admission"], names)
    if before != hashes(paths, REPO):
        raise ValueError("Input files changed during the audit")
    report = dict(toolchain=version, theorem_axioms=axioms, compiled=compiled, context=before,
                  scope="Offline model only. Context hashes do not prove service conformance.")
    options.out.mkdir(parents=True, exist_ok=True)
    (options.out / "verification.json").write_text(json.dumps(report, sort_keys=True, indent=2) + "\n")
    print(f"HIA model verified: {len(axioms)} theorems, {len(before)} context files")


if __name__ == "__main__":
    main()
