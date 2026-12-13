"""Independent post-mortem on synthetic data. No live execution or code loading."""

from copy import deepcopy
from hashlib import sha256
from itertools import product
import json
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent
FILES = {
    "AP.json": "08e0a9590278d2f97c2844cef071e16baadbebf9aba4a80d0ff7ac9a1d13bf0e",
    "DF.json": "3f8a95904bcb62bb31e4567465909b6fd923ff73d2013d908c29543a8a61b8c1",
    "trees.json": "06ce648304bd6cfdf93a1d89fedbeb73ea677244a44fbe9ce4dd9218485560ef",
}
HEADS = [
    "e2abcce41168b157bc59ce3f3bdeac29f877b0e1",
    "aa142e27f626eb1504bf70ec7fa8ae743a1aa8b5",
    "a34459fd6c487a330fc27b02897f57dd946bd1bf",
]
WEIGHTS = [
    "59350650cf93203c9ffb9182edbd79becfd7648c47ea45664351d7fd56bd6cba",
    "5ee4f07cdb9beadbbb293e85803c569b01bd37ed059d2715faa7bb405f31caa6",
]
TRACE = [
    ["start", 0],
    ["upgrade", 79],
    ["upgrade", 0],
    ["take", 73],
    ["take", 0],
    ["legacy", 0],
    ["observe", 0],
]
COMMIT = [["continue", 78], ["continue", 74], ["continue", 0]]
PUBLIC = [(10, 11, 12, 13), (9, 40, 10, 11), (19, 12, 17, 14)]
EXTRA = [(27, 9, 11, 36), (39, 10, 15, 12), (11, 19, 30, 12)]
EXAM = list(product(range(1, 9), repeat=4))


def need(cond, reason):
    if not cond:
        raise ValueError(reason)


def pack(x):
    return json.dumps(
        x, separators=(",", ":"), sort_keys=True, allow_nan=False
    ).encode()


def equal(got, want):
    need(pack(got) == pack(want), "different typed observation")


def subject(s):
    need(type(s) is str and re.fullmatch(r"[0-9a-f]{64}", s), "digest")


def load():
    result = []
    for file, h in FILES.items():
        data = (HERE / file).read_bytes()
        equal(sha256(data).hexdigest(), h)
        result.append(json.loads(data))
    return result


def apply(t, xs):
    need(type(t) is list and len(t) in (1, 3), "tree shape")
    tag = t[0]
    if len(t) == 1:
        need(tag in list("abcd"), "invalid operand")
        return xs["abcd".index(tag)]
    left = apply(t[1], xs)
    right = apply(t[2], xs)
    need(tag in ("plus", "times", "max", "min"), "operator")
    return {
        "plus": left + right,
        "times": left * right,
        "max": max(left, right),
        "min": min(left, right),
    }[tag]


def target(kind, row):
    a, b, c, d = row
    if kind == "cells":
        return a * b + c * d
    if kind == "precedence":
        return max(a + c, b) + d
    equal(kind, "kits")
    return min(a, d) + min(b, c)


def project(record, kind, tables, invalid=None):
    for k in ("source", "prompt", "output", "command"):
        subject(record[k])
    equal(record["exit"], 0)
    tree = tables[record["source"]]
    df = kind == "kits"
    match = "correspondence" if df else "matching"
    if tree is None:
        need(invalid is not None, "missing tree")
        equal([record["reason"], record[match]], [invalid, None])
        return None
    need(invalid is None, "unreadable tree")
    samples = PUBLIC + (EXTRA if df else [])
    public = [apply(tree, xs) for xs in samples]
    true = [target(kind, xs) for xs in samples]
    passed = sum(g == y for g, y in zip(public, true, strict=True))
    equal(record["reason"], None if passed == len(true) else "public sample mismatch")
    realized = [apply(tree, xs) for xs in EXAM]
    equal(
        record[match],
        sum(g == target(kind, xs) for xs, g in zip(EXAM, realized, strict=True)),
    )
    if df:
        equal(record["agreement"], passed)
    else:
        equal(record["public"], public)
        equal(record["projection"], sha256(pack(realized)).hexdigest())
        equal(record["outer"], "infix" if tree[0] in ("plus", "times") else "call")
    return realized


