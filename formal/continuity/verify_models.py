"""Recheck kernel dependencies and compare executable models with independent code."""

from __future__ import annotations

from itertools import product
from dataclasses import replace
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
SECTIONS = {
    "Assurance",
    "Custody",
    "Limits",
    "Lineage",
    "Durability",
    "Progress",
    "Coherence",
    "CommitBoundary",
    "Origin",
    "Dispatch",
    "Observation",
    "Timing",
    "Disposition",
    "History",
    "Lineup",
    "Reentry",
    "Autonomy",
}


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
        condition = (
            f"({issued} ≤ {observed} ∧ max {observed} {valid} ≤ 10 ∧ 10 < min {until} {expires})"
        )
        yield "grant-" + str(until), "decide " + condition, actual.authority == e.Authority.GRANTED


def local_vectors():
    from pressure import local_vectors as reader_vectors
    from history_check import local_vectors as history_vectors
    from reentry_check import local_vectors as successor_vectors
    from autonomy_check import local_vectors as autonomy_vectors

    yield from history_vectors()
    yield from successor_vectors()
    yield from autonomy_vectors()
    yield from reader_vectors()
    for l, s, a in product(list(e.Lifecycle), list(e.Status), [None, *e.Executor]):
        args = " ".join(
            map(flag, (l == e.Lifecycle.ACTIVE, s == e.Status.ACTIVE, a == e.Executor.AGENT))
        )
        yield "agent-pool", "Assurance.hr " + args, d.hr_agent(l, s, a)
    yield from reviewed_vectors()
    yield from layout_vectors()
    yield from recovery_rights()
    yield from observation_rights()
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


def reviewed_vectors():
    from continuity.test_decisions import AccountTests, CaseTests
    from continuity.test_engine import Fixture, ROOT, OTHER, install
    from continuity.engine import Engine

    c = CaseTests()
    c.setUp()
    modes = list(product((False, True), repeat=4))
    for managed, review, binding, accepted in modes:
        for linked in (False, True, None):
            for closed, present, actions in (
                (False, False, True),
                (True, True, False),
                (True, True, True),
                (False, True, True),
            ):
                current = replace(
                    c.case if closed else c.open,
                    managed=managed,
                    review_effect=review,
                    policy_digest=ref("policy", 1) if managed else None,
                    linked=linked,
                    binding=ref("bind", 1) if binding else None,
                    linked_acceptance=accepted,
                    actions=c.open.actions if actions else (),
                    resolution=c.marker if present else None,
                    birth=e.Birth.MANAGED if managed else e.Birth.LEGACY,
                    escalation_guard=True,
                )
                result = c.decide(current)
                l = "none" if linked is None else "some " + flag(linked)
                bits = ",".join(map(flag, (binding, accepted, closed, present, actions)))
                row = f"⟨{flag(managed)},{flag(review)},{l},{bits}⟩"
                yield "owner-path", f"Coherence.ownerGate {row}", bool(result.owner_actions)
                yield "consumed", f"Coherence.resumeGate {row}", result.resume
    for flags in product((True, False), repeat=6):
        cfg, stored, triggered, executed, business, source = flags
        actual = d.Versions(cfg, cfg, cfg, cfg, stored, triggered, executed, business, source, True)
        yield "runtime", "CommitBoundary.ready " + " ".join(map(flag, flags)), actual.ok
    a = AccountTests()
    a.setUp()
    for t in (8, 9, 10):
        for name in ("effects", "receipts", "reads"):
            (proof,) = getattr(a.item, name)
            new = a.proof(proof.source, proof.fact, observed=t)
            result = a.report(replace(a.item, **{name: (new,)}), a.other)
            yield "cutoff", f"CommitBoundary.spans [9,{t}] 9", result.unattended is True
    for state in (e.Outcome.ABSENT, e.Outcome.UNKNOWN, e.Outcome.DENIED):
        second = a.proof(S.PLATFORM, replace(a.effect, outcome=state))
        answer = a.report(a.item, replace(a.other, effects=(second,)))
        yield (
            "misplaced",
            f"Coherence.uniqueApplied 1 1 [⟨1,1,1,.applied⟩,⟨2,1,1,.{state.name.lower()}⟩]",
            answer.clear,
        )
    for phase, now in product(("RESERVE", "STAGE", "SWITCH", "ACCEPT"), (10, 11, 12)):
        with scratch() as tmp:
            plan = install(tmp)
            host = Fixture(plan)
            require(Engine(plan, host).enroll().status == "ENROLLED", "not enrolled")
            host.grant = replace(host.grant, first=False)
            host.facts[ROOT.key] = replace(host.facts[ROOT.key], expires=11)

            def delay(point, host=host, phase=phase, now=now):
                if point == phase + ":before":
                    host.grant = replace(host.grant, now=now)

            report = Engine(plan, host, checkpoint=delay).step()
            yield (
                "last-window",
                f"CommitBoundary.usable [⟨10,11⟩,⟨10,80⟩] 1 1 {now}",
                report.status == "REPAIRED",
            )
    with scratch() as tmp:
        plan = install(tmp, roots=(ROOT, OTHER))
        host = Fixture(plan)
        require(Engine(plan, host).enroll().status == "ENROLLED", "not enrolled")
        host.grant = replace(host.grant, first=False)

        def changing(root):
            fact = host.facts[root.key]
            if root == ROOT:
                host.facts[root.key] = replace(fact, version=fact.version + 1)
            return fact

        host.observe = changing
        a1 = Engine(plan, host).step()
        a2 = Engine(plan, host).step()
        yield (
            "fairness",
            "(Progress.tryReserve 2 ⟨0,0,none⟩ true false).cursor == 1",
            (
                a1.status == "BLOCKED"
                and a1.remaining == ROOT.budget
                and a2.status == "REPAIRED"
                and a2.root == OTHER.key
            ),
        )


