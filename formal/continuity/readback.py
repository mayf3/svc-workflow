"""Post-exit reader of the private source of truth. No Engine or worker calls."""

from contextlib import closing
import json
import os
import sqlite3
import stat

from bindings import attempt_key, context, e, ref, root_key
from contract import promise_set
from continuity.bundle import Private, digest, load
from partition import ABSENT, NO_PLATFORM, partitions
from receivers import coordinates
from recovery import catalog
from sources import PINS, encode, require, sha
from reopen import reopen


def basis(batch, group, inventory):
    first = group[0]
    ctx = context(group)
    call = batch["planned"] if first["slot"] == 0 else None
    roster = promise_set(group, inventory, call)
    p = roster.promises[0]
    (identity,) = batch["calls"][first["slot"]][0]["sends"]
    dependency = ref("dependency", ctx.scope.domain, attempt_key(first, identity))
    fact = dict(
        root=p.root,
        source=ref("source", "native"),
        visit=ref("visit", first["visit"]),
        case=ref("case", first["case"]),
        responsibility=1,
        version=first["version"],
        eligible=True,
        prerequisite=ref("prerequisite", p.root, sha(encode(inventory)), p.revision),
        checkpoint=ref("point", p.root, first["visit"], first["version"]),
        dependencies=[dependency],
        effects=[],
    )
    return ctx, roster, fact


def local_proof(row):
    """Positive local POST predicate. Provenance and ledger joins are additional checks."""
    return (
        row["allowed"] is True
        and row["compatible"] is True
        and row["grants"] is True
        and type(row["high"]) is type(row["old"]) is int
        and row["high"] >= row["old"]
        and type(row["receivers"]) is int
        and row["receivers"] == 2
        and row["event"] == ["POST", "verified", 3]
    )


def check_trace(report, inventory, diff, batch, group):
    old, options = catalog(inventory)
    incompatible, trial, final = options
    ctx, roster, fact = basis(batch, group, inventory)
    first, *rest = report["audit"]
    installation = report["install"]
    ledger = first["ledger"]
    require(e.is_ref(installation) and e.is_ref(ledger) and len(rest) == 7, "unknown local ledger")
    high = diff["scenarios"][0]["old"]["high"]
    low = diff["scenarios"][0]["main"]["high"]
    require(low < high == 2, "unexpected issuance before upgrade")
    expected = []
    nonces = set()
    owner = group[0]
    delivered = batch["calls"][owner["slot"]][0]
    (original,) = delivered["sends"]
    native_key = attempt_key(owner, original)
    receipt = delivered["nativeReceipt"]
    require(e.is_ref(receipt) and sha(encode(delivered)) == owner["delivery_sha256"],
            "missing original acknowledgment")
    image = first["turn"]["image"]
    require(e.is_ref(image), "not a frozen image")

    def record(phase, label, generation, choice, target, predecessor, **extras):
        if choice is None:
            scope = installation
            intent = digest("init", ledger, installation)
            point = roster.cutoff
        else:
            parent = 2 if choice == 2 else 0
            scope = digest(
                "attempt-v1",
                installation,
                ledger,
                fact["root"],
                digest(fact),
                fact["dependencies"],
                fact["effects"],
                parent,
                old.key,
                options[choice].key,
                ctx.scope.epoch,
                2 - choice,
            )
            intent = digest("intent-v1", scope)
            point = fact["checkpoint"]
        version = PINS[json.loads(target.infrastructure)["reader"]][1]
        nonce = report["audit"][len(expected)]["turn"]["nonce"]
        require(e.is_ref(nonce) and nonce not in nonces, "reused read challenge")
        nonces.add(nonce)
        token = ref("reopen", nonce, fact["root"], ledger, intent, scope, phase, generation,
                    target.key, version, image, native_key)
        expected.append(
            dict(
                turn=dict(nonce=nonce, token=token, result=receipt, image=image, version=version),
                root=fact["root"],
                ledger=ledger,
                epoch=ctx.scope.epoch,
                scope=scope,
                event=[phase, label, generation],
                target=target.key,
                predecessor=predecessor.key,
                intent=intent,
                checkpoint=point,
                checker=ref("checker", "lab-v1"),
                allowed=label in ("degraded-checkpoint", "verified"),
                **extras,
            )
        )

    def probe(phase, choice, target, generation, label, lost=False):
        incompatible = choice == 0
        record(
            phase,
            label,
            generation,
            choice,
            target,
            old,
            reader="upstream" if incompatible else "installed",
            old=high,
            high=low if incompatible else high,
            compatible=not incompatible,
            receivers=1 if lost else 2,
            grants=not lost,
            **coordinates(group, inventory, lost),
        )

    record("BASE", "degraded-checkpoint", 0, None, old, old)
    probe("PRE", 0, incompatible, 1, "incompatible-reader")
    probe("PRE", 1, trial, 1, "verified")
    probe("POST", 1, trial, 1, "incomplete-consumption", lost=True)
    record("RESTORE_PRE", "degraded-checkpoint", 2, 1, old, trial)
    record("RESTORE_POST", "degraded-checkpoint", 2, 1, old, trial)
    probe("PRE", 2, final, 3, "verified")
    probe("POST", 2, final, 3, "verified")
    require(
        encode(report["audit"]) == encode(expected)
        and encode(report["checks"]) == encode([p["event"] for p in expected])
        and local_proof(rest[-1]),
        "different original, intent, receiver or independent POST",
    )
    return expected


