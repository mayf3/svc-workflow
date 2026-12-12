"""Frozen promises and original coordinates for the four isolated examples."""

from __future__ import annotations

from attest import COMMIT, TREE, URL
from bindings import e, manifests, materials_for, native_run, ref, root_key
from recovery import catalog
from sources import encode, require, sha

SOURCE = e.SourceTarget(
    ref("repo", "mayf3/svc-workflow"),
    COMMIT,
    ref("tree", "continuity", TREE),
    ref("proposed-source", URL, COMMIT, TREE),
)
GOALS = (
    "tested-upgrade-consumed-delivered-once",
    "article-through-reader-test",
    "test-effect",
    "test-effect",
)


def revision(inventory):
    option = catalog(inventory)[1][-1]
    return e.Target(manifests(inventory)[1], *option.hashes[1:])


def start(rows, inventory):
    return dict(
        original=root_key(rows[0]),
        candidate=catalog(inventory)[1][-1].key,
        target=ref("planned-target", revision(inventory)),
    )


def promise_set(rows, inventory, call):
    # Freeze the expected future identity, never treat it as a receipt.
    roots = tuple(root_key(r) for r in rows)
    require(
        len(set(roots)) == len(rows)
        and tuple(row["slot"] for row in rows) in ((0,), (1, 2, 3), (0, 1, 2, 3))
        and len({(r["domain"], r["owner"]) for r in rows}) == 1,
        "missing original at enrollment",
    )
    bindings = manifests(inventory)
    promises = []
    for root, row in zip(roots, rows, strict=True):
        i = row["slot"]
        goal = ref("goal", GOALS[i], row["family"], row["goal"])
        subject = ref("subject", row["definition"], row["context_sha256"])
        version = ref("revision", row["definition_version"], row["visit"])
        receipts = ()
        grants = ()
        plan = None
        sources = ()
        if i == 0:
            plan = e.VersionPlan(
                revision(inventory), (native_run(call),), ref("purpose", root, goal), (SOURCE,)
            )
            sources = bindings
        elif i == 1:
            receipts = materials_for(row, bindings[0].workbench)
        else:
            # A fixture platform and private test account. No real permission.
            require(row["platform"] in ("fixture-a", "fixture-b"), "unknown channel")
            grants = (
                e.Operation(
                    ref("platform", row["platform"]),
                    ref("account", row["owner"]),
                    ref("action", "lab-publication"),
                    ref("content", row["context_sha256"], "fixture-v1"),
                    sha(b"fixture note"),
                    ref("intent", row["intent"]),
                ),
            )
        outputs = (ref("expected", root, subject, goal, version),)
        promises.append(
            e.Promise(
                root,
                goal,
                subject,
                version,
                outputs,
                materials=receipts,
                manifests=sources,
                operations=grants,
                versions=plan,
            )
        )
    return e.Roster(
        ref("cutoff", roots, sha(encode(rows))), ref("contract", "private-v1"), tuple(promises)
    )


def verify_source(row, facts):
    expected = dict(sha=COMMIT, url=URL, test_receipt=sha(encode(facts)))
    require(
        row["source_binding"] == expected
        and facts["source"]["commit"] == COMMIT
        and facts["source"]["tree"] == TREE
        and facts["source"]["pull"] == URL
        and facts["sourceReceipt"] == sha(encode(facts["source"]))
        and facts["exit"] == 0,
        "source or regression receipt mismatch",
    )
    return expected


def signed_step(before, after, phase, basis):
    require(
        phase in {"resolve", "advance"}
        and before["root"] == after["root"]
        and before["visit"] == after["visit"]
        and before["case"] == after["case"]
        and after["version"] == before["version"] + int(phase == "advance"),
        "wrong activation",
    )
    # An observation digest, never an independent permission.
    return sha(
        encode(
            [
                phase,
                before["root"],
                after["case"],
                after["version"],
                before["intent"],
                before["visit"],
                basis,
            ]
        )
    )


def outcome(rows):
    return sha(
        encode(
            [
                dict(
                    slot=x["slot"],
                    root=x["root"],
                    case=x["case"],
                    visit=x["visit"],
                    goal=x["goal"],
                    node=x["node"],
                    resolution=x["resolution"],
                    edges=x["submissions"][x["before_submissions"] :],
                )
                for x in rows
            ]
        )
    )
