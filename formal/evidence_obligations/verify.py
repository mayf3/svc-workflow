"""Replay the local evidence study with the installed Lean 4.19 toolchain."""
import os
from pathlib import Path
import re
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
REQUIRED = {
    "effect_iff", "acceptance_iff", "takeover_rejects_old_ack",
    "local_writes_preserve", "stale_after_any_suffix", "three_resolved_paths",
    "local_row_cannot_decide_delivery", "equal_status_different_acceptance",
    "after_cutover_stale_ack_and_readback", "mismatched_or_inconclusive_sources",
    "accepted_custody_with_no_delivery",
}


def verify():
    source = (HERE / "ResponsibilityEvidence.lean").read_text()
    names = re.findall(r"^theorem (\w+)\b", source, re.M)
    if not REQUIRED.issubset(names) or len(names) != len(set(names)):
        raise SystemExit("Missing or duplicate theorem in the evidence study.")
    qualified = [f"Research.ResponsibilityEvidence.{name}" for name in names]
    with tempfile.TemporaryDirectory() as temp:
        env = dict(os.environ, LEAN_PATH=temp)
        version = subprocess.check_output(["lean", "--version"], env=env, text=True)
        if not re.search(r"\bversion 4\.19\.0\b", version):
            raise SystemExit("Expected Lean 4.19.0, got " + version)
        print(version.strip())
        subprocess.run(["lean", "-DwarningAsError=true", "-o",
                        str(Path(temp) / "TechnicalCustody.olean"), "TechnicalCustody.lean"],
                       cwd=HERE.parent / "handoff", env=env, check=True)
        audit = Path(temp) / "Audit.lean"
        audit.write_text(source + "\n" + "".join(f"#print axioms {name}\n" for name in qualified))
        checked = subprocess.run(["lean", "-DwarningAsError=true", audit.name], cwd=temp,
                                 env=env, stdout=subprocess.PIPE, text=True)
        print(checked.stdout, end="")
        checked.check_returncode()
    pattern = r"'([^']+)' (?:does not depend on any axioms|depends on axioms:\s*\[([^\]]*)\])"
    records = re.findall(pattern, checked.stdout)
    deps = {d.strip() for _, listed in records for d in listed.split(",") if d.strip()}
    if (len(records) != len(names) or {n for n, _ in records} != set(qualified)
            or deps - {"propext", "Quot.sound"}):
        raise SystemExit("Unexpected or incomplete axiom report.")
    print(f"OK: {len(names)} named theorems. Research scope only.")


if __name__ == "__main__":
    verify()
