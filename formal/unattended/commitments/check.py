"""Audit local proofs against a read-only, pinned Git source. Never invokes lake."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import routes

REV = "0c1bffe2c55afabe1510b20a53f4147d6a2d50da"
FOUNDATION = Path(os.environ.get("LEAN_FOUNDATION", Path.home() / "workspace/project/lean"))
LEAN = Path(os.environ.get("LEAN_BIN", Path.home() / ".elan/toolchains/leanprover--lean4---v4.19.0/bin/lean"))
MODULES = ("Route", "Routes", "Duty", "Worker", "Drain", "Cohort", "Horizon", "Admission", "Schedule", "Provenance", "Exchange", "Routing", "Patrol", "Boot", "Effect", "Evidence", "Question", "Frontier", "Chain", "Roster", "Resume", "Retention", "Duplicates")
READINGS = ("README.md", "Regression.md", "Reuse.md", "Assumptions.md", "Agent/Progress.md", "Agent/Extensions.md")
ADJACENT = {
    "TechnicalCustody": ("handoff", "23f9fdb51ee106bd728752b7bec1c75a46252be57156870f9ed89cbda349eede"),
    "ResponsibilityEvidence": ("evidence_obligations", "6582371b46f719adaf781e4453301135ca58ebb86b2e88009bc100a2ed2480f6"),
}
DISALLOWED = rb"\b(sorry|admit|axiom|native_decide|unsafe|implemented_by)\b"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def git(path):
    lock = json.loads((HERE / "foundation.lock.json").read_bytes())
    routes.require(lock["commit"] == REV and path in lock["sha256"], "unknown input " + path)
    frozen = os.environ.get("LEAN_SNAPSHOT")
    if frozen:
        root = Path(frozen).resolve(strict=True)
        source = (root / path).resolve(strict=True)
        routes.require(source.is_relative_to(root), "snapshot path escaped")
        data = source.read_bytes()
    else:
        data = read_git(path)
    routes.require(digest(data) == lock["sha256"][path], "foundation input changed " + path)
    return data


def read_git(path):
    return sp.check_output(["git", "--no-optional-locks", "-C", FOUNDATION, "show", REV + ":" + path],
                           env=dict(PATH="/usr/bin:/bin", GIT_ALLOW_PROTOCOL="", GIT_NO_LAZY_FETCH="1",
                                    GIT_TERMINAL_PROMPT="0"), timeout=15)


def verify(selected=MODULES):
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        env = dict(PATH="/usr/bin:/bin", HOME=td, TMPDIR=td, LEAN_PATH=td, LC_ALL="C")

        def call(*args):
            p = sp.run([LEAN, *args], cwd=root, env=env, capture_output=True, text=True, timeout=180)
            output = p.stdout + p.stderr
            if p.returncode or "sorryAx" in output or "warning:" in output:
                raise RuntimeError(output)
            return p.stdout

        version = call("--version").strip()
        routes.require("commit 6caaee842e94," in version, "compiler revision")
        routes.require("version 4.19.0," in version and
                       git("lean-toolchain").strip() == b"leanprover/lean4:v4.19.0", "toolchain drift")
        routes.require(routes.generate().encode() == (HERE / "Routes.lean").read_bytes(), "regenerate Routes.lean")
        report = {"compiler": version, "foundation": REV, "imports": {}, "local": {},
                  "readings": {f: digest(git(f)) for f in READINGS}}
        names = []

        def build(module):
            if module in report["imports"] or module in report["local"]:
                return
            local = module in MODULES
            routes.require(local or module in ADJACENT or module.startswith(("Agent.", "Human.", "Joint.")), "import " + module)
            path = Path(*module.split(".")).with_suffix(".lean")
            if module in ADJACENT:
                directory, expected = ADJACENT[module]
                data = (HERE.parents[1] / directory / path).read_bytes()
                routes.require(digest(data) == expected, "changed upstream source " + module)
            else:
                data = (HERE / path).read_bytes() if local else git(str(path))
            for imp in re.findall(r"^import ([\w.]+)$", data.decode(), re.M):
                if imp != "Std":
                    build(imp)
            routes.require(not re.search(DISALLOWED, data), "unchecked method in " + module)
            (root / path).parent.mkdir(exist_ok=True, parents=True)
            (root / path).write_bytes(data)
            call("-j1", "-DwarningAsError=true", "-o", path.with_suffix(".olean"), path)
            if not local:
                report["imports"][module] = digest(data)
                return
            found = re.findall(r"^theorem (\w+)", data.decode(), re.M)
            routes.require(len(found) == len(set(found)) > 0, module + " theorem names")
            names.extend(module + "." + x for x in found)
            report["local"][module] = {"sha256": digest(data), "count": len(found)}

        for module in selected:
            build(module)
        audit = "".join("import " + m + "\n" for m in selected)
        audit += "".join("#print axioms " + n + "\n" for n in names)
        (root / "Audit.lean").write_text(audit)
        lines = call("-j1", "-DwarningAsError=true", "Audit.lean").strip()
        parsed = re.findall(r"^'([^']+)' (?:does not depend on any axioms|depends on axioms: \[[^]]*\])$", lines, re.M)
        routes.require(parsed == names and len(parsed) == len(lines.splitlines()), "incomplete theorem audit")
        used = {a.strip() for group in re.findall(r"\[([^\]]+)\]", lines) for a in group.split(",")}
        routes.require(used <= {"propext", "Classical.choice", "Quot.sound"}, str(used))
        report.update(count=len(names), axioms=sorted(used), audit=lines.splitlines())
        if tuple(selected) == MODULES:
            data = (HERE / "Replay.lean").read_bytes()
            routes.require(not re.search(DISALLOWED, data), "unchecked replay")
            (root / "Replay.lean").write_bytes(data)
            report["replaySha256"] = digest(data)
            report["replay"] = call("-j1", "-DwarningAsError=true", "--run", "Replay.lean").splitlines()
        return report


if __name__ == "__main__":
    print(json.dumps(verify(), ensure_ascii=False, indent=2))
