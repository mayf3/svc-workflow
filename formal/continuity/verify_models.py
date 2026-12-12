"""Recheck kernel dependencies and compare executable models with independent code."""

from __future__ import annotations

from itertools import product
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys

from bindings import S, d, e, native_run, ref
from sources import HERE, HOME, encode, require, scratch, sha

LEAN = Path(os.environ.get("LEAN_BIN", HOME / ".elan/toolchains/leanprover--lean4---v4.19.0/bin/lean"))
BASIS = {"propext", "Quot.sound", "Classical.choice"}
SECTIONS = {"Assurance", "Custody", "Limits", "Lineage", "Durability"}


def lean(tmp, *argv):
    result = sp.run(
        [LEAN, *argv],
        cwd=tmp,
        env=dict(HOME=str(tmp), PATH="/usr/bin:/bin", LEAN_PATH=str(tmp), LC_ALL="C", TMPDIR=str(tmp)),
        timeout=240,
        stdin=sp.DEVNULL,
        capture_output=True,
        text=True,
    )
    if result.returncode or result.stderr or re.search(r"(warning|error):", result.stdout):
        sys.stderr.write((result.stdout + result.stderr)[-1500:])
        raise RuntimeError("Lean verification failed")
    return result.stdout


def prove(tmp):
    version = lean(tmp, "--version").strip()
    require("version 4.19.0," in version, "wrong Lean")
    files = sorted(HERE.glob("*.lean"))
    require({f.stem for f in files} == SECTIONS, "unexpected proof set")
    modules = {}
    names = []
    for f in files:
        raw = f.read_bytes()
        src = raw.decode()
        require(
            not f.is_symlink()
            and src.startswith("import Std\n")
            and not re.search(
                r"\b(sorry|admit|axiom|unsafe|native_decide|implemented_by|extern|run_tac)\b", src
            )
            and not re.search(r"^\s*(?:#|macro |elab |opaque |syntax |attribute )", src, re.M),
            "unaudited declaration",
        )
        scope = "Obligation." + f.stem
        require(re.findall("^namespace (.+)$", src, re.M) == [scope], "proof namespace changed")
        local = re.findall(r"^(?:theorem|lemma) (\w+)", src, re.M)
        require(local and len(local) == len(set(local)), "theorem scan failed")
        names.extend(scope + "." + n for n in local)
        (tmp / f.name).write_bytes(raw)
        require(lean(tmp, "-o", f.stem + ".olean", f.name) == "", "unexpected compiler output")
        modules[f.stem] = dict(sha256=sha(raw), theorems=len(local))
    imports = "".join("import " + m + "\n" for m in modules)
    checks = imports + "".join("#print axioms " + n + "\n" for n in names)
    (tmp / "Audit.lean").write_text(checks)
    output = lean(tmp, "Audit.lean")
    result = {}
    for line in output.splitlines():
        item = re.fullmatch(
            r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])", line
        )
        require(item and item[1] not in result, "unreadable proof dependencies")
        deps = item[2].split(", ") if item[2] else []
        require(set(deps) <= BASIS, "unapproved premise")
        result[item[1]] = deps
    require(list(result) == names, "missing kernel checks")
    return imports, dict(
        version=version,
        compiler=sha(LEAN.read_bytes()),
        modules=modules,
        theorems=len(names),
        axioms=result,
    )


def flag(value):
    require(type(value) is bool, "not a Boolean")
    return str(value).lower()


def test_context():
    scope = e.Scope(ref("lab", 1), ref("d", 1), ref("agent", 1), 1)
    return e.Context(scope, 10, {s: ref("origin", s.value) for s in S})


def account_vectors():
    ctx = test_context()
    root = ref("original", 1)
    p = e.Promise(root, ref("goal", 1), ref("item", 1), ref("v", 1), (ref("out", 1),))
    roster = e.Roster(ref("cutoff", 1), ref("v", 1), (p,))
    key = ref("roster", roster)
    for delivery, paid, answer, helped, complete in product((True, False), repeat=5):
        for observed in (6, 7, 8, 9, 10):
            member = ctx.bind(S.MEMBERSHIP, key, e.Membership(roster), 7, 11)
            a = ctx.bind(S.ACCEPTANCE, root, e.Acceptance(p, p.outputs, ref("a", 1), delivery), 8, 11)
            b = ctx.bind(S.SETTLEMENT, root, e.Settlement(p, paid, paid, (), ref("b", 1)), 9, 11)
            trace = ctx.bind(
                S.INTERVENTION,
                key,
                e.Intervention(roster, complete, (root,) if helped else ()),
                observed,
                11,
            )
            q = e.Question(ref("q", 1), 1)
            proof = ctx.bind(
                S.ANSWER, root, e.Answer(q, ref("person", 1), ref("answer", 1), answer), 8, 11
            )
            report = d.account(ctx, roster, member, (d.Item(root, a, b, answers=(proof,)),), trace)
            ticket = f"⟨7,8,9,{flag(delivery)},{flag(paid)},{flag(answer)}⟩"
            yield "clear", f"Assurance.clear [{ticket}]", report.clear
            yield (
                "unattended",
                f"Assurance.alone [{ticket}] {observed} {flag(complete)} {flag(helped)}",
                report.unattended is True,
            )


