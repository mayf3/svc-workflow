#!/usr/bin/env python3
"""Pinned clean Lean proofs, strict axiom audit, and executable source binding.

The compiled-environment audit is adapted from formal/wake/verify.py, whose
reviewed ancestor is mayf3/primitives tools/verify_lean.py at
9500d8e24730fdbce334b8fdcde71830838c21f4. Proof modules cannot run the audit
metaprogramming. The source adapter is restricted trusted tooling, not a
Rust/SQL compiler or an untrusted-code sandbox.
"""
from __future__ import annotations

import argparse
import datetime as dt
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
import source_binding

ROOT = Path(__file__).resolve().parent
REPOSITORY = ROOT.parents[1]
VERSION = "4.19.0"
ALLOWED_AXIOMS = {"propext", "Quot.sound", "Classical.choice"}
PREFIX = "RELIABILITY_COMPILED_AUDIT="

def hashes(paths: list[Path], root: Path) -> dict[str, str]:
    return {str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in paths}


def without_comments(source: str) -> str:
    """Strip nested Lean comments before the limited source-policy checks."""
    depth = 0
    string = False
    escaped = False
    result: list[str] = []
    position = 0
    while position < len(source):
        pair = source[position:position + 2]
        char = source[position]
        if depth:
            if pair == "/-":
                depth += 1
                result.extend("  ")
                position += 2
            elif pair == "-/":
                depth -= 1
                result.extend("  ")
                position += 2
            else:
                result.append("\n" if char == "\n" else " ")
                position += 1
        elif string:
            result.append(char)
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == '"':
                string = False
            position += 1
        elif pair == "/-":
            depth = 1
            result.extend("  ")
            position += 2
        elif pair == "--":
            end = source.find("\n", position)
            if end == -1:
                end = len(source)
            result.extend(" " * (end - position))
            position = end
        else:
            result.append(char)
            string = char == '"'
            position += 1
    if depth or string:
        raise ValueError("Unterminated comment or string in model source")
    return "".join(result)


def check_model(model: dict, source: str, earlier: set[str]) -> list[str]:
    module, namespace = model["module"], model["namespace"]
    source = without_comments(source)
    if not re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*", module):
        raise ValueError("Unsupported module identifier")
    if namespace != "SvcWorkflow.Reliability." + module:
        raise ValueError("Unexpected namespace")
    imports = re.findall(r"^import\s+(.+)$", source, re.M)
    if imports != model["imports"] or any(i != "Std" and i not in earlier for i in imports):
        raise ValueError(f"Unexpected import/build order in {module}")
    if re.findall(r"^namespace\s+(\S+)\s*$", source, re.M) != [namespace]:
        raise ValueError(f"Each module must have its one declared namespace: {module}")
    if re.search(r"\b(sorry|admit|axiom|native_decide|unsafe|partial|run_tac|run_elab|implemented_by)\b", source):
        raise ValueError(f"Disallowed proof-source token in {module}")
    if re.search(r"^\s*(macro|elab|syntax|initialize|opaque|private|protected|attribute)\b", source, re.M):
        raise ValueError(f"Unsupported declaration form in {module}")
    names = re.findall(r"^theorem\s+([A-Za-z][A-Za-z0-9_]*)\b", source, re.M)
    if not names or len(names) != len(set(names)) or names != model["theorems"]:
        raise ValueError(f"Named theorem inventory changed in {module}")
    return [namespace + "." + name for name in names]


def read_layout() -> tuple[dict, dict[str, str], dict[str, list[str]], list[Path]]:
    manifest = json.loads((ROOT / "model-manifest.json").read_text())
    if manifest.get("schema") != "svc-reliability-models/v1":
        raise ValueError("Unexpected model manifest schema")
    if manifest.get("toolchain") != "leanprover/lean4:v4.19.0":
        raise ValueError("Manifest differs from pinned verifier")
    if (ROOT / "lean-toolchain").read_text().strip() != manifest["toolchain"]:
        raise ValueError("Toolchain file differs from manifest")
    files = [ROOT / (model["module"] + ".lean") for model in manifest["models"]]
    if len(set(files)) != len(files) or set(ROOT.glob("*.lean")) != set(files):
        raise ValueError("Missing, duplicate or unregistered authored Lean source")
    inventory, texts = {}, {}
    for model, path in zip(manifest["models"], files):
        module = model["module"]
        texts[module] = path.read_text()
        inventory[module] = check_model(model, texts[module], set(inventory))
    if manifest["implementation_sources"] != list(source_binding.SOURCE_PATHS):
        raise ValueError("Manifest does not cover precisely the adapter's implementation files")
    if manifest["generated_model"]["module"] != "SourceBindings":
        raise ValueError("Unexpected generated source module")
    files += [ROOT / file for file in (
        "model-manifest.json", "lean-toolchain", "verify.py", "README.md",
        "source_binding.py", "binding-contract.json", "tests/test_source_binding.py",
    )]
    return manifest, texts, inventory, files


