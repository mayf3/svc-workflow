"""Read-only experiment on the original native execution of one repair initiator.

This checks a copy of the real fixture's store. No authority is transferred
between production hosts. Only the original owner of this local replacement
is used here. The separate multi-generation reader control is still required.
"""

import json
import secrets

from archive import stage
from bindings import S, attempt_key, bind, d, e, ref, root_key
from continuity.bundle import Private
from sources import HERE, NODE, PINS, encode, native, require, scratch, sha


def save(site, core, row):
    slot = row["slot"]
    call = core.calls[slot][0]
    require(
        call["phase"] == "planned" and sha(encode(call)) == row["delivery_sha256"]
        and e.is_ref(call["nativeReceipt"]),
        "missing original delivery",
    )
    # The only writers are the already-exited, synthetic Core processes.
    # No production store or caller-selected path can enter this fixture.
    require(slot in (0, 1), "only the local repair initiator")
    source = core.folder / ("root-" + str(slot))
    path = source / "router.json"
    require(not source.is_symlink() and not path.is_symlink() and path.is_file()
            and not list(source.glob("router.json.*archive*")), "not a single clean control")
    blob = path.read_bytes()
    with Private(site) as folder:
        folder.replace("turn.json", blob)
    return call["nativeReceipt"], sha(blob)


def reopen(site, label, slot, identity, token):
    with Private(site) as folder:
        blob = folder.read("turn.json")
    require(label in PINS and identity["process"] == identity["sequence"] == 1, "wrong version")
    with scratch() as root:
        stage(root, label, ["packages/agent-router/src/reconciliation/store.js"])
        worker = root / label
        for name in ("receipt.mjs", "reopen.mjs"):
            (worker / name).write_bytes((HERE / name).read_bytes())
        (worker / "turn.json").write_bytes(blob)
        got = native(worker, [NODE, "reopen.mjs"], encode(dict(
            identity=identity, slot=slot, challenge=token,
        )))
    require(got["challenge"] == token and e.is_ref(got["result"])
            and type(got["high"]) is int and got["high"] == 1, "no original after restart")
    return sha(blob), got["result"]


def check(ctx, record, bundle, probe):
    row, identity = record.rows[0], record.originals[0]
    require(root_key(row) == probe.root, "wrong enrollment")
    key = attempt_key(row, identity)
    label = json.loads(bundle.infrastructure)["reader"]
    expected, frozen = record.retained
    nonce = secrets.token_hex(32)
    token = ref("reopen", nonce, probe.root, probe.ledger, probe.intent, probe.scope, probe.phase,
                probe.generation, probe.bundle, PINS[label][1], frozen, key)
    # The challenge is fixed outside both readers and unique even when the
    # same intent is retried. The fixture clock is constant on this interval.
    image, result = reopen(record.plan.workspace.parent, label, row["slot"], identity, token)
    require(image == frozen, "replaced native source")
    restart = e.Restart(probe.bundle, token, ctx.now)
    prior = e.Termination(key, e.End.SETTLED, expected)
    post = e.Termination(key, e.End.SETTLED, result)
    # Single-turn subcheck only. Journal balances are checked by the
    # independent ledger observer, never inferred from the Router.
    before = e.Continuity(
        probe.checkpoint, probe.ledger, 1, (1,), (), (key,),
        ref("visit", row["visit"]), ref("case", row["case"]), 0,
        record.plan.deadline, record.plan.binding, probe.checker,
    )
    reader = e.Reader(probe.bundle, before, True, True, True, would_discard=True,
                      pre_restart=(prior,), restart=restart)
    proof = bind(ctx, S.TERMINATION, probe.root, e.RestartRead(restart, post))
    require(d.compatible(ctx, probe.root, probe.bundle, before,
                         bind(ctx, S.CHECKER, probe.root, reader), (proof,),
                         deletes_evidence=True, expected_restart=restart),
            "lost original dependency on native restart")
    return dict(nonce=nonce, token=token, result=result, image=image, version=PINS[label][1])
