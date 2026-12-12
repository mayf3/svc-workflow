"""Compile the pinned read-only foundations and local proofs *inside* this checkout."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BASIS = Path(os.getenv("LEAN_FOUNDATION", ROOT.parent / "lean"))
ORIGINAL = "cfb9758f8570387180a3872fbb8ce6c20eceb563"
REV = "b07b4e55037df26582be1e76a4b4df6b8e46c0bb"
IMPORTS = ["Agent.Information", "Agent.Stopping", "Agent.Protocol", "Agent.Coordination",
           "Agent.Selection", "Human.Attention", "Joint.Review", "Joint.Consent", "Joint.Readiness"]
LOCAL = ["QuestionRevision", "TechnicalCustody", "T7ClassificationComposition"]


def blob(path, revision):
    return sp.check_output(["git", "-C", BASIS, "show", f"{revision}:{path}"], cwd=ROOT,
                           env=dict(os.environ, GIT_OPTIONAL_LOCKS="0", GIT_NO_LAZY_FETCH="1",
                                    GIT_TERMINAL_PROMPT="0", GIT_ALLOW_PROTOCOL=""))


def digest(b):
    return hashlib.sha256(b).hexdigest()


def check(model_modules, run_cases=False, revision=REV):
    if revision not in (ORIGINAL, REV):
        raise ValueError("use the fixed reference")
    imports = IMPORTS + (["Agent.Scope", "Joint.Scope"] if revision == REV else [])
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    if target.is_symlink():
        raise RuntimeError("target must be within the project")
    lean = Path(os.getenv("LEAN_BIN", str(Path.home() / ".elan/toolchains/leanprover--lean4---v4.19.0/bin/lean")))
    if not lean.is_file():
        raise RuntimeError("set LEAN_BIN to an installed Lean 4.19.0 binary")
    readings = ["README.md", "Reuse.md", "Regression.md", "lean-toolchain"]
    if revision == REV:
        readings.append("Assumptions.md")
    pinned = {p: digest(blob(p, revision)) for p in readings}
    with tempfile.TemporaryDirectory(prefix="proof-", dir=target) as tmp:
        cwd = Path(tmp)
        env = dict(PATH="/bin:/usr/bin", LEAN_PATH=str(cwd), HOME=tmp, TMPDIR=tmp, LC_ALL="C")
        def run(*args):
            p = sp.run([lean, *args], text=True, capture_output=True, cwd=cwd, env=env, timeout=120)
            if p.returncode or "sorryAx" in p.stdout:
                raise RuntimeError(p.stdout + p.stderr)
            return p.stdout

        version = run("--version").strip()
        if "version 4.19.0," not in version or blob("lean-toolchain", revision).strip() != b"leanprover/lean4:v4.19.0":
            raise RuntimeError("expect Lean 4.19.0")
        result = {"basis": revision, "compiler": version, "pinned_sha256": pinned,
                  "local_sha256": {}, "theorem_audit": []}
        for mod in imports + LOCAL + model_modules:
            f = Path(*mod.split(".")).with_suffix(".lean")
            (cwd / f.parent).mkdir(exist_ok=True, parents=True)
            if mod in imports:
                source = blob(f, revision)
                pinned[str(f)] = digest(source)
            else:
                src = (HERE.parent / "handoff" if mod in LOCAL else HERE / "model") / f
                source = src.read_bytes()
                result["local_sha256"][str(src.relative_to(ROOT))] = digest(source)
            (cwd / f).write_bytes(source)
            args = ["-j1", "-o", f.with_suffix(".olean"), f]
            if mod in model_modules:
                if re.search(rb"\b(sorry|admit|axiom|native_decide|unsafe)\b", source):
                    raise RuntimeError(f"untrusted shortcut in {f}")
                args.insert(0, "-DwarningAsError=true")
            out = run(*args)
            if mod in model_modules:
                result["theorem_audit"].extend(out.strip().splitlines())
        if run_cases:
            result["vectors"] = [json.loads(row) for row in run("-j1", "--run", "Vectors.lean").splitlines() if row.startswith("{")]
        return result


if __name__ == "__main__":
    modules = sys.argv[1:] or ["Attention", "Progress", "Isolation", "Witness", "Continuity", "Recovery", "Readback", "Scope", "Vectors"]
    print(json.dumps(check(modules, "Vectors" in modules), indent=2, ensure_ascii=False))