def plan_pin(site, ctx, roster, group, old, choices):
    roots = [
        dict(key=p.root, promise=ref("promise", p), role=ref("duty", r["owner"]), budget=3)
        for r, p in zip(group, roster.promises, strict=True)
    ]
    ids = [
        ctx.scope.installation,
        ctx.scope.domain,
        ctx.scope.principal,
        ref("source", "native"),
        ref("checker", "lab-v1"),
        roster.cutoff,
    ]
    return digest(
        "isolated-installation-v1",
        True,
        ids,
        roots,
        str(site / "custodian"),
        str(site / "space"),
        ctx.now + 300,
        old.key,
        [x.key for x in choices],
    )


def verification(observed, now):
    if observed is None:
        return None
    probe = {
        k: observed[k]
        for k in ("root", "intent", "predecessor", "ledger", "epoch", "checker", "scope", "checkpoint")
    }
    probe.update(phase=observed["event"][0], generation=observed["event"][2], bundle=observed["target"])
    return dict(
        probe=probe,
        checker=probe["checker"],
        observed=now,
        expires=now + 120,
        accepted=observed["allowed"],
    )


def sequence(group, checks, old, choices):
    _, trial, final = choices
    owner = root_key(group[0])

    def row(phase, generation, slot=None, root=owner):
        active = {0: old, 1: trial, 2: old, 3: final}[generation]
        return (phase, root, generation, active.key, None if slot is None else checks[slot])

    return [
        row("ENROLL", 0, 0),
        row("RESERVE", 0),
        row("REJECT", 0, 1),
        *(row("FINISH", 0, root=root_key(x)) for x in group[1:]),
        row("RESERVE", 0),
        row("STAGE", 0, 2),
        row("SWITCH", 1, 2),
        row("REJECT", 1, 3),
        row("ROLLBACK", 2, 4),
        row("RESTORE", 2, 5),
        *(row("FINISH", 2, root=root_key(x)) for x in group[1:]),
        row("RESERVE", 2),
        row("STAGE", 2, 6),
        row("SWITCH", 3, 6),
        row("ACCEPT", 3, 7),
    ]


