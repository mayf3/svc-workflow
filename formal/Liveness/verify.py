"""Lean kernel audit, semantic controls and optional live PG/Rust trace replay."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
MODEL = HERE / "UnifiedLiveness.lean"
NAMES = """observationsPreserveRow priorWake oneCaseWake originalClosure missingClosure
sameEpochSingleWinner wrongAck noEarlyTransfer exposureConserved atMostOneEffectiveRelease
untrustedNeverRewinds replayIsStable releaseIsReachable fullPageShrinks visitsEveryKey
exclusiveCursor""".split()
BASIS = {"propext", "Quot.sound"}


class ForbiddenAxiom(ValueError):
    """A compiled theorem used a dependency outside the approved basis."""


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def kernel(lean, source, negative=False):
    result = subprocess.run([lean, "--stdin", "-DwarningAsError=true"], cwd=HERE, input=source,
                            capture_output=True, text=True, timeout=90)
    require(result.returncode == int(negative) and not result.stderr,
            (result.stdout + result.stderr)[:800] or "unexpected Lean exit status")
    return result.stdout.splitlines()


def audit(lines, names):
    require(len(lines) == len(names), "missing or extra axiom report")
    report = {}
    for line, name in zip(lines, names):
        match = re.fullmatch(r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]+)\])", line)
        require(match and match[1] == name, "incorrect theorem report")
        used = match[2].split(", ") if match[2] else []
        if not set(used) <= BASIS:
            raise ForbiddenAxiom("forbidden axiom in " + name)
        report[name] = used
    return report


def checked_theorems(lean, source, namespace, expected):
    require(source.startswith("import Std\n") and not re.search(
        r"\b(sorry|admit|axiom|unsafe|native_decide|implemented_by|extern|run_tac)\b|"
        r"^\s*(?:#|macro |elab |opaque |syntax |attribute )", source, re.M), "unapproved source")
    require(re.findall(r"^(?:theorem|lemma) (\w+)", source, re.M) == expected, "theorem inventory")
    names = [namespace + "." + n for n in expected]
    rows = kernel(lean, source + "".join("#print axioms " + n + "\n" for n in names))
    return audit(rows, names)


def proofs(lean, source):
    report = checked_theorems(lean, source, "UnifiedLiveness", NAMES)
    # A real Lean success with an inadmissible dependency must fail the checker.
    bad = kernel(lean, "theorem bad : True := Classical.choice (Nonempty.intro True.intro)\n#print axioms bad\n")
    try:
        audit(bad, ["bad"])
    except ForbiddenAxiom as err:
        require(str(err) == "forbidden axiom in bad", "wrong axiom control failure")
    else:
        raise ValueError("bad axiom accepted")
    return report


def controls(lean, source):
    changed = [
        (".observe => s", ".observe => { s with live := false }",
         "(run .unknown {} [.observe,.observe,.observe,.register]).serial = 1"),
        (".restart => s", ".restart => { s with commands := [] }",
         "(run .trusted {} [.rewind 1 5,.restart,.rewind 1 5]).audits = 1"),
        ("epoch == s.epoch && actor > 0 then", "epoch ≤ s.epoch && actor > 0 then",
         "(run .unknown {} [.claim 1 0 1 true,.claim 1 0 2 true]).epoch = 1"),
        ("audits := s.audits + 1 }\n  else s", "audits := s.audits }\n  else s",
         "(step .unknown {} (.claim 1 0 1 true)).audits = 1"),
        ("actor == s.holder", "true",
         "(run .unknown {} [.claim 1 0 1 true,.ack 1 1 2]).live = true"),
        ("s.live && row == s.serial && epoch == s.epoch && actor",
         "s.live && row ≤ s.serial && epoch == s.epoch && actor",
         "(run .unknown {} [.claim 1 0 1 true,.ack 1 1 1,.register,.claim 2 0 1 true,.ack 1 1 1]).live = true"),
        ("!applies, audits", "!applies, closed := applies, audits",
         "(run .unknown {} [.claim 1 0 1 true,.ack 1 1 1]).closed = false"),
        ("&& s.closed then", "&& true then", "(step .unknown {} (.closeAC 1 0)).live = true"),
        ("ev = .trusted", "ev ≠ .observed", "(step .unknown {} (.rewind 1 1)).moves = 0"),
        ("cmd ∉ s.commands", "True", "(run .trusted {} [.rewind 1 5,.rewind 1 5]).commands = [5]"),
        ("holder := 0, live := true", "holder := 0, live := true, due := false",
         "(run .trusted {} [.claim 1 0 1 true,.rewind 1 1,.ack 1 1 1,.register,.rewind 2 2]).moves = 1"),
        ("wakeCount true xs", "wakeCount false xs",
         "wakeCount false [.eligible,.restart,.newRow,.eligible] = 1"),
        ("xs.drop limit", "xs.drop 0", "scan 2 3 [1,2,3] = [1,2,3]"),
        ("x > cursor", "x ≥ cursor", "cursorFilter 2 [2,3] = [3]"),
    ]
    return check_mutations(lean, source, "UnifiedLiveness", "observationsPreserveRow", changed)


def check_mutations(lean, source, namespace, first, changed):
    core = source[:source.index("theorem " + first)].removeprefix("import Std\n")
    good, bad, positions = source + f"\nopen {namespace}\n", "import Std\n", []
    for i, (before, after, check) in enumerate(changed):
        require(core.count(before) == 1, "missing mutation site " + before)
        probe = f"example : {check} := by decide\n"
        good += probe
        ns = f"Fault{i}"
        bad += core.replace("namespace " + namespace, "namespace " + ns).replace(before, after)
        positions.append(bad.count("\n") + 1)
        bad += probe + "end " + ns + "\n"
    require(not kernel(lean, good), "unexpected positive control output")
    lines = kernel(lean, bad, negative=True)
    failures = [line for line in lines if "error:" in line]
    positions_seen = [int(m[1]) for line in failures if (m := re.fullmatch(
        r"<stdin>:(\d+):\d+: error: tactic 'decide' proved that the proposition", line))]
    require(len(failures) == len(positions) and positions == positions_seen,
            "mutant not rejected on its own proposition: " + repr(failures)[:700])
    return len(positions)


def publication(lean, source):
    names = ["success", "refusal", "unavailable"]
    changed = [
        ("if first then", "if first || true then", "publish .denied false true true = .unavailable"),
        ("if first then", "if first || true then", "publish .stable false true true = .unavailable"),
        ("if retained && denial", "if retained && (denial || true)", "publish .revoked true true false = .unavailable"),
        ("if retained && denial", "if (retained || true) && denial", "publish .revoked true false true = .unavailable"),
        (".changed => .unavailable", ".changed => .success", "publish .changed true true true = .unavailable"),
        (".denied => .refusal", ".denied => .success", "publish .denied true true true = .refusal"),
        ("then .refusal else", "then .unavailable else", "publish .revoked true true true = .refusal"),
        (".stable => .success", ".stable => .refusal", "publish .stable true false false = .success"),
    ]
    return {"proofs": checked_theorems(lean, source, "Publication", names),
            "mutants": check_mutations(lean, source, "Publication", names[0], changed)}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--lean", default=os.environ.get("LEAN_BIN", "lean"))
    parser.add_argument("--out", type=Path)
    parser.add_argument("--postgres", type=Path, help="fresh native test JSONL")
    args = parser.parse_args()
    summary = {"ok": False, "mode": "native" if args.postgres else "proof-only"}
    try:
        version = subprocess.check_output([args.lean, "--version"], text=True, timeout=15)
        require("version 4.19.0," in version, "expected Lean 4.19.0")
        source = MODEL.read_text(encoding="utf-8")
        summary.update(lean=version.strip(), model_sha256=hashlib.sha256(MODEL.read_bytes()).hexdigest())
        root = HERE.parents[1]
        paths = ["formal/Liveness/Publication.lean", "formal/Liveness/Issued.lean", "formal/Liveness/issued.py",
                 "formal/Liveness/verify.py", "formal/Liveness/traces.py", "Cargo.lock",
                 "tests/wpb_b2/liveness_postgres.rs", "src/store/postgres/responsibility_chain.rs",
                 "src/store/postgres/responsibility_worker.rs",
                 "src/store/postgres/workflow_instance_repository/query_dispatch_intents.rs"]
        summary["input_sha256"] = {p: hashlib.sha256((root / p).read_bytes()).hexdigest() for p in paths}
        if re.fullmatch("[0-9a-f]{40}", os.environ.get("GITHUB_SHA", "")):
            summary["ci_sha"] = os.environ["GITHUB_SHA"]
        summary["axioms"] = proofs(args.lean, source)
        summary["mutants_rejected"] = controls(args.lean, source)
        sys.path.insert(0, str(HERE))
        import issued
        summary["issued"] = issued.verify(args.lean, (HERE / "Issued.lean").read_text(encoding="utf-8"),
                                          kernel, audit, require)
        summary["publication"] = publication(args.lean, (HERE / "Publication.lean").read_text(encoding="utf-8"))
        if args.postgres:
            from traces import compare
            summary["postgres"] = compare(args.postgres, source, lambda s: kernel(args.lean, s))
        summary.update(ok=True, bad_axioms=0)
    except ForbiddenAxiom as exc:
        summary.update(bad_axioms=1, failure=str(exc))
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        summary["failure"] = str(exc)
    message = json.dumps(summary, ensure_ascii=False, indent=2)
    if args.out:
        args.out.mkdir(exist_ok=True, parents=True)
        (args.out / "result.json").write_text(message + "\n", encoding="utf-8")
    print(message)
    return 0 if summary["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