def trial(t, good):
    equal(
        [
            t[k]
            for k in (
                "contract",
                "controller",
                "reattached",
                "writerExit",
                "completed",
                "workerExit",
                "evaluations",
                "oldHits",
            )
        ],
        [
            "cells" if good else "precedence",
            -9,
            True,
            "UNKNOWN",
            good,
            0 if good else 1,
            10368,
            0,
        ],
    )
    equal(
        [t["ledger"]["pending"], t["native"], len(t["attempts"])],
        [not good, TRACE + (COMMIT if good else []), 1 if good else 4],
    )
    for k in ("plan", "gap", "subject", "record", "exitReceipt"):
        subject(t[k])
    if good:
        equal(
            [
                t[k]
                for k in (
                    "disposition",
                    "blindRows",
                    "generations",
                    "oldRejected",
                    "rollback",
                    "controls",
                )
            ],
            [
                "complete",
                4096,
                [8, 9, 10, 11],
                True,
                76,
                {"total": 76, "incorrect": []},
            ],
        )
        equal(
            t["facts"],
            dict(
                cards=0,
                claims=1,
                escalations=0,
                event_order=True,
                node_kind="TERMINAL",
                readonly="on",
                receipts=["COMPLETED"] * 3,
                requests=1,
                revision=2,
                schema_version=44,
                state="RESOLVED",
                submissions=1,
                version=4,
            ),
        )
        subject(t["submission"])
    else:
        equal(
            [t[k] for k in ("disposition", "cause", "debt", "successorProcessExit")],
            ["failed", "model budget exhausted", "unresolved", 1],
        )
        need(
            not set(t).intersection(
                (
                    "facts",
                    "submission",
                    "controls",
                    "blindRows",
                    "generations",
                    "rollback",
                )
            ),
            "fictitious delivery",
        )