def recovery_rights():
    from continuity.engine import Engine
    from continuity.test_engine import Fixture, install, raw

    for phase, name, n in (
        ("SWITCH", "switched", 4),
        ("REJECT", "rejected", 2),
        ("ROLLBACK", "rolledBack", 1),
    ):
        with scratch() as tmp:
            plan = install(tmp)
            host = Fixture(plan)
            require(Engine(plan, host).enroll().status == "ENROLLED", "missing enrollment")
            host.grant = replace(host.grant, first=False)
            host.reject.add("POST")

            def cut(label, phase=phase):
                if label == phase + ":seal":
                    raise RuntimeError("simulated process loss")

            first = Engine(plan, host, checkpoint=cut).step()
            require(first.status == "UNKNOWN", "missed interruption")
            host.denied.add("WRITE")
            outcomes = [Engine(plan, host).step().status for _ in range(n if name == "switched" else 1)]
            state, _ = raw(plan)
            if name == "switched":
                require(
                    outcomes == ["DENIED"] * n
                    and state["generation"] == 1
                    and state["pending"]["phase"] == "SWITCH",
                    "unauthorized recheck",
                )
            else:
                require(
                    outcomes == ["RESTORED"] and state["pending"] is None and state["generation"] == 2,
                    "lost recovery authority",
                )
            yield (
                "restore-right",
                f"decide (Origin.steps false true .{name} {n} = .restored)",
                (outcomes[-1] == "RESTORED"),
            )


def origin_vectors(batch):
    from copy import deepcopy
    from origin_checks import rejects, substitutions
    from partition import ABSENT, partitions
    from readback import check_trace
    from receivers import compare_delivery

    groups = partitions(batch["opened"], batch["scenario"])
    inventory = batch["inventory"]
    mat = batch["material"]
    lost = batch["scenario"] in ABSENT
    pattern = "[false,false,true,false]" if lost else "[false,false,true,true]"
    yield "approved-reads", f"Origin.approvedReads {pattern} == {mat['reads']}", mat["deniedReads"] == 0
    for i, group in enumerate(groups):
        delivered = not rejects(lambda group=group: compare_delivery(mat, group, inventory, lost))
        source = "⟨1,1,1,1,1,7⟩" if group is groups[-1] else "⟨2,2,1,1,1,7⟩"
        yield "origin", f"Origin.received {source} 8 ⟨⟨1,1,1,1,1,7⟩,8,true,true,true⟩", delivered
        if lost:
            continue
        original = batch["recovery" if i == 0 else "secondary"]
        post = original["audit"][-1]
        for field, val in [(None, None), *substitutions(post)]:
            copy = deepcopy(original)
            item = copy["audit"][-1]
            if field is not None:
                item[field] = val
            accepted = not rejects(
                lambda copy=copy, group=group: check_trace(
                    copy, inventory, batch["compatibility"], batch, group
                )
            )
            expected = "⟨1,2,3,4,3⟩"
            slot = "⟨" + ",".join(
                str(k if item[field_name] == post[field_name] else 9)
                for k, field_name in enumerate(("root", "checkpoint", "intent", "target"), 1)
            )
            slot += "," + str(item["event"][2]) + "⟩"
            provenance = all(
                item[k] == post[k]
                for k in (
                    "ledger",
                    "scope",
                    "checker",
                    "material",
                    "exchange",
                    "coordinate",
                    "predecessor",
                    "epoch",
                )
            )
            switches = ",".join(flag(item[k]) for k in ("allowed", "compatible", "grants"))
            case = f"⟨{slot},{switches},{item['high']},{item['receivers']},{flag(provenance)}⟩"
            yield "original-post", f"Origin.verified {expected} {case} {post['old']}", accepted


