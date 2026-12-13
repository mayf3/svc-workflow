"""Rebuild transfer theorems and compare structural, consumer and reader models."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import itertools

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parents[2]
LAB = PROJECT / "formal/development"
sys.path.insert(0, str(HERE))
import readback  # noqa: E402

MODULES = {
    "Transfer": ("Replanning", 11),
    "Countermodels": ("Transfer", 10),
    "Work": ("Std", 11),
    "EventBinding": ("Std", 7),
    "Subject": ("Std", 10),
    "Feedback": ("Std", 14),
    "Portfolio": ("Std", 11),
    "Observation": ("Work", 10),
}
MODULES.update(
    {
        "Failover": ("Observation", 12),
        "Kits": ("Work", 9),
        "Freeze": ("Std", 10),
        "Exhaustion": ("Kits Failover", 6),
    }
)
TABLES = {
    "steps": (256, "Failover.coded"),
    "kits": (4096, "Kits.coded"),
    "lost": (4096, "Exhaustion.coded"),
    "clocks": (4096, "Freeze.clocks"),
    "starts": (4096, "Freeze.entry"),
    "graph": (4096, "fun i => Countermodels.code (Countermodels.testGame i)"),
    "tag": (4096, "fun i => Countermodels.tagAction i (4097*i+9)"),
    "work": (4096, "Work.answers"),
    "stream": (64, "EventBinding.coded"),
    "partitions": (4096, "Feedback.coded"),
    "families": (1536, "Portfolio.coded"),
    "observations": (4096, "Observation.coded"),
    "route": (64, "Observation.policy"),
    "differences": (4096, "Feedback.diagnostics"),
}


def need(cond, reason):
    if not cond:
        raise ValueError(reason)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def receipt(rows):
    return {
        "length": len(rows),
        "sha256": sha(json.dumps(rows, separators=(",", ":")).encode()),
    }


def check(exe, work):
    def run(*args):
        r = subprocess.run(
            [exe, *args],
            cwd=work,
            env={
                "HOME": str(work),
                "TMPDIR": str(work),
                "LEAN_PATH": str(work),
                "PATH": "/usr/bin:/bin",
            },
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=180,
        )
        need(
            not r.returncode
            and not r.stderr
            and not re.search(r"(error|warning):", r.stdout),
            (r.stdout + r.stderr)[-700:],
        )
        return r.stdout

    version = run("--version")
    need("version 4.19.0," in version, "Lean version")
    need(set(MODULES) == {p.stem for p in HERE.glob("*.lean")}, "proof inventory")
    names = []
    sources = {}
    for mod in ("Strategy", "Replanning", *MODULES):
        here = HERE if mod in MODULES else LAB / "proofs"
        data = (here / (mod + ".lean")).read_text()
        need(
            not re.search(
                r"\b(sorry|admit|axiom|unsafe|native_decide|implemented_by|extern|run_tac)\b",
                data,
            ),
            "proof escape",
        )
        need(
            not re.search(
                r"^\s*(?:#|elab |macro |syntax |opaque |attribute )", data, re.M
            ),
            "unexpected command",
        )
        if mod in MODULES:
            parent, count = MODULES[mod]
            need(re.findall(r"^import (.+)$", data, re.M) == parent.split(), "imports")
            declarations = re.findall(r"^(?:theorem|lemma) (\w+)", data, re.M)
            need(len(set(declarations)) == len(declarations) == count, "declarations")
            names.extend(mod + "." + n for n in declarations)
        sources[mod] = sha(data.encode())
        (work / (mod + ".lean")).write_text(data)
        need(
            not run("-DwarningAsError=true", "-o", mod + ".olean", mod + ".lean"),
            "diagnostics",
        )
    base = "".join("import " + name + "\n" for name in MODULES)
    (work / "Audit.lean").write_text(
        base + "".join("#print axioms " + n + "\n" for n in names)
    )
    log = run("Audit.lean")
    seen = []
    used = set()
    for line in log.splitlines():
        match = re.fullmatch(
            r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])",
            line,
        )
        need(match, "audit parse")
        seen.append(match[1])
        if match[2]:
            used.update(match[2].split(", "))
    need(
        names == seen and used <= {"Classical.choice", "propext", "Quot.sound"},
        "proof coverage",
    )
    script = base + "".join(
        f"#eval (List.range {n}).map ({expr})\n" for n, expr in TABLES.values()
    )
    script += "".join(f"#eval Subject.chunk {i}\n" for i in range(16))
    (work / "Tables.lean").write_text(script)
    raw = run("Tables.lean")
    outputs = json.loads("[" + re.sub(r"\]\s+\[", "],[", raw.strip()) + "]")
    rows = dict(zip(TABLES, outputs[: len(TABLES)], strict=True))
    rows["subjects"] = unpack(outputs[len(TABLES) :])
    for key, v in rows.items():
        expected = 65536 if key == "subjects" else TABLES[key][0]
        need(len(v) == expected and all(type(x) is int for x in v), "table shape")
    return rows, dict(
        theorems=len(seen),
        dependencies=sorted(used),
        version="4.19.0",
        audit=sha(log.encode()),
        sources=sources,
    )


def unpack(chunks):
    need(len(chunks) == 16, "chunk count")
    results = []
    for chunk in chunks:
        need(len(chunk) == 4096, "chunk size")
        for v in chunk:
            need(type(v) is int and v // 4 == len(results), "chunk coordinate")
            results.append(v % 4)
    return results


def policy(mask):
    # Reverse attraction starting from accepted states. A possible self loop
    # is still unresolved on first arrival, so it cannot justify an action.
    actions = [a for a in ((1, 0) if mask & 4 else (0, 1)) if mask & (1 << a)]
    captured = {2} if mask & 8 else set()
    moves = {0: 0, 1: 0}
    for _ in range(2):
        more = set()
        for s in (0, 1):
            if s in captured:
                continue
            for a in actions:
                flags = (mask >> (4 + 4 * s + 2 * a)) & 3
                nexts = ({s + 1} if flags & 1 else set()) | (
                    {s} if flags & 2 else set()
                )
                if nexts and nexts <= captured:
                    moves[s] = a + 1
                    more.add(s)
                    break
        captured.update(more)
    digits = [int(s in captured) + 2 * moves[s] for s in (0, 1)]
    return digits[0] + 8 * digits[1], moves[0]


def compare(rows):
    for i, (g, t) in enumerate(zip(rows["graph"], rows["tag"], strict=True)):
        need((g, t) == policy(i), "graph or arbitrary label")
    for i, code in enumerate(rows["subjects"]):
        x, y = divmod(i, 256)
        need(code == int(x % 8 == y % 8) + 2 * int(x == y), "visit binding")
    need(
        rows["subjects"].count(3) == 256 and rows["subjects"].count(1) == 7936,
        "visit collisions",
    )
    for i, code in enumerate(rows["partitions"]):
        m, pair = divmod(i, 256)
        x, y = divmod(pair, 16)
        need(
            code == 2 * (i % 2) + int(x != 0 and y != 0 and x & y == 0 and x | y == m),
            "disjoint split",
        )
    for i, code in enumerate(rows["families"]):
        xs, ys = i // 96, i // 6 % 16
        avoid = 0 if xs == ys else 1 if xs > ys else 2
        blocked = avoid if i % 2 or i // 2 % 3 == avoid else 0
        need(code == avoid + 3 * int(blocked != 1) + 6 * int(blocked != 2), "sampling")
    for k, code in enumerate(rows["route"]):
        spent = k // 4
        expected = 0
        if k & 1 and spent < 4:
            expected = 1 if spent < 2 else 2 if k & 2 else 0
        need(code == expected, "budget")
    for k, code in enumerate(rows["steps"]):
        steps = [k // (4**j) % 4 for j in range(4)]
        result = next((x for x in steps if x != 0), 0)
        need(
            code == int(result == 1) + 2 * int(steps[:2] == [0, 0]),
            "switch and delivery",
        )
    for i, code in enumerate(rows["differences"]):
        x, y = divmod(i, 64)
        expected = sum(
            5**p * (1 + y // f % 4)
            for p, f in enumerate((16, 4, 1))
            if y // f % 4 != x // f % 4
        )
        need(code == expected, "diagnostic encoding")
    for m, code in enumerate(rows["stream"]):
        need(code == int((m & 31) == 16) + 2 * int(m < 32), "evidence window")
    for i, code in enumerate(rows["clocks"]):
        a, s, z, t = i // 512, i // 64 % 8, i // 8 % 8, i % 8
        need(code == int(a < s < z) + 2 * int(a < s < t < z), "observation window")
        need(rows["starts"][i] == int(i % 8 == 7 and z + s <= a), "admission")
    same = 0
    for k, (a, b, c, d) in enumerate(itertools.product(range(1, 9), repeat=4)):
        x = sum(1 for h, w in ((a, b), (c, d)) for _ in range(h) for _ in range(w))
        y = next(t + d for t in range(17) if t - c >= a and t >= b)
        need(divmod(rows["work"][k], 100) == (x, y), "work")
        same += x == y
        u = max(a + c, b + d, b + c + d)
        v = max(b + c, a) + d
        need(
            rows["observations"][k] == int(u == v) + 2 * int(u == y) + 4 * int(v == y),
            "AP counterexample",
        )
        need((u == v) == (a <= b + min(c, d) or c == d), "boundary")

        def supply(w, h):
            return sum(j <= h for j in range(1, w + 1))

        left = supply(a, b) + supply(c, d)
        mid = supply(a, c) + supply(b, d)
        right = supply(a, d) + supply(b, c)
        val = rows["kits"][k]
        need((val % 17, val // 17 % 17, val // 289) == (left, mid, right), "inventory")
        first = min(min(a, d), min(b, c))
        last = max((a + d) * b, c)
        need(
            rows["lost"][k] == int(first == right) + 2 * int(last == right),
            "DF counterexample",
        )
        need(
            first < right <= last and (last == right) == (a == b == d == 1 and c <= 2),
            "accidental hits",
        )
    need(
        sum(x % 2 == 0 for x in rows["observations"]) == 644
        and rows["lost"].count(2) == 2,
        "changed observations",
    )
    return dict(
        tables={k: receipt(v) for k, v in rows.items()},
        winning=sum(v & 1 for v in rows["graph"]),
        agree=same,
        disagree=4096 - same,
    )


def main():
    need(
        len(sys.argv) == 2
        and sys.flags.isolated
        and sys.flags.no_site
        and sys.dont_write_bytecode
        and __debug__,
        "use python3.11 -ISB verify.py /absolute/lean",
    )
    exe = Path(sys.argv[1])
    need(exe.is_absolute() and exe.is_file(), "absolute Lean path")
    scratch = PROJECT / "target"
    need(
        not scratch.is_symlink()
        and scratch.is_dir()
        and scratch.stat().st_uid == os.geteuid()
        and scratch.stat().st_mode & 0o7777 == 0o700,
        "needs physical private target",
    )
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir=scratch) as tmp:
        rows, proof = check(exe, Path(tmp))
        info = compare(rows)
    print(
        json.dumps(
            dict(proof=proof, comparison=info, observations=readback.recheck()),
            indent=2,
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    main()