def audit_source(modules: list[str], names: list[str]) -> str:
    header = ["import Lean", *(f"import {module}" for module in modules),
              "set_option warningAsError true", *(f"#print axioms {name}" for name in names)]
    compiled = '''
open Lean in
run_elab do
  let env ← getEnv
  let modules : List String := MODULE_LIST
  let present := modules.filter fun module =>
    env.header.moduleNames.any fun name => name.toString == module
  let mut declarations : Array Json := #[]
  let mut unsafeNames : Array Json := #[]
  let mut partialNames : Array Json := #[]
  for (name, info) in env.constants do
    if let some index := env.getModuleIdxFor? name then
      let owner := env.header.moduleNames[index]!
      if modules.contains owner.toString then
        if info.isUnsafe || info.isPartial then
          if info.isTheorem then
            throwError "Cannot exclude a theorem from the audit: {name}"
          if info.isUnsafe then
            unsafeNames := unsafeNames.push (Json.str name.toString)
          else
            partialNames := partialNames.push (Json.str name.toString)
          continue
        let kind := match info with
          | .axiomInfo _ => "axiom"
          | .thmInfo _ => "theorem"
          | .defnInfo _ => "definition"
          | .opaqueInfo _ => "opaque"
          | .quotInfo _ => "quotient"
          | .inductInfo _ => "inductive"
          | .ctorInfo _ => "constructor"
          | .recInfo _ => "recursor"
        let axioms ← collectAxioms name
        declarations := declarations.push (Json.mkObj [
          ("name", Json.str name.toString),
          ("module", Json.str owner.toString),
          ("kind", Json.str kind),
          ("axioms", Json.arr (axioms.map fun axiomName => Json.str axiomName.toString))])
  IO.println ("AUDIT_PREFIX" ++ (Json.mkObj [
    ("schema", Json.str "svc-reliability-compiled-audit/v1"),
    ("modules", Json.arr (present.toArray.map Json.str)),
    ("excluded_unsafe", Json.arr unsafeNames),
    ("excluded_partial", Json.arr partialNames),
    ("declarations", Json.arr declarations)]).compress)
'''
    return "\n".join(header) + "\n" + compiled.replace(
        "MODULE_LIST", json.dumps(modules)).replace("AUDIT_PREFIX", PREFIX)


def parse_audit(output: str, modules: list[str], names: list[str]) -> tuple[dict, dict]:
    pattern = r"'([^'\n]+)' (?:does not depend on any axioms|depends on axioms:\s*\[([^\]]*)\])"
    matches = re.findall(pattern, output)
    named = {name: sorted(a.strip() for a in listed.split(",") if a.strip()) for name, listed in matches}
    if len(matches) != len(names) or set(named) != set(names):
        raise ValueError("Missing, duplicate or unexpected named theorem audit")
    lines = [line[len(PREFIX):] for line in output.splitlines() if line.startswith(PREFIX)]
    if len(lines) != 1:
        raise ValueError("Missing or duplicate compiled audit")
    compiled = json.loads(lines[0])
    if (compiled.get("schema") != "svc-reliability-compiled-audit/v1"
            or set(compiled.get("modules", [])) != set(modules)
            or len(compiled.get("modules", [])) != len(modules)):
        raise ValueError("Incomplete compiled module inventory")
    declarations = {}
    for record in compiled["declarations"]:
        if (set(record) != {"name", "module", "kind", "axioms"}
                or record["name"] in declarations or record["module"] not in modules):
            raise ValueError("Malformed or duplicate compiled declaration")
        if record["kind"] == "axiom" or set(record["axioms"]) - ALLOWED_AXIOMS:
            raise ValueError(f"Unapproved transitive axiom: {record}")
        declarations[record["name"]] = record
    for name, dependencies in named.items():
        record = declarations.get(name)
        if (record is None or record["kind"] != "theorem"
                or sorted(record["axioms"]) != dependencies):
            raise ValueError(f"Source and compiled theorem audits disagree: {name}")
    seen = set(declarations)
    for category in ("excluded_unsafe", "excluded_partial"):
        excluded = compiled.get(category)
        if (not isinstance(excluded, list) or any(not isinstance(name, str) for name in excluded)
                or len(set(excluded)) != len(excluded) or seen.intersection(excluded)):
            raise ValueError(f"Invalid compiler helper exclusions: {category}")
        seen.update(excluded)
    compiled["declarations"] = sorted(declarations.values(), key=lambda entry: entry["name"])
    return dict(sorted(named.items())), compiled