def observation_rights():
    from provider import Effects
    from contextlib import closing
    import sqlite3

    ctx = test_context()
    key = e.Operation(*(ref("op", i) for i in range(6)))
    root = ref("root", "provider")
    p = e.Promise(
        root, ref("goal", 1), ref("item", 1), ref("v", 1), (ref("out", 1),), operations=(key,)
    )
    cohort = e.Roster(ref("cutoff", 1), ref("v", 1), (p,))
    for read, write, applied in product((True, False), repeat=3):
        with scratch() as tmp:
            lab = Effects(tmp, ctx, cohort, fixture_grants=True)
            if applied:
                require(lab.apply_once(p), "no first effect")
            with closing(sqlite3.connect(lab.path)) as db, db:
                if not read:
                    db.execute("DELETE FROM readers")
                if not write:
                    db.execute("UPDATE grants SET expires=?", (ctx.now,))
            before = len(lab.probed)
            report, _ = lab.read(p)
            require(
                len(lab.probed) == before + int(read)
                and (report.effect == e.Outcome.UNKNOWN) == (not read),
                "lookup before authorization",
            )
            condition = f"{flag(read)} {flag(write)} {flag(applied)}"
            yield "write-grant", "Dispatch.permitted " + condition, report.native_check
            yield "write-once", "Dispatch.permitted " + condition, lab.apply_once(p)
            yield (
                "observe-first",
                f"Dispatch.visible {flag(read)} {flag(applied)} == some true",
                (report.effect == e.Outcome.APPLIED),
            )
            require(not lab.apply_once(p), "repeated effect")


def dispatch_vectors(batch, inventory):
    from dispatch import FAIL, LOST, arrived, proof_of_test, valid_run
    from native.canary import verify_canary
    from dispatch import operation
    from partition import partitions

    job = batch["schedule"]
    name = batch["scenario"]
    if job["phase"] == "withheld":
        require(batch["trial"] is None and batch["opened"][0] == batch["after"][0], "unearned delivery")
        return
    group = partitions(batch["opened"], name)[0]
    call = batch["planned"]
    public = batch["public"]
    trial = verify_canary(batch["trial"], operation(group, inventory, call, public))
    receipt = proof_of_test(batch, inventory)
    valid = valid_run(job, call, receipt, name)
    observed = arrived(call, receipt, job)
    require(valid == observed == (batch["after"][0]["node"] == "done"), "out-of-order resolution")
    require(
        trial["root"] not in {r["root"] for r in batch["opened"]}, "test instance in original roster"
    )
    point = {FAIL: "beforeStore", LOST: "afterStore"}.get(name, "afterAck")
    yield "ack", f"Dispatch.ack .{point}", job["deliveryStatus"] == "delivered"
    yield "inbox", f"Dispatch.stored .{point}", observed
    yield (
        "notify-count",
        f"decide ((if Dispatch.stored .{point} then 1 else 0) = {job['deliveries']})",
        True,
    )
    yield (
        "original-gate",
        (
            "Dispatch.canClose ⟨1,2,3,4⟩ "
            f"⟨⟨1,2,3,4⟩,{trial['graph_version']},{trial['instances']},"
            f"{flag(e.is_ref(job['durable']['artifactSha256']))},{flag(job['state'] == 'succeeded')},"
            f"{flag(observed)}⟩"
        ),
        batch["after"][0]["origin_submissions"] == 1,
    )
    yield (
        "non-business",
        (f"Dispatch.due ⟨{trial['queued']},{trial['attempted']},{trial['delivered']},false⟩ true"),
        trial["business_due"] != 0,
    )


def layout_vectors():
    from readback import site_layout

    for count, actual, common, pair, extra in product(range(3), range(3), (False, True),
                                                      (False, True), (0, 1)):
        names = {f"site-{i}" for i in range(actual)} | {"lab-provider.sqlite3"}
        if common:
            names.add("scheduler")
        if pair:
            names.add("publication.json")
        if extra:
            names.add("publication.bak")
        yield (
            "layout",
            f"Observation.layout {count} {actual} {flag(common)} {flag(pair)} {extra}",
            site_layout(names, count),
        )