def read_site(site, batch, group, report, inventory, diff):
    """Read only immutable known files after all recovery children have exited."""
    ctx, roster, fact = basis(batch, group, inventory)
    old, choices = catalog(inventory)
    pin = plan_pin(site, ctx, roster, group, old, choices)
    require(report["install"] == pin, "wrong enrolled directory")
    checks = check_trace(report, inventory, diff, batch, group)
    # Repeat both version reads on the original sealed image, outside the
    # mission. The turn digest also occurs in the pre-dispatch Svc receipt.
    owner = group[0]
    (issued,) = batch["calls"][owner["slot"]][0]["sends"]
    for name, (_, revision) in PINS.items():
        sample = next(row["turn"] for row in checks if row["turn"]["version"] == revision)
        observed = reopen(site, name, owner["slot"], issued, ref("observer", pin, revision))
        require(observed == (sample["image"], sample["result"]), "reader evidence did not replay")
    expected = sequence(group, checks, old, choices)
    with Private(site / "custodian") as custody, Private(site / "space") as data:
        image = data.read("journal.sqlite")
        seal = json.loads(custody.read("highwater"))
        head = seal["record"]
        require(
            seal["proof"] == digest("witness-v1", head)
            and head["image"] == sha(image)
            and head["ledger"] == checks[0]["ledger"]
            and head["binding"] == digest("journal-v1", pin, custody.identity, data.identity)
            and head["phase"] == "ACCEPT"
            and head["generation"] == 3
            and head["revision"] == len(expected)
            and head["epoch"] == ctx.scope.epoch
            and head["now"] == ctx.now
            and head["format"] == 1
            and data.info("journal.next") is None,
            "unconfirmed high water",
        )
        for option in (old, *choices):
            require(load(data, option) == option, "lost candidate bytes")
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("PRAGMA temp_store=MEMORY")
        db.execute("PRAGMA trusted_schema=OFF")
        db.deserialize(image)
        db.execute("PRAGMA query_only=ON")
        require(db.execute("PRAGMA quick_check").fetchall() == [("ok",)], "incomplete journal")
        state = json.loads(db.execute("SELECT state FROM current WHERE id=1").fetchone()[0])
        rows = db.execute("SELECT revision,phase,event FROM audit ORDER BY revision").fetchall()
    for n, (raw, step) in enumerate(zip(rows, expected, strict=True), 1):
        revision, phase, payload = raw
        expected_phase, root, generation, pointer, check = step
        rec = json.loads(payload)
        require(
            revision == n
            and phase == expected_phase
            and rec["root"] == root
            and rec["generation"] == generation
            and rec["pointer"] == pointer
            and rec["epoch"] == ctx.scope.epoch
            and rec["at"] == ctx.now
            and encode(rec["verification"]) == encode(verification(check, ctx.now)),
            "unexpected local transaction",
        )
        if check is not None:
            require(
                all(rec[k] == check[k] for k in ("checkpoint", "intent", "scope")),
                "different committed intent",
            )
    issued = [json.loads(payload) for _, phase, payload in rows if phase == "RESERVE"]
    for item, index in zip(issued, (1, 2, 6), strict=True):
        require(
            item["intent"] == checks[index]["intent"] and item["observation"] == digest(fact),
            "reservation does not match the original",
        )
    roles = state["roots"]
    require(
        state["ledger"] == head["ledger"]
        and state["active"] == choices[-1].key
        and state["generation"] == 3
        and state["pending"] is None
        and state["last"] == checks[-1]["intent"]
        and state["deadline"] == ctx.now + 300
        and set(roles) == {root_key(r) for r in group}
        and [roles[root_key(r)]["remaining"] for r in group] == [0] + [3] * (len(group) - 1)
        and roles[fact["root"]]["observation"] == fact
        and len(state["results"]) == 3,
        "incomplete original ledger",
    )
    for i, name, left, generation in [
        (1, "REJECTED", 2, 0),
        (5, "RESTORED", 1, 2),
        (7, "REPAIRED", 0, 3),
    ]:
        intent = checks[i]["intent"]
        out = state["results"][intent]
        require(
            out["status"] == name
            and out["remaining"] == left
            and out["generation"] == generation
            and out["root"] == fact["root"]
            and out["checkpoint"] == fact["checkpoint"]
            and out["intent"] == intent,
            "incorrect independent result",
        )
    return dict(
        ledger=head["ledger"],
        image=head["image"],
        revision=len(rows),
        binding=pin,
        checkpoints=sha(encode(checks)),
        retained=sha(encode([entry["turn"] for entry in checks])),
        generations=[0, 1, 2, 3],
        remaining=[2, 1, 0],
        active=state["active"],
        slots=list(choices[-1].hashes),
    )