def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lean", default="lean", help="Lean 4.19.0 executable")
    parser.add_argument("--out", type=Path, default=ROOT / "evidence")
    args = parser.parse_args()
    manifest, texts, inventory, proof_paths = read_layout()
    implementation_paths = [REPOSITORY / p for p in manifest["implementation_sources"]]
    context_paths = [REPOSITORY / p for p in manifest["authority_context"]]
    schema_paths = [REPOSITORY / p for p in manifest["schema_context"]]
    proof_before = hashes(proof_paths, ROOT)
    implementation_before = hashes(implementation_paths, REPOSITORY)
    context_before = hashes(context_paths, REPOSITORY)
    schema_before = hashes(schema_paths, REPOSITORY)
    head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=REPOSITORY,
                          check=True, capture_output=True, text=True).stdout.strip()
    status = subprocess.run(["git", "status", "--short"], cwd=REPOSITORY,
                            check=True, capture_output=True, text=True).stdout
    commands = []

    def execute(command: list[str], cwd: Path, env: dict | None = None) -> str:
        result = subprocess.run(command, cwd=cwd, env=env, capture_output=True,
                                text=True, timeout=180)
        commands.append({"command": command, "cwd": str(cwd),
                         "exit_code": result.returncode,
                         "stdout": result.stdout, "stderr": result.stderr})
        if result.returncode:
            raise RuntimeError(f"Command failed: {command}\n{result.stdout}\n{result.stderr}")
        return result.stdout

    contract = json.loads((ROOT / "binding-contract.json").read_text())
    binding = source_binding.check_sources(source_binding.read_sources(REPOSITORY), contract)
    generated = binding.pop("generated_lean")
    generated_model = manifest["generated_model"]
    authored_count = sum(len(names) for names in inventory.values())
    generated_names = check_model(generated_model, generated, set(inventory))
    inventory[generated_model["module"]] = generated_names
    texts[generated_model["module"]] = generated
    negative_output = execute([sys.executable, str(ROOT / "tests/test_source_binding.py")],
                              REPOSITORY)
    controls = json.loads(negative_output)
    if (controls.get("status") != "PASS"
            or controls.get("negative_control_count") != len(controls["negative_controls"])
            or controls["negative_control_count"] < 36
            or not all(c["rejected"] is True for c in controls["negative_controls"])):
        raise ValueError("Incomplete source binding negative controls")
    lean = shutil.which(args.lean)
    if lean is None:
        raise ValueError(f"Lean executable not found: {args.lean}")
    lean = str(Path(lean).resolve())
    version = execute([lean, "--version"], REPOSITORY).strip()
    short_version = execute([lean, "--short-version"], REPOSITORY).strip()
    if short_version != VERSION:
        raise ValueError(f"Expected Lean {VERSION}; observed {version}")
    names = [name for values in inventory.values() for name in values]
    modules = list(inventory)
    audit = audit_source(modules, names)
    with tempfile.TemporaryDirectory(prefix="svc-reliability-lean-") as temporary:
        work = Path(temporary)
        for module, source in texts.items():
            (work / (module + ".lean")).write_text(source)
        (work / "AxiomAudit.lean").write_text(audit)
        env = dict(os.environ)
        for key in ("LEAN_PATH", "LEAN_SRC_PATH", "LEAN_SYSROOT"):
            env.pop(key, None)
        env["LEAN_PATH"] = str(work)
        for module in modules:
            execute([lean, "-j1", "-DwarningAsError=true", "-o", module + ".olean", module + ".lean"],
                    work, env)
        audit_output = execute([lean, "-j1", "-DwarningAsError=true", "AxiomAudit.lean"], work, env)
    named, compiled = parse_audit(audit_output, modules, names)
    if (proof_before != hashes(proof_paths, ROOT)
            or implementation_before != hashes(implementation_paths, REPOSITORY)
            or context_before != hashes(context_paths, REPOSITORY)
            or schema_before != hashes(schema_paths, REPOSITORY)):
        raise ValueError("Proof, implementation or authority-context inputs changed during verification")
    binding["implementation_sha256"] = implementation_before
    binding["generated_lean_sha256"] = hashlib.sha256(generated.encode()).hexdigest()
    receipt = {
        "schema": "svc-reliability-verification/v1",
        "status": "PASS_CONDITIONAL_PROOFS_AND_SELECTED_SOURCE_BINDING",
        "created_at": dt.datetime.now(dt.timezone.utc).isoformat(),
        "source_repository": "https://github.com/mayf3/svc-workflow",
        "repository_head_at_run": head,
        "working_tree_dirty_at_start": bool(status),
        "structural_adapter_review_head": contract["reviewed_source_head"],
        "lean_version": version,
        "lean_short_version": short_version,
        "python_version": sys.version,
        "clean_build": True,
        "source_hashes_frozen_before_and_after": True,
        "authored_theorem_count": authored_count,
        "generated_binding_theorem_count": len(generated_names),
        "theorem_count": len(names),
        "modules": {module: len(values) for module, values in inventory.items()},
        "compiled_declarations_audited": len(compiled["declarations"]),
        "compiled_theorems_audited": sum(r["kind"] == "theorem" for r in compiled["declarations"]),
        "negative_controls_rejected": controls["negative_control_count"],
        "allowed_axioms": sorted(ALLOWED_AXIOMS),
        "axioms": named,
        "compiled_audit": compiled,
        "proof_source_sha256": proof_before,
        "implementation_source_sha256": implementation_before,
        "authority_context_sha256": context_before,
        "reviewed_schema_context_sha256": schema_before,
        "generated_source_sha256": binding["generated_lean_sha256"],
        "generated_audit_sha256": hashlib.sha256(audit.encode()).hexdigest(),
        "commands": commands,
        "limits": [
            "Conditional mathematical proofs plus a restricted selected-source adapter, not full Rust/SQLx/PostgreSQL refinement.",
            "Identity hashes freeze exact inputs; semantic binding uses inspected ASTs, full selected function skeletons, generated Lean equalities, and executed negative controls.",
            "Integer input is PostgreSQL signed i32; mathematical cast erasure relies on proved i64 increment and i32 persisted-counter bounds.",
            "PostgreSQL POWER/make_interval arithmetic and database semantics remain trusted; bounded integral powers are at most 1024 and the delay at most 600.",
            "Owner target must persist in each independently observed first/wrap read in a fixed finite ordered key universe; duplicate rows are allowed.",
            "Progress counts completed successful page transitions with an unchanged positive limit and continuing cursor; no wall-clock, arbitrary-restart, permanent-blocking or successful business-effect claim.",
            "The producer preserves four cursors across iterations of one process, not across process restarts; eligibility and authorization are protected context, not proved predicates.",
            "Existing 44 wake theorems, historical PostgreSQL regressions, production deployment and live task completion are not new results of this run.",
        ],
    }
    args.out.mkdir(parents=True, exist_ok=True)
    for name, content in (
        ("verification.json", json.dumps(receipt, ensure_ascii=False, indent=2) + "\n"),
        ("source-binding.json", json.dumps(binding, ensure_ascii=False, indent=2) + "\n"),
        ("negative-controls.json", json.dumps(controls, ensure_ascii=False, indent=2) + "\n"),
        ("SourceBindings.lean", generated),
        ("AxiomAudit.lean", audit),
        ("axioms.txt", audit_output),
    ):
        (args.out / name).write_text(content)
    print(json.dumps({
        "status": receipt["status"],
        "authored_theorem_count": authored_count,
        "generated_binding_theorem_count": len(generated_names),
        "modules": receipt["modules"],
        "compiled_declarations_audited": receipt["compiled_declarations_audited"],
        "compiled_theorems_audited": receipt["compiled_theorems_audited"],
        "negative_controls_rejected": controls["negative_control_count"],
        "axioms": sorted({a for values in named.values() for a in values}),
        "receipt": str(args.out / "verification.json"),
    }))


if __name__ == "__main__":
    main()