def authority_vectors():
    ctx = test_context()
    root = ref("original", 1)
    k = e.Operation(*(ref("op", i) for i in range(6)))
    for issued, observed, valid, until, expires in product(
        (8, 10), (9, 10, 11), (8, 11), (10, 11), (9, 12)
    ):
        g = e.Grant(
            k,
            ref("who", 1),
            ref("why", 1),
            ctx.scope.principal,
            ref("operation", root, k),
            issued,
            valid,
            expires,
            1,
            e.Authority.GRANTED,
        )
        permit = ctx.bind(S.AUTHORITY, root, g, observed, until)
        actual = d.operation(ctx, root, k, None, permit)
        # Use the equivalent min/max check proved by Custody.window_iff.
        condition = f"({issued} ≤ {observed} ∧ max {observed} {valid} ≤ 10 ∧ 10 < min {until} {expires})"
        yield "grant-" + str(until), "decide " + condition, actual.authority == e.Authority.GRANTED


def local_vectors():
    for l, s, a in product(list(e.Lifecycle), list(e.Status), [None, *e.Executor]):
        args = " ".join(
            map(flag, (l == e.Lifecycle.ACTIVE, s == e.Status.ACTIVE, a == e.Executor.AGENT))
        )
        yield "agent-pool", "Assurance.hr " + args, d.hr_agent(l, s, a)
    yield from account_vectors()
    yield from authority_vectors()
    for raw in ("a" * 64, "f" * 63, "A" * 64, "1" * 65, "0" * 64, "x" * 64, "0" * 63 + "1"):
        for tag in ("sha256:", "", "broken:"):
            arg = tag + raw
            try:
                native_run(
                    dict(
                        job="a",
                        revision=4,
                        occurrence="r",
                        run="a",
                        request="i",
                        idempotency="i",
                        payloadHash=arg,
                        slot=1,
                    )
                )
                ok = True
            except (RuntimeError, ValueError):
                ok = False
            yield "wire", f'(Lineage.parse "{arg}".toList).isSome', ok


def native_vectors(folder):
    report = json.loads((folder / "run.json").read_bytes())
    require(
        report["full"] and set(report["runs"]) == {"installed", "upstream", "held", "partial"},
        "a complete run is required",
    )
    for name, entry in report["runs"].items():
        raw = (folder / (name + ".json")).read_bytes()
        require(entry["run"]["artifactSha256"] == sha(raw), "mismatched worker capture")
        run = json.loads(raw)
        schedule = run["schedule"]
        for sample in schedule.get("boundary", ()):
            slot = schedule["call"]["slot"]
            require(slot % 1000 == 0, "non-integral second")
            yield "cron", f"Custody.pastBucket {slot // 1000} {sample['ms']}", sample["due"]
        for s in run["compatibility"]["scenarios"]:
            # Pinned control creates exactly 2 generations. Only the "held"
            # path leaves a sparse archived generation above the hot maximum.
            high = s["before"]["high"]
            expected = f"Limits.high ⟨{s['main']['high']},{2 if s['name'] == 'held' else 0}⟩"
            yield "issuer", f"({expected} == {high})", s["old"]["high"] == high
            yield "noLoss", f"({expected} == {s['main']['high']})", s["main"]["high"] == s["old"]["high"]
        for decision in run["decisions"]:
            # Real calls use one live attempt and no previous consumption.
            observed = decision["result"]
            closed = not observed["open"]
            ended = observed["termination"] == "settled"
            yield (
                "reentry",
                f"Assurance.rejoin {flag(closed)} {flag(ended)} true true",
                observed["resume"],
            )
        for check in (run["recovery"] or {}).get("audit", ()):
            if "high" in check:
                yield (
                    "readers",
                    f"Durability.ok {check['old']} 2 ⟨{check['high']},{check['receivers']}⟩",
                    check["allowed"],
                )
        decisions = entry["result"]["account"]
        tickets = []
        for post, seen in zip(run["after"], run["calls"], strict=True):
            done = post["node"] == post["goal"] and post["origin_submissions"] == 1
            paid = seen[-1]["judgment"] == "business_commitment_observed"
            tickets.append(f"⟨1,2,3,{flag(done)},{flag(paid)},false⟩")
        xs = "[" + ",".join(tickets) + "]"
        yield "cohort", f"(Assurance.debt {xs} == {decisions['remaining']})", True
        yield "cohort", f"Assurance.alone {xs} 3 true false", decisions["unattended"]


def compare(tmp, imports, cases):
    src = imports + "open Obligation\n"
    counts = {}
    for tag, expr, expected in cases:
        require(flag(expected) in ("true", "false"), "bad vector")
        src += f"#eval ({expr} : Bool)\n"
        counts[tag] = counts.get(tag, 0) + 1
    (tmp / "Evaluation.lean").write_text(src)
    values = lean(tmp, "Evaluation.lean").splitlines()
    for value, (label, expr, expect) in zip(values, cases, strict=True):
        require(value == flag(expect), f"disagreement in {label}: {expr}")
    return dict(vectors=len(cases), byKind=counts, input=sha(encode(cases)), output=sha(encode(values)))


def main():
    require(len(sys.argv) in (1, 2), "at most one run directory")
    with scratch() as tmp:
        imports, proof = prove(tmp)
        cases = list(local_vectors())
        if len(sys.argv) == 2:
            cases.extend(native_vectors(Path(sys.argv[1])))
        report = dict(proof=proof, difference=compare(tmp, imports, cases), native=len(sys.argv) == 2)
        print(json.dumps(report, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