def read_provider(local, batch, inventory):
    group = partitions(batch["opened"], batch["scenario"])[-1]
    ctx = context(group)
    roster = promise_set(group, inventory, batch["planned"] if group[0]["slot"] == 0 else None)
    permitted = batch["scenario"] not in NO_PLATFORM
    handles = (
        sorted(ref("operation", p.root, k) for p in roster.promises for k in p.operations)
        if permitted
        else []
    )
    file = local / "lab-provider.sqlite3"
    info = file.lstat()
    require(
        stat.S_ISREG(info.st_mode)
        and info.st_nlink == 1
        and info.st_uid == os.geteuid()
        and stat.S_IMODE(info.st_mode) == 0o600
        and 0 < info.st_size < 1_000_000,
        "invalid private provider",
    )
    with os.fdopen(os.open(file, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as fd:
        require(os.path.samestat(os.fstat(fd.fileno()), info), "store swapped")
        image = fd.read()
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("PRAGMA temp_store=MEMORY")
        db.execute("PRAGMA trusted_schema=OFF")
        db.deserialize(image)
        db.execute("PRAGMA query_only=ON")
        require(db.execute("PRAGMA quick_check").fetchall() == [("ok",)], "incomplete effect store")
        readers = db.execute(
            "SELECT op,subject,epoch,issued,expires FROM readers ORDER BY op"
        ).fetchall()
        grants = db.execute("SELECT op,subject,epoch,issued,expires FROM grants ORDER BY op").fetchall()
        results = db.execute("SELECT op,receipt FROM applied ORDER BY op").fetchall()

    def expected(delta):
        return [
            (key, ctx.scope.principal, ctx.scope.epoch, ctx.now - 1, ctx.now + delta) for key in handles
        ]

    require(
        set(batch["probed"]) == set(handles)
        and readers == expected(80)
        and grants == expected(50)
        and results == [(k, ref("lab-commit", k)) for k in handles]
        and batch["provider"] == [[*g, v[1]] for g, v in zip(grants, results, strict=True)],
        "different original provider ledger or unauthorized lookup",
    )
    return dict(
        image=sha(image),
        authority=len(grants),
        checks=len(batch["probed"]),
        results=len(results),
        effectDigest=sha(encode(results)),
    )


def site_layout(names, count):
    # Exact set even for a blocked mission. The SQL pair witnesses
    # publication or its absence. Unrecognised entries are never ignored.
    return names == {
        "scheduler", "lab-provider.sqlite3", "publication.json",
        *(f"site-{i}" for i in range(count)),
    }


def read_sites(local, batch, inventory, diff):
    groups = partitions(batch["opened"], batch["scenario"])
    sites = [] if batch["scenario"] in ABSENT else groups
    info = local.lstat()
    require(
        stat.S_ISDIR(info.st_mode)
        and info.st_uid == os.geteuid()
        and stat.S_IMODE(info.st_mode) == 0o700
        and site_layout({x.name for x in local.iterdir()}, len(sites)),
        "unexpected local recovery sites",
    )
    receipts = [
        read_site(
            local / f"site-{i}",
            batch,
            group,
            batch["recovery" if i == 0 else "secondary"],
            inventory,
            diff,
        )
        for i, group in enumerate(sites)
    ]
    require(len({x["ledger"] for x in receipts}) == len(sites), "shared ledger across domains")
    return receipts
