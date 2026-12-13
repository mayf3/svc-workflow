"""Rebuild all local proofs. Compare isolated predicates, strategies and durable trials."""
from __future__ import annotations

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path[:0] = [str(HERE), str(ROOT)]
import fixture_matrix  # noqa: E402
import shared_fixture as shared  # noqa: E402

BASIS = {"Classical.choice", "propext", "Quot.sound"}
NAMES = {
    "Causality": 11, "Transcript": 8,
    "Inquiry": 8, "Binding": 8, "Prompt": 8, "Resources": 5, "Development": 12, "Succession": 10, "Identity": 8,
    "Readback": 6, "Finite": 5, "Strategy": 11, "Gates": 8, "Recovery": 10,
    "Ranking": 4, "Bootstrap": 6, "Entry": 9, "SharedVersion": 9,
    "Transport": 5, "Replanning": 5, "ServiceTime": 9, "Batch": 7, "Observation": 4, "Uncertainty": 8, "TimingEvidence": 4,
}
VECTORS = {
    "engines": ("Causality.engines", 4096),
    "intervals": ("Causality.encoded", 512),
    "transcript": ("Transcript.coded", 1024),
    "inquiry": ("Inquiry.coded", 864),
    "ports": ("Resources.encoded", 49),
    "takeover": ("Succession.encoded", 64),
    "assistance": ("Gates.assistance", 1024),
    "operation": ("Gates.operation", 1024),
    "question": ("Gates.question", 128),
    "intake": ("Gates.intake", 3072),
    "optimizer": ("Gates.optimizer", 32),
    "entry": ("Entry.encoded", 8),
    "strategy": ("FiniteStudy.encoded", 4096),
    "restart": ("FiniteStudy.restart", 4096),
    "shared": ("SharedVersion.encoded", 4096),
}


def require(p, reason):
    if not p:
        raise ValueError(reason)


def sha(value):
    return hashlib.sha256(value).hexdigest()


def packed(v):
    return json.dumps(v, sort_keys=True, allow_nan=False, separators=(",", ":")).encode()


def check_lean(exe, tmp):
    path = tmp / "proof"
    path.mkdir()

    def invoke(*args):
        r = subprocess.run(
            [exe, *args], cwd=path, stdin=subprocess.DEVNULL, capture_output=True,
            text=True, timeout=240, env=dict(LEAN_PATH=str(path), PATH="/usr/bin:/bin",
                                             LC_ALL="C", HOME=str(path), TMPDIR=str(path)))
        require(r.returncode == 0 and not r.stderr and not re.search(
            r"(warning|error):", r.stdout), "Lean diagnostics " + (r.stdout+r.stderr)[-1400:])
        return r.stdout

    version = invoke("--version").strip()
    require("version 4.19.0," in version, "use Lean 4.19.0")
    left = {x.stem: x for x in HERE.glob("*.lean")}
    require(set(left) == set(NAMES), "unexpected proof inventory")
    modules, names, sources = [], [], {}
    while left:
        count = len(left)
        for mod, file in sorted(left.items()):
            require(file.is_file() and not file.is_symlink(), "irregular proof")
            src = file.read_text()
            imports = re.findall(r"^import (.+)$", src, re.M)
            if not imports or not set(imports).issubset({"Std", *modules}):
                continue
            ns = "FiniteStudy" if mod == "Finite" else mod
            require(re.findall(r"^namespace (.+)$", src, re.M) == [ns], "namespace " + mod)
            require(not re.search(
                r"\b(sorry|admit|axiom|unsafe|native_decide|implemented_by|extern|run_tac)\b",
                src), "disallowed proof declaration")
            require(not re.search(
                r"^\s*(?:#|macro |elab |opaque |syntax |attribute )", src, re.M),
                "unexpected metaprogramming")
            ids = re.findall(r"^(?:theorem|lemma) (\w+)", src, re.M)
            require(len(ids) == len(set(ids)) == NAMES[mod], "declaration count " + mod)
            sources[mod] = sha(file.read_bytes())
            shutil.copyfile(file, path/file.name)
            require(invoke("-o", mod+".olean", file.name) == "", "unexpected compiler output")
            names.extend(ns+"."+n for n in ids)
            modules.append(mod)
            left.pop(mod)
        require(len(left) < count, "imports unresolved")
    base = "".join("import "+m+"\n" for m in modules)
    (path/"Audit.lean").write_text(base + "".join("#print axioms "+n+"\n" for n in names))
    output = invoke("Audit.lean")
    audit = {}
    for line in output.splitlines():
        item = re.fullmatch(
            r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])", line)
        require(item and item[1] not in audit, "audit response")
        deps = set(item[2].split(", ")) if item[2] else set()
        require(deps <= BASIS, "unapproved dependency")
        audit[item[1]] = deps
    require(list(audit) == names, "incomplete dependency audit")
    (path/"Tables.lean").write_text(base + "".join(
        f"#eval (List.range {n}).map {expression}\n" for expression, n in VECTORS.values()))
    raw = invoke("Tables.lean")
    rows = json.loads("[" + re.sub(r"\]\s+\[", "],[", raw.strip()) + "]")
    vectors = dict(zip(VECTORS, rows, strict=True))
    for key, row in vectors.items():
        require(len(row) == VECTORS[key][1] and all(type(x) is int for x in row), "shape "+key)
    return dict(version="4.19.0", modules=len(modules), declarations=len(names),
                sources=sha(packed(sources)), audit=sha(output.encode())), vectors


