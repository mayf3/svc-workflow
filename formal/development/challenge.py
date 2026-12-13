"""Task generator and independent examiner. No decoder implementation or developer imports."""
from itertools import product
from pathlib import Path
import random
import sys

from ledger import need, release_file, seal, sha, store
import pure

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "unattended"))
import exercise as stock  # noqa: E402

ENGINES = ("firstOnly", "scan", "index")
COUNT = 16 * 6 ** 3


def schema(seed):
    """Names and partition are drawn only after the initiating process exits."""
    rng = random.Random(seed)
    groups = rng.sample(("alpha", "beta", "gamma", "delta", "sigma", "omega"), 2)
    tags = rng.sample(("red", "blue", "green", "gold", "black", "white", "pink", "gray"), 4)
    names = list(pure.KEYS[:4])
    rng.shuffle(names)
    return [(groups[i // 2], tags[i], field) for i, field in enumerate(names)]


def encode(layout, row):
    obj = {key: row[key] for key in pure.KEYS[4:]}
    for group, tag, name in layout:
        obj.setdefault(group, {})[tag] = row.get(name)
    return obj


def projection(raw):
    return [{k: r.get(k) for k in pure.KEYS} for r in raw]


def examples(layout):
    data = []
    for n in (17, 29):
        event = dict(zip(pure.KEYS, [f"case-{n}", f"visit-{n}", f"agent-{n}", n,
                                     "TECHNICAL", "ACCEPTED" if n == 17 else "WAITING"], strict=True))
        data.append(dict(input=encode(layout, event), output=event))
    return data


def prove_gap(rows, goal, *, stop=COUNT):
    """Run the real catalog before any normalization. Errors are inconclusive."""
    need(rows and goal and all(type(r.get("case")) is str and r["case"] for r in goal),
         "empty target")
    need(len(rows) <= 128 and tuple(stock.PROGRAMS) == stock.LAYERS and
         tuple(map(len, stock.PROGRAMS.values())) == (16, 6, 6, 6), "catalog drift")
    seen, results, hits = set(), [], []
    for i, choices in enumerate(product(*stock.PROGRAMS.values())):
        if i >= stop:
            break
        p = dict(zip(stock.LAYERS, choices, strict=True))
        identity = seal(p)
        need(identity not in seen, "duplicate program")
        seen.add(identity)
        outputs = []
        for engine in ENGINES:
            out, work = stock.workflow(p, rows, engine)
            outputs.append([engine, seal(out), work, out == goal])
            if out == goal:
                hits.append([identity, engine])
        results.append([identity, outputs])
    need(len(results) == COUNT, "incomplete traversal")
    return dict(input=seal(rows), goal=seal(goal), results=results, catalog=seal(stock.PROGRAMS),
                hits=hits, engines=list(ENGINES))


def miss(report, rows, goal):
    # Require both the observations and the structural absence. An empty hit
    # list, a count or an exception cannot authorize a request.
    need(report["input"] == seal(rows) and report["goal"] == seal(goal)
         and report["catalog"] == seal(stock.PROGRAMS) and not report["hits"]
         and all(not set(stock.ALIASES[0]).intersection(r) for r in rows)
         and all(type(r.get("case")) is str and r["case"] for r in goal) and goal and rows,
         "gap unconfirmed")
    identities = [seal(dict(zip(stock.LAYERS, c, strict=True))) for c in product(*stock.PROGRAMS.values())]
    need(len(identities) == COUNT and len(set(identities)) == COUNT
         and [x[0] for x in report["results"]] == identities and report["engines"] == list(ENGINES)
         and all([v[0] for v in attempts] == list(ENGINES)
                 and all(v[3] is False and v[1] != seal(goal) for v in attempts)
                 for _, attempts in report["results"]), "missing candidate results")


def check_source(raw, layout, seed):
    """Held-out field and history tests. The model receives no failing rows."""
    adapter = pure.verify(raw)
    total = 0
    # Recovering all unique sentinels with a fixed projection establishes
    # every path, including fields that may be null on the original case.
    sentinels = {k: f"distinct-{seed}-{i}" for i, k in enumerate(pure.KEYS)}
    need(adapter.apply(encode(layout, sentinels)) == sentinels, "sentinel mismatch")
    for i in range(64):
        rows, _ = stock.fixtures(seed + i, 3 + i % 23)
        need([adapter.apply(encode(layout, r)) for r in rows] == projection(rows), "field mismatch")
        total += len(rows)
    return dict(source=adapter.source, paths=seal(adapter.paths), examples=total)


def repair():
    """Reuse the original finite solver only for the four pre-existing layers."""
    trace = []
    progress = stock.search(stock.initial(), lambda state: trace.append(seal(state)))
    p = progress["program"]
    need(set(progress["fixed"]) == set(stock.LAYERS) and all(stock.valid(k, p) for k in p),
         "unrepaired layer")
    mode, report = stock.optimizer(p, stock.CALIBRATION)
    valid = [v for v in report.values() if v[0]]
    need(mode and report[mode][0] and report[mode][1] == min(v[1] for v in valid)
         and not report["firstOnly"][0], "invalid optimization")
    return p, dict(mode=mode, costs=report, trace=trace, progress=progress)


def materialize(folder, p, source):
    slots = {**p, "source": source.decode("ascii")}
    need(set(slots) == {*stock.LAYERS, "source"}, "release membership")
    digest = seal(slots)
    if not (folder / digest).exists():
        store(folder / digest, slots)
    need(release_file(folder, digest) == slots, "stage drift")
    return digest


def consume(folder, digest, layout, rows, seed):
    """Reload every member from the same immutable bundle at its point of use."""
    slots = release_file(folder, digest)
    need(set(slots) == {*stock.LAYERS, "source"}, "incomplete bundle")
    readbacks = {}
    program = {}
    for key in (*stock.LAYERS, "source"):
        member = release_file(folder, digest)[key]
        readbacks[key] = seal(member)
        if key != "source":
            program[key] = member
    code = slots["source"].encode("ascii")
    adapter = pure.verify(code)
    need(all(stock.valid(k, program) for k in stock.LAYERS), "incompatible consumer")
    mode, costs = stock.optimizer(program, stock.CALIBRATION)
    need(mode is not None and costs[mode][0] and
         costs[mode][1] == min(v[1] for v in costs.values() if v[0]), "selection")
    for i in range(64):
        cases, expected = stock.fixtures(seed + i, 3 + i % 23)
        decoded = [adapter.apply(encode(layout, row)) for row in cases]
        need(stock.workflow(program, decoded, mode)[0] == expected, "history mismatch")
    actual, visits = stock.workflow(program, [adapter.apply(r) for r in rows], mode)
    without, _ = stock.workflow(program, rows, mode)
    need(actual and without != actual, "absorbed or bypassed developer")
    return actual, dict(reads=visits, members=readbacks, actual=seal(actual), mode=mode,
                        source=sha(code), ablation=seal(without), digest=digest)
