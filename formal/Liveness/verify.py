"""Verify the UnifiedLiveness model: lake build + sorry/axiom count."""
import subprocess, sys, os, json
ROOT = os.path.dirname(os.path.abspath(__file__))
LEAN = os.environ.get("LEAN_BIN", "lean")
os.chdir(ROOT)
r = subprocess.run([LEAN, "UnifiedLiveness.lean"], capture_output=True, text=True, timeout=120)
out = r.stdout + r.stderr
sorry_count = out.count("sorry")
axiom_lines = [l for l in out.split("\n") if "depends on axioms" in l and ("sorryAx" in l or "Classical.choice" in l)]
errors = [l for l in out.split("\n") if l.startswith("error")]
print(json.dumps({
    "ok": r.returncode == 0 and sorry_count == 0 and not axiom_lines,
    "exit_code": r.returncode,
    "sorry_count": sorry_count,
    "bad_axioms": len(axiom_lines),
    "errors": errors[:3],
}, indent=2))
sys.exit(0 if r.returncode == 0 and sorry_count == 0 else 1)
