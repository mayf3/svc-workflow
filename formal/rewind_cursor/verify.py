"""Check the keyset theorems, their axiom sets and executable counterexamples offline."""
import os
from pathlib import Path
import re
import subprocess as sp


LEAN = Path(os.environ.get("LEAN_BIN", Path.home() / ".elan/toolchains/leanprover--lean4---v4.19.0/bin/lean"))
HERE = Path(__file__).resolve().parent
SOURCE = (HERE / "Cursor.lean").read_text()
SCOPE = "RewindCursor"
BASIS = {"propext", "Quot.sound", "Classical.choice"}
REQUIRED = [
    "fresh_fact", "command_replayed", "future_becomes_due", "due_key_stable",
    "stable_across_commands", "no_reexposure_in_sweep", "old_writer_reexposes",
]


def check(value, why):
    if not value:
        raise RuntimeError(why)


def lean(src, reject=False):
    run = sp.run(
        [LEAN, "-DwarningAsError=true", "--stdin"], input=src, cwd=HERE,
        env={"HOME": str(HERE), "PATH": "/usr/bin:/bin", "LC_ALL": "C", "TMPDIR": str(HERE)},
        text=True, capture_output=True, timeout=90,
    )
    out = run.stdout
    check(not run.stderr, run.stderr)
    if reject:
        check(run.returncode == 1 and out.count("error:") == 1
              and "error: tactic 'decide' proved that the proposition" in out
              and out.strip().endswith("is false"), "semantic mutant not rejected: " + out)
    else:
        check(run.returncode == 0 and "error:" not in out and "warning:" not in out, out)
    return out


def proof():
    check(SOURCE.startswith("import Std\n") and not re.search(
        r"\b(sorry|admit|axiom|unsafe|native_decide|implemented_by|extern|run_tac)\b|"
        r"^\s*(?:#|macro |elab |opaque |syntax |attribute )", SOURCE, re.M), "unexpected definition")
    check(re.findall(r"^(?:theorem|lemma) (\w+)", SOURCE, re.M) == REQUIRED, "missing theorem")
    names = [SCOPE + "." + name for name in REQUIRED]
    output = lean(SOURCE + "".join("#print axioms " + name + "\n" for name in names))
    printed = []
    for line in output.splitlines():
        item = re.fullmatch(
            r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])", line
        )
        check(item, line)
        deps = set(item[2].split(", ")) if item[2] else set()
        check(deps <= BASIS, "unapproved dependency " + line)
        printed.append(item[1])
    check(printed == names, "incomplete kernel checks")
    print(output, end="")


def reject_mutants():
    definitions = SOURCE.split("theorem fresh_fact", 1)[0]
    # Facts checked independently from the theorem scripts, including the pre-fix transition.
    probes = [
        ("old stamp", "min previous stamp", "let _ := previous; stamp",
         "(applyCommand ⟨⟨10, 3⟩, []⟩ 1 20).key = ⟨10, 3⟩"),
        ("never rewind", "min previous stamp", "let _ := stamp; previous",
         "(applyCommand ⟨⟨30, 3⟩, []⟩ 1 20).key = ⟨20, 3⟩"),
        ("changed intent", "stamp, s.key.activation", "stamp, s.key.activation + 1",
         "(applyCommand ⟨⟨10, 3⟩, []⟩ 1 10).key = ⟨10, 3⟩"),
        ("duplicate fact", "if cmd ∈ s.commands", "if False",
         "(applyCommand (applyCommand ⟨⟨10, 3⟩, []⟩ 1 20) 1 30).commands = [1]"),
    ]
    for title, correct, broken, claim in probes:
        check(definitions.count(correct) == 1, title + " target missing")
        probe = "\nexample : " + claim + " := by decide\nend RewindCursor\n"
        lean(definitions + probe)
        lean(definitions.replace(correct, broken) + probe, reject=True)
        print("refuted:", title)


if __name__ == "__main__":
    proof()
    reject_mutants()