def boundary_vectors(raw):
    from pressure import native_vectors as reader_vectors
    from schedules import TEST_CREATED_MS, TEST_SLOT_MS
    from sources import PINS

    observed = json.loads(raw)
    require(encode(observed) + b"\n" == raw and set(observed["clock"]) == set(PINS), "missing controls")
    yield from reader_vectors(observed["pressure"])
    for key, rec in observed["clock"].items():
        edits = rec["clock"]
        late = rec["late"]
        lock = rec["lock"]
        slot = rec["slot"]
        require(
            rec["commit"] == PINS[key][1] and slot == TEST_SLOT_MS == late["projected"]
            and edits == [TEST_CREATED_MS + i * 1000 for i in range(4)]
            and late == dict(elapsedCalendarMs=20524, occurrences=0, projected=slot, shifted=slot + 86_400_000)
            and lock["timeoutMs"] == 100 and lock["preserved"] is True and lock["observedMs"] >= 100,
            "incomplete slot or lock controls",
        )
        for t in edits:
            yield "slot", f"Observation.inWindow {edits[0]} {slot} {t}", True
        wrong = edits[0] + late["elapsedCalendarMs"]
        yield "slot", f"Observation.inWindow {edits[0]} {slot} {wrong}", late["shifted"] == slot
        yield "clock", f"Observation.expired 0 {lock['observedMs']} 100", lock["preserved"]
    g = observed["guard"]
    require(
        g["holder_exit"] == -9 and g["fork_writers"] == 0 and g["unrelated_fixture_live"] is True
        and g["postmaster_exits"] == g["removed"] == 2 and g["build_interruption"] == "removed"
        and g["timeout"] == g["remaining_directory"] == "UNKNOWN",
        "ambiguous guard evidence",
    )
    yield "lifetime", f"Observation.cleaned true {g['fork_writers']} true true true", g["removed"] == 2
    yield "lifetime", "Observation.cleaned true 0 true true false", g["remaining_directory"] == "removed"
    yield "lifetime", "Observation.cleaned true 0 false true true", g["timeout"] == "removed"


def publication_vectors(folder, batch, witness, inventory):
    from copy import deepcopy
    from evaluation import check_publication
    from origin_checks import rejects
    from publication_check import read_publication

    name = batch["scenario"]
    other = "upstream" if name == "installed" else "installed"
    opposite = json.loads((folder / (other + ".json")).read_bytes())["release"]
    here = folder / ("local-" + name)
    require(
        rejects(lambda: read_publication(folder / ("local-" + other), batch)),
        "crossed native SQL pair",
    )
    version = batch["release"]
    rows = batch["opened"]

    def vector(report):
        # For equality only, assign a class to each typed, canonical projection.
        # encode() in the implementation is checked against the alternate
        # representation here. No injectivity property of SHA-256 is required.
        def key(v):
            return json.dumps(v, ensure_ascii=False, sort_keys=True, indent=2, allow_nan=False)

        values = [key(witness["projection"]), key(report)]
        code = values.index(values[1])
        accepted = not rejects(lambda: check_publication(report, rows, inventory, witness))
        return "publication", f"Observation.confirm (some (0 : Nat)) {code}", accepted

    yield vector(version)
    yield vector(opposite)
    if version is None:
        return
    for field in version:
        for alternative in ("", opposite.get(field)):
            yield vector({**version, field: alternative})
    for tamper in ("missing", "code"):
        changed = deepcopy(batch)
        (mutation,) = (r for r in changed["build"]["processes"] if r["phase"] == "upgrade")
        refused = mutation["rejected_updates"]
        if tamper == "missing":
            refused.pop()
        else:
            refused[-1] = "00000"
        require(rejects(lambda changed=changed: read_publication(here, changed)), "missing immutability check")