def oracle(code):
    """Synchronous least fixed point. The complement must be a trap."""
    edges = [[(code >> (s*6 + a*3)) & 7 for a in range(2)] for s in range(2)]
    reached = 4
    verdict = [0, 0]
    for layer in (1, 2, 3):
        frontier = 0
        for s, actions in enumerate(edges):
            if reached & (1 << s):
                continue
            for a, post in enumerate(actions):
                if post and post & ~reached == 0:
                    require(layer <= 2, "bad depth bound")
                    verdict[s] = 2*(layer-1)+1+a
                    frontier |= 1 << s
                    break
        if not frontier:
            break
        reached |= frontier
    for s, v in enumerate(verdict):
        if not v:
            require(all(m == 0 or m & (7 ^ reached) for m in edges[s]), "invalid trap")
    return verdict[0] + 10*verdict[1]


def restart(code, optimal):
    """Calculate two fixed policies and independently play each to its fixed point."""
    edges = [[(code >> (s*6 + a*3)) & 7 for a in range(2)] for s in range(2)]
    live = 4 | sum(1 << i for i, choices in enumerate(edges) if 4 in choices)
    reset = [next((a for a, m in enumerate(choices, 1) if m and not m & ~live), 0)
             for choices in edges]
    best = [((v-1) % 2)+1 if v else 0 for v in (optimal % 10, optimal // 10)]

    def wins(policy):
        reached = 4
        for _ in range(2):
            frontier = 0
            for s, chosen in enumerate(policy):
                if chosen:
                    post = edges[s][chosen-1]
                    require(post, "unusable chosen action")
                    if not post & ~reached:
                        frontier |= 1 << s
            reached |= frontier
        return bool(reached & 1)

    code_pair = sum(x << (2*i) for i, x in enumerate(reset+best))
    return code_pair, wins(reset), wins(best)


def compare(actual, expected, name):
    require(packed(actual) == packed(expected), "different result in "+name)


def expected_entry(m):
    authorized = bool(m & 1)
    matches = bool(m & 2)
    code = 1 if m & 4 else 2
    return (1 if not authorized else 6 if matches else 10) + 16 * code


def differential(v):
    sys.path.insert(0, str(HERE.parent))
    from ledger import Refused, recovery
    from host import engine_record, service_ports
    cases = [0, 49151, 49152, 55121, 55439, 65535, 65536]
    ports = []
    for x in cases:
        for y in cases:
            try:
                service_ports([x, y])
            except Refused:
                ports.append(0)
            else:
                ports.append(1)
    compare(v["ports"], ports, "paired service dependencies")
    compare(v["takeover"], [int(recovery(*(bool(i & 1 << n) for n in range(6))))
                            for i in range(64)], "developer takeover")
    from itertools import product
    from checks import exact, ordered, ordered_windows, window
    engines = []
    for p, a, b, d in product(range(8), repeat=4):
        row = dict(writer=2, pid=3, time=a, input=sha(b"p"), command=sha(packed(["e"])))
        receipt = dict(code=0, at=b, hash=sha(b"v"), log=sha(b"g"))
        try:
            result = engine_record(row, receipt, previous=p, until=d, writer=2, prompt=b"p",
                                   argv=["e"], output=b"v", diagnostic=b"g")
        except Refused:
            engines.append(0)
        else:
            require(result == b, "expected end of inference")
            engines.append(1)
    require(sum(engines) == 70, "expected every strictly ordered quadruple")
    compare(v["engines"], engines, "model start and completion")
    available = [window(i*1000) for i in range(1, 5)] + [window(i, 1000) for i in range(1, 5)]
    spans = []
    for group in product(available, repeat=3):
        try:
            ordered_windows(group)
        except Refused:
            spans.append(0)
        else:
            spans.append(1)
    compare(v["intervals"], spans, "causal precedence across clock precisions")
    from mission import native_until_readback
    transcripts = []
    for code in [0, False, 0.0, None]:
        for log, *times in product([1, 2, 3, 2.0], repeat=4):
            try:
                exact([code, log], [0, 2], "transcript")
                ordered(times)
            except Refused:
                transcripts.append(0)
            else:
                transcripts.append(1)
    require(sum(transcripts) == 1, "one valid strictly increasing transcript")
    compare(v["transcript"], transcripts, "typed exit, exact diagnostics and ordering")
    decisions = []
    for name in ("upgrade", "take", "continue", "observe"):
        for tape in product((0, 73, 74, 78, 79, 99), repeat=3):
            stream = iter(tape)
            try:
                native_until_readback(name, lambda k, src=stream: dict(mode=k, status=next(src)))
            except StopIteration:
                decisions.append(1)
            except Refused:
                decisions.append(2)
            else:
                decisions.append(0)
    compare(v["inquiry"], decisions, "native recovery decisions")
    reference = fixture_matrix.tables()
    reference["intake"] = fixture_matrix.intake_table()
    for key, data in reference.items():
        compare(v[key], data, key)
    compare(v["strategy"], [oracle(i) for i in range(4096)], "policy or trap")
    transitions = [restart(i, result) for i, result in enumerate(v["strategy"])]
    compare(v["restart"], [r[0] for r in transitions], "stationary policies")
    for value, (_, reset, best) in zip(v["strategy"], transitions, strict=True):
        require(best == bool(value % 10) and (not reset or best), "stationary guarantee")
    compare(v["shared"], shared.encoded(), "catalog order")
    compare(v["optimizer"], [(i & 7) & (4 if i & 8 else 6 if i & 16 else 7)
                             for i in range(32)], "optimizer projection")
    compare(v["entry"], [expected_entry(m) for m in range(8)], "open-case projection")
    stats = Counter(code % 10 for code in v["strategy"])
    require(set(stats) <= set(range(5)), "inconclusive small game")
    choices = v["shared"]
    first = [c % 4 for c in choices]
    joint = [c // 4 for c in choices]
    strict = sum(bool(x) and x == y for x, y in zip(first, joint, strict=True))
    costs = [sum(x or 3 for x in z) for z in (first, joint)]
    return {
        "predicates": {k: len(x) for k, x in reference.items()},
        "games": dict(count=4096, startTrap=stats[0], one=stats[1]+stats[2],
                      two=stats[3]+stats[4], firstActions=[stats[1]+stats[3], stats[2]+stats[4]]),
        "restart": dict(fixedHorizon=sum(row[1] for row in transitions),
                        leastHorizon=sum(row[2] for row in transitions)),
        "catalogues": dict(count=4096, localAccept=sum(map(bool, first)), localAll=strict,
                           jointAll=sum(map(bool, joint)), attempts=costs),
        "tableDigests": {k: sha(packed(x)) for k, x in v.items()},
    }


def check_engine(parent):
    trial = shared.study(parent)
    rows = trial["tested"]
    require(len({tuple(r["inputs"]) for r in rows}) == len(rows) == 39, "case universe")
    summary = {}
    for name in shared.MODES:
        summary[name] = {key: sum(r[name][key] for r in rows)
                         for key in ("installedForAll", "spend", "inspections")}
    summary["faults"] = {k: {name: v[name] for name in ("selection", "generation", "spend", "lost")}
                         for k, v in trial["faults"].items()}
    summary["cases"] = len(rows)
    summary["traces"] = sha(packed(trial))
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lean", type=Path)
    args = parser.parse_args()
    require(args.lean.is_absolute() and args.lean.is_file(), "absolute Lean path required")
    require(sys.flags.isolated and sys.dont_write_bytecode and __debug__, "run Python with -IB")
    with TemporaryDirectory(prefix="oc-check-") as work:
        root = Path(work)
        proof, vectors = check_lean(args.lean, root)
        result = dict(proof=proof, comparison=differential(vectors), journal=check_engine(root))
        print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