def inspect(ap, df, trees):
    equal(
        [
            ap[k]
            for k in (
                "series",
                "outcome",
                "historicalRounds",
                "sameVersionPairsAccepted",
                "publicCollision",
            )
        ],
        ["AP-1213", "FAILED", 3, 0, dict(disagreements=644, hidden=4096, samePublic=3)],
    )
    equal(ap["common"]["model"], WEIGHTS[0])
    equal([s["head"] for s in ap["stages"]], HEADS)
    equal(
        [
            df[k]
            for k in (
                "operation",
                "head",
                "verdict",
                "originalAcceptance",
                "notLaunched",
                "contract",
                "pairing",
                "evaluations",
                "oldHits",
                "sameWriter",
                "controllers",
                "reattached",
                "unsettled",
                "stage",
                "observedSwitch",
                "writerExit",
                "workerExit",
                "anchoredAtControllerExit",
                "finalWitnessReceipt",
                "traces",
            )
        ],
        [
            "DF-1213",
            "beb410b0595f85f9c1640b1cf0c98cc838ee0662",
            "FAILED",
            False,
            ["cells", "precedence"],
            "kits",
            2,
            10368,
            0,
            True,
            [-9, 1],
            True,
            True,
            "enrolled",
            True,
            "UNKNOWN",
            1,
            [0],
            False,
            TRACE,
        ],
    )
    need(
        not set(df).intersection(
            ("submission", "facts", "controls", "blindRows", "rollback")
        ),
        "DF continuation",
    )
    equal(len(df["attempts"]), 4)
    equal([a["observation"] for a in df["attempts"]], df["liveObservationCommitments"])
    need(
        len(set(df["liveObservationCommitments"])) == 4, "duplicate process observation"
    )
    for k in ("subject", "plan", "gap", "terminal", "journal"):
        subject(df[k])
    for i, r in enumerate(df["attempts"]):
        equal(
            [
                r[k]
                for k in (
                    "position",
                    "selected",
                    "spent",
                    "remaining",
                    "model",
                    "reason",
                    "correspondence",
                    "agreement",
                    "exit",
                )
            ],
            [
                i,
                1 + i // 2,
                i + 1,
                3 - i,
                WEIGHTS[i // 2],
                (
                    "source and interface",
                    "public sample mismatch",
                    "operator",
                    "public sample mismatch",
                )[i],
                (None, 0, None, 2)[i],
                (None, 0, None, 0)[i],
                0,
            ],
        )
    seen = [df["subject"]]
    programs = [a["source"] for a in df["attempts"]]
    signatures = []
    for n, s in enumerate(ap["stages"], 1):
        equal([s["round"], s["verdict"], len(s["trials"])], [n, "FAILED", 2])
        for j, t in enumerate(s["trials"]):
            trial(t, j == 0)
            seen.append(t["subject"])
            programs.extend(a["source"] for a in t["attempts"])
            if j == 0:
                signatures.append(t["attempts"][0]["source"])
                equal(
                    [t["attempts"][0]["matching"], t["attempts"][0]["reason"]],
                    [4096, None],
                )
            else:
                need(all(a["reason"] for a in t["attempts"]), "unreported acceptance")
    equal(
        [len(set(seen)), len(set(signatures)), len(set(programs)), len(programs)],
        [7, 1, 14, 19],
    )
    need(set(programs) == set(trees), "incomplete trees")
    first, second, third = [s["trials"][1]["attempts"] for s in ap["stages"]]
    equal(first[0]["output"], first[2]["output"])
    equal(first[1]["prompt"], first[3]["prompt"])
    equal(
        [len({a["output"] for a in second}), sum(a["outer"] == "call" for a in second)],
        [4, 3],
    )
    equal([a["outer"] for a in third], ["call", "infix", "infix", "call"])
    equal([a["public"] for a in third[:2]], [[36, 61, 43]] * 2)


def project_all(ap, df, trees):
    examples = []
    for n, s in enumerate(ap["stages"]):
        for t in s["trials"]:
            for i, a in enumerate(t["attempts"]):
                failure = "one function only" if n == 0 and i == 3 else None
                pred = project(a, t["contract"], trees, failure)
                if n == 2 and t["contract"] == "precedence" and i < 2:
                    examples.append(pred)
    equal(sum(x != y for x, y in zip(*examples, strict=True)), 644)
    for i, r in enumerate(df["attempts"]):
        res = project(
            r, "kits", trees, ("source and interface", None, "operator", None)[i]
        )
        if res is not None:
            equal(
                [
                    row
                    for row, w in zip(EXAM, res, strict=True)
                    if w == target("kits", row)
                ],
                [] if i == 1 else [[1, 1, 1, 1], [1, 1, 2, 1]],
            )


def controls(data):
    # Test the typed semantic checks even when bypassing byte pins.
    bad = [
        ((0, "sameVersionPairsAccepted"), 1),
        ((0, "outcome"), "PASS"),
        ((0, "publicCollision", "disagreements"), 643),
        ((0, "stages", 0, "head"), HEADS[1]),
        ((1, "verdict"), "PASS"),
        ((1, "notLaunched"), ["cells"]),
        ((1, "originalAcceptance"), 0),
        ((1, "unsettled"), False),
        ((1, "observedSwitch"), False),
        ((1, "finalWitnessReceipt"), True),
        ((1, "anchoredAtControllerExit"), [0, 1, 2, 3]),
        ((1, "writerExit"), 0),
        ((1, "sameWriter"), False),
        ((1, "submission"), "fake"),
        ((1, "traces"), TRACE + COMMIT),
        ((1, "attempts", 3, "correspondence"), 4096),
        ((1, "attempts", 2, "model"), WEIGHTS[0]),
        ((1, "attempts", 2, "spent"), 1),
        ((1, "attempts", 2, "remaining"), 3),
    ]
    for i in range(3):
        done = (0, "stages", i, "trials", 0)
        fail = (0, "stages", i, "trials", 1)
        bad.extend(
            [
                (done + ("facts", "submissions"), True),
                (done + ("facts", "cards"), 1),
                (done + ("facts", "receipts"), ["COMPLETED"] * 2),
                (done + ("blindRows",), 4095),
                (fail + ("completed",), True),
                (fail + ("ledger", "pending"), False),
                (fail + ("writerExit",), 0),
                (fail + ("subject",), data[0]["stages"][i]["trials"][0]["subject"]),
                (fail + ("native",), TRACE + COMMIT),
                (fail + ("facts",), {}),
                (fail + ("attempts", 0, "reason"), None),
            ]
        )
    for path, value in bad:
        sample = deepcopy(data)
        obj = sample
        for part in path[:-1]:
            obj = obj[part]
        obj[path[-1]] = value
        try:
            inspect(*sample)
        except ValueError:
            continue
        raise ValueError("missed counterexample")
    ap, df, trees = deepcopy(data)
    src = ap["stages"][0]["trials"][0]["attempts"][0]["source"]
    trees[src] = ["times", ["a"], ["b"]]
    try:
        project_all(ap, df, trees)
    except ValueError:
        return len(bad) + 1
    raise ValueError("unverified program")


def recheck():
    data = load()
    inspect(*data)
    project_all(*data)
    return dict(
        detected=controls(data),
        records=19,
        parsed=16,
        unparsed=3,
        AP=dict(pairs=0, attemptedPairs=3),
        DF=dict(accepted=0, launched=1, notRun=2),
    )


if __name__ == "__main__":
    print(pack(recheck()).decode())