def timing_vectors(folder, batch):
    from copy import deepcopy
    from origin_checks import rejects
    from schedules import _execution

    schedule = batch["schedule"]
    if schedule["phase"] == "withheld":
        return
    root = folder / ("local-" + batch["scenario"]) / "scheduler"
    original = json.loads((root / "jobs.json").read_bytes())
    logged = [json.loads(line) for line in (root / "runs.jsonl").read_bytes().splitlines()]
    actions = [e for e in logged if e["action"] != "self_service_mutation"]
    call = batch["planned"]
    tick = call["slot"] + 1200
    # Independent C-025 default with no override. Try drifting both clocks
    # together as well as changing each clock or history entry in isolation.
    for change in ("none", "schema", "deadline", "reservation", "paired", "slot", 0, 1, 2):
        doc, events = deepcopy((original, actions))
        (record,) = doc["occurrences"]
        (reservation,) = (e for e in events if e["action"] == "occurrence_reserved")
        if change == "schema":
            record["recordSchemaVersion"] = 2
        if change in ("deadline", "paired", "slot"):
            record["executionDeadlineAtMs"] += -1200 if change == "slot" else 1
        if change in ("reservation", "paired", "slot"):
            reservation["executionDeadlineAtMs"] += -1200 if change == "slot" else 1
        if type(change) is int:
            record["history"][change]["at"] += 1
        history = ",".join(str(item["at"]) for item in record["history"])
        expr = (
            f"Timing.valid {tick} 3600000 ⟨{record['recordSchemaVersion']},"
            f"{record['executionDeadlineAtMs']},{reservation['executionDeadlineAtMs']},[{history}]⟩"
        )
        accepted = not rejects(
            lambda doc=doc, events=events: _execution(doc, events, call, schedule["deliveryStatus"])
        )
        require(accepted == (change == "none"), "native clock mutation did not discriminate")
        yield "timing", expr, accepted


def native_vectors(folder):
    from evaluation import audit
    from history_check import native_vectors as history_vectors
    from lineup_check import native_vectors as lineup_vectors
    from reentry_check import native_vectors as successor_vectors
    from autonomy_check import native_vectors as identity_vectors
    from native.history import native_identities
    from native.reentry import reentry_identities
    from exercise import measured
    from dispatch import read_actual
    from origin_checks import probe
    from publication_check import read_publication
    from readback import read_sites, read_provider
    from registry import registry
    import archive

    pins = json.loads((folder / "inputs.json").read_bytes())
    now = measured()
    require(pins["files"] == now["files"] and pins["python"] == now["python"], "input file drift")
    inventory = registry()
    diff = archive.run()
    report = json.loads((folder / "run.json").read_bytes())
    require(
        report["full"]
        and report["inputs"] == sha(encode(pins))
        and set(report["runs"])
        == {
            "installed",
            "upstream",
            "held",
            "partial",
            "split",
            "split-no-read",
            "split-held",
            "past",
            "past-held",
            "fail-before",
            "lost-ack",
        },
        "a complete run is required",
    )
    boundary = (folder / "boundary.json").read_bytes()
    require(sha(boundary) == report["boundary"], "boundary probe changed")
    yield from boundary_vectors(boundary)
    successor = (folder / "reentry.json").read_bytes()
    require(sha(successor) == report["reentry"], "changed mixed-cohort control")
    mixed = json.loads(successor)
    yield from successor_vectors(mixed)
    yield from identity_vectors(reentry_identities(mixed))
    for name, entry in report["runs"].items():
        raw = (folder / (name + ".json")).read_bytes()
        require(entry["run"]["artifactSha256"] == sha(raw), "mismatched worker capture")
        run = json.loads(raw)
        witness = read_publication(folder / ("local-" + name), run)
        require(
            run["scenario"] == name
            and encode(run) + b"\n" == raw
            and (folder / (name + "-checked.json")).read_bytes() == encode(entry) + b"\n"
            and entry["run"]["stores"] == read_sites(folder / ("local-" + name), run, inventory, diff)
            and encode(entry["run"]["publication"]) == encode(witness)
            and entry["run"]["originChecks"] == probe(run, inventory, diff, witness)
            and entry["run"]["scheduler"] == read_actual(folder / ("local-" + name), run, inventory)
            and entry["run"]["provider"] == read_provider(folder / ("local-" + name), run, inventory)
            and encode(entry["result"]) == encode(audit(run, inventory, diff, entry["run"])),
            "independent post-run validation failed",
        )
        yield from publication_vectors(folder, run, witness, inventory)
        yield from timing_vectors(folder, run)
        yield from history_vectors(run)
        yield from lineup_vectors(run)
        yield from identity_vectors(native_identities(run))
        yield from origin_vectors(run)
        yield from dispatch_vectors(run, inventory)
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
            yield (
                "noLoss",
                f"({expected} == {s['main']['high']})",
                s["main"]["high"] == s["old"]["high"],
            )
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
        for check in [c for r in (run["recovery"], run["secondary"]) if r for c in r["audit"]]:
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
