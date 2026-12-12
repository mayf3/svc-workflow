"""Independent checks on original laboratory records. One decision per enrolled root."""

from __future__ import annotations

from dataclasses import asdict, replace
from types import SimpleNamespace

from attest import COMMIT, TESTS, snapshot
from bindings import (
    S,
    assistance,
    bind,
    birth_and_actions,
    collected,
    context,
    d,
    e,
    manifest_reads,
    manifests,
    native_run,
    ref,
)
from contract import SOURCE, outcome, promise_set, signed_step, verify_source
from mission import SCENARIOS
from dispatch import FAIL, proof_of_test, valid_run
from partition import PAST, ABSENT, NO_PLATFORM, SPLIT, partitions, publication, repair_cut, check_isolation
from native import PLANS
from publication_check import match
from recovery import catalog, optimize
from readback import check_trace, local_proof
from receivers import compare_delivery
from sources import HEAD_SVC, PINS, encode, require, scratch, sha


def check_start(batch, inventory):
    from native.history import verify_history

    historical = batch["scenario"] in PAST
    require(verify_history(batch) is historical, "wrong historical cohort")
    rows = batch["opened"]
    with scratch() as tmp:
        require(snapshot(tmp) == batch["source"]["source"], "independent Git comparison failed")
    expected = verify_source(rows[0], batch["source"])
    require(
        batch["source"]["tests"] == TESTS
        and batch["source"]["suite"].endswith("OK\n")
        and batch["inventory"] == inventory
        and batch["build"]["svc"] == HEAD_SVC
        and batch["modules"]["head"] == PINS[SCENARIOS[batch["scenario"]]][1],
        "test or input drift",
    )
    require(
        len(rows) == len(batch["after"]) == len(batch["calls"]) == 4
        and len({row["root"] for row in rows}) == len({row["case"] for row in rows}) == 4,
        "cohort drift",
    )
    require(
        rows[2]["definition_version"] == rows[3]["definition_version"]
        and rows[2]["platform"] != rows[3]["platform"]
        and all(row["owner"] == row["assignee"] == row["requester"] for row in rows[2:]),
        "not the same-Owner control",
    )
    for i, row in enumerate(rows):
        birth = "unproven" if historical else "legacy"
        for state in (row, batch["after"][i], batch["resolved"].get(str(i), row)):
            require(state["birth"] == birth, "birth changed within a case")
            birth_and_actions(state)
        family, version, path, cut = PLANS[i]
        require(
            row["status"] == "OWNER_PENDING"
            and not row["managed"]
            and row["family"] == family
            and row["graph_version"] == version
            and row["node"] == path[cut]
            and row["goal"] == path[-1]
            and row["source_binding"] == (expected if i == 0 else None)
            and row["blocked_error"] == "assistance_open"
            and row["owner_resolve"]
            and row["version"] == row["baseline"] + 1
            and row["visit"] == row["current_visit"]
            and not row["original_due"]
            and not row["approvals"]
            and not row["children"]
            and not row["sent"]
            and not row["intakes"],
            "incorrect starting assistance",
        )
    return rows


def check_configuration(batch, rows, inventory, diff, witness):
    report = batch["recovery"]
    schedule = batch["schedule"]
    version = batch["release"]
    require(batch["compatibility"] == diff, "unrepeatable native reader comparison")
    name = batch["scenario"]
    check_isolation(batch)
    check_publication(version, rows, inventory, witness)
    require(
        batch["admission"]["repairGrant"] == (name not in ABSENT)
        and batch["admission"]["releaseCheckGrant"] == (name not in (*ABSENT, "split-no-read")),
        "test authority mismatch",
    )
    if name in ABSENT:
        require(
            (version is not None) == (name in SPLIT)
            and report is None
            and batch["secondary"] is None
            and batch["public"] is None
            and schedule == dict(phase="withheld", oldRevision=1, count=0),
            "work without admission",
        )
        return
    groups = partitions(rows, name)
    check_recovery(report, inventory, diff, batch, groups[0])
    if name in SPLIT:
        check_recovery(batch["secondary"], inventory, diff, batch, groups[1])
        require(
            set(x["intent"] for x in report["audit"]).isdisjoint(
                x["intent"] for x in batch["secondary"]["audit"]
            ),
            "shared intent",
        )
    else:
        require(batch["secondary"] is None, "unexpected enrollment")
    public = publication(
        inventory,
        lambda: version,
        rows[0],
        batch["planned"],
        read_authority=batch["admission"]["releaseCheckGrant"],
    )
    require(public == batch["public"], "unsupported release attestation")
    if not public:
        require(
            name == "split-no-read" and schedule == dict(phase="withheld", oldRevision=1, count=0),
            "unexpected scheduler activity",
        )
        return
    check_schedule(batch, schedule, inventory)


def check_recovery(report, inventory, diff, batch, group):
    before, choices = catalog(inventory)
    active = choices[-1]
    require(
        list(active.hashes) == report["post"]
        and list(before.hashes) == report["pre"]
        and active.key == report["active"]
        and (report["generation"], report["spent"], report["initialOptions"], report["nextOptions"])
        == (3, 3, 3, 1)
        and optimize(active.optimizer, choices, diff["scenarios"][0]) == (active,),
        "incomplete four-slot change",
    )

    def skipped(generation):
        return [["BLOCKED", "NOT_ELIGIBLE", generation, 3] for _ in group[1:]]

    events = [
        ["RESERVE:prepare", "HOLD", 0, 2],
        ["REJECTED", "PRE_FAILED", 0, 2],
        *skipped(0),
        ["SWITCH:seal", "HOLD", 1, 1],
        ["ROLLBACK:commit", "HOLD", 2, 1],
        ["RESTORED", "RESTORED", 2, 1],
        *skipped(2),
        ["ACCEPT:seal", "REPAIRED", 3, 0],
    ]
    require(
        encode(events) == encode(report["events"])
        and encode(report["workerExit"]) == encode([-9 if ":" in event[0] else 0 for event in events]),
        "wrong interruption order, balance or rollback",
    )
    check_trace(report, inventory, diff, batch, group)


def check_publication(version, rows, inventory, witness):
    require(match(version, witness), "detached publication projection")
    if version is None:
        return
    active = catalog(inventory)[1][-1]
    original = rows[1]
    import json

    require(
        all(version[k] == original[k] for k in ("domain", "root", "owner", "definition"))
        and version["original_definition_version"] == original["definition_version"]
        and version["definition_version"] != original["definition_version"]
        and version["original_graph_version"] == 9
        and version["graph_version"] == 10
        and version["definition_sha256"] == json.loads(active.workflow)["definition"]
        and version["status"] == "PUBLISHED"
        and version["immutable"]
        and version["instances"] == 4
        and version["new_instances"] == 0
        and version["publish_command"],
        "failed version and population check",
    )


def check_schedule(batch, schedule, inventory):
    receipt = proof_of_test(batch, inventory)
    delivery = valid_run(schedule, batch["planned"], receipt, batch["scenario"])
    require(
        schedule["commit"] == batch["modules"]["head"] and delivery == (batch["scenario"] != FAIL),
        "no bound natural scheduler receipt",
    )
    return delivery


def check_native(batch, ctx, i):
    initial = batch["opened"][i]
    final = batch["after"][i]
    history = batch["calls"][i]
    require(
        len(history) >= 3 and [h["phase"] for h in history[:2]] == ["planned", "open"],
        "no pre-delivery history",
    )
    (identity,) = history[0]["sends"]
    core = SimpleNamespace(originals={i: identity}, calls=batch["calls"])
    records = [x for x in batch["decisions"] if x["slot"] == i]
    closed = final["status"] == "RESOLVED"
    phases = ["planned", "open"]
    if i >= 2 and batch["scenario"] in NO_PLATFORM:
        phases.append("pressure")
    phases.append("inspect")
    if closed:
        phases += ["inspect", "rejoin", "left"]
    require([h["phase"] for h in history] == phases, "unknown external step")
    reads = history[1:-2] if closed else history[1:]
    for fact, receipt in zip(reads, records, strict=True):
        current = batch["resolved"][str(i)] if closed and fact is reads[-1] else initial
        observed = assistance(ctx, current, core, fact)
        require(
            encode(receipt)
            == encode(
                dict(
                    slot=i,
                    case=initial["case"],
                    phase=fact["phase"],
                    result=asdict(observed),
                    state=sha(encode(fact)),
                    version=current["version"],
                )
            )
            and observed.open == (current == initial)
            and observed.resume == (current != initial)
            and not fact["sends"]
            and observed.intake is None,
            "assistance mismatch",
        )
    if not closed:
        require(
            initial == final
            and str(i) not in batch["requests"]
            and batch["verified"][f"{i}-resolve"] is None,
            "unsettled original changed",
        )
        if i >= 2:
            require(
                reads[-1]["primary"] == "evicted" and reads[-1]["alternate"] == "never_existed",
                "missing retention failure",
            )
        return False
    joined, left = history[-2:]
    request = batch["requests"][str(i)]
    (new,) = joined["sends"]
    bridge = batch["resolved"][str(i)]
    require(
        joined["generation"] == left["generation"] == 2
        and request["visit"] == initial["visit"]
        and request["root"] == initial["root"]
        and request["actualBaseline"] == bridge["version"]
        and joined["reads"] == [initial["baseline"]]
        and joined["admissions"] == ["admitted"]
        and joined["consumed"] == left["consumed"] == [initial["case"]]
        and new["request"] == request["request"]
        and new["baseline"] == bridge["version"]
        and new["request"] != identity["request"]
        and left["state"] == "SETTLED"
        and left["judgment"] == "business_commitment_observed"
        and not left["sends"],
        "unjoined or repeated execution",
    )
    return True


def inspect_edges(batch, i, p):
    before = batch["opened"][i]
    current = batch["resolved"][str(i)]
    after = batch["after"][i]
    _, _, path, cut = PLANS[i]
    for name in (
        "domain",
        "root",
        "owner",
        "case",
        "intent",
        "baseline",
        "visit",
        "request",
        "definition",
        "definition_version",
        "graph_version",
        "assignee",
        "delivery_sha256",
    ):
        require(before[name] == current[name] == after[name], "replaced original binding")
    require(
        current["resolution"] == after["resolution"]
        and current["version"] == before["version"] + 1
        and current["submissions"] == after["submissions"][:cut] == before["submissions"]
        and after["origin_submissions"] == 1
        and after["node"] == after["goal"] == path[-1]
        and after["terminal"] == (i != 1)
        and not after["sent"]
        and not after["original_active"]
        and not after["owner_resolve"]
        and not after["original_due"],
        "missing original delivery",
    )
    if i == 0:
        basis = [
            batch["recovery"]["active"],
            sha(encode(batch["recovery"]["audit"][-1])),
            sha(encode(batch["public"])),
            sha(encode(batch["planned"])),
            sha(encode(batch["schedule"])),
            sha(encode(batch["source"])),
            sha(encode(batch["inventory"])),
        ]
    elif i == 1:
        basis = [sha(encode(batch["material"]))]
    else:
        basis = [ref("operation", p.root, p.operations[0]), e.Outcome.ABSENT.value]
    auth = signed_step(before, before, "resolve", basis)
    require(
        current["resolution"]["test_receipt"] == auth
        and batch["verified"][f"{i}-resolve"] == dict(basis=basis, digest=auth),
        "unbound remedy",
    )
    if i >= 2:
        basis = [basis[0], e.Outcome.APPLIED.value]
    basis = basis + [sha(encode(batch["requests"][str(i)]))]
    delivery = signed_step(before, current, "advance", basis)
    require(batch["verified"][f"{i}-advance"] == dict(basis=basis, digest=delivery), "wrong receipt")
    tail = after["submissions"][cut:]
    require(
        len(tail) == len(path) - cut - 1 and after["version"] == current["version"] + len(tail),
        "extra or missing business transition",
    )
    visit = before["visit"]
    for n, edge in enumerate(tail):
        require(
            (edge["source"], edge["target"]) == path[cut + n : cut + n + 2]
            and edge["source_visit"] == visit
            and edge["sequence"] == current["version"] + 1 + n
            and edge["source_binding"] == before["source_binding"]
            and edge["test_receipt"] == delivery,
            "misjoined business receipt",
        )
        visit = edge["target_visit"]
    require(visit == after["current_visit"], "lost last visit")
    return sha(encode(tail))


def version_proofs(ctx, p, batch, inventory):
    root = p.root
    plan = p.versions
    group = partitions(batch["opened"], batch["scenario"])[0]
    require(
        ctx.scope == context(group).scope and root == batch["recovery"]["audit"][-1]["root"],
        "wrong recovery scope",
    )
    check_recovery(batch["recovery"], inventory, batch["compatibility"], batch, group)
    local = batch["recovery"]["audit"][-1]
    job = batch["schedule"]
    actual = native_run(job["call"])
    source = batch["source"]
    published = batch["public"]
    execution = sha(encode(job))
    confirmed = check_schedule(batch, job, inventory)
    require(
        confirmed
        and batch["after"][0]["node"] == batch["opened"][0]["goal"]
        and batch["after"][0]["origin_submissions"] == 1,
        "disconnected from original repair",
    )
    target = e.Target(manifests(inventory)[1], *batch["recovery"]["post"][1:])
    readings = manifest_reads(ctx, root, inventory)
    ev = d.VersionEvidence(
        readings[1],
        bind(
            ctx,
            S.CHECKER,
            root,
            e.Configuration(
                target,
                local_proof(local),
                published["immutable"],
                batch["recovery"]["nextOptions"] == 1,
            ),
        ),
        bind(
            ctx,
            S.SCHEDULER,
            root,
            e.Schedule(
                target, (actual,), job["revisions"][-1] == actual.revision, job["phase"] == "complete"
            ),
        ),
        bind(
            ctx, S.RUNNER, root, e.RunExecution(actual, target, execution, job["state"] == "succeeded")
        ),
        bind(
            ctx,
            S.BUSINESS,
            root,
            e.RunBusiness(
                actual,
                target,
                plan.task,
                execution,
                outcome(repair_cut(batch["after"], batch["scenario"])),
                confirmed,
            ),
        ),
        (
            bind(
                ctx,
                S.REPOSITORY,
                root,
                e.SourceResult(
                    SOURCE,
                    SOURCE.required_result,
                    source["sourceReceipt"],
                    source["source"]["commit"] == COMMIT,
                ),
            ),
        ),
        (
            bind(
                ctx,
                S.CI,
                root,
                e.Tests(SOURCE, source["source"]["commit"], sha(encode(source)), source["exit"] == 0),
            ),
        ),
    )
    require(d.versions(ctx, root, plan, ev).ok, "runtime and business did not join")
    return dict(reads=readings, versions=ev)


def check_provider(batch, ctx, roster):
    granted = batch["scenario"] not in NO_PLATFORM
    expected = {}
    grants = {}
    for i, p in enumerate(roster.promises[-2:], 2):
        (k,) = p.operations
        handle = ref("operation", p.root, k)
        if granted:
            grants[handle] = [ctx.scope.principal, ctx.scope.epoch, ctx.now - 1, ctx.now + 50]
            expected[handle] = ref("lab-commit", handle)
            first, second = batch["effects"][str(i)]
            require(
                first["native_check"]
                and first["authority"] == "GRANTED"
                and first["effect"] == "ABSENT"
                and not second["native_check"]
                and second["effect"] == "APPLIED",
                "operation was not exactly once",
            )
        else:
            require(str(i) not in batch["effects"], "unauthorized effect")
    require(
        batch["admission"]["initialGrants"] == sorted([k, *v, None] for k, v in grants.items())
        and batch["provider"] == sorted([k, *v, expected[k]] for k, v in grants.items()),
        "provider key or effect drift",
    )
    return expected


def account_items(ctx, roster, batch, inventory, group):
    if group[-1]["slot"] == 3:
        goods = batch["material"]
        compare_delivery(goods, group, inventory, batch["scenario"] in ABSENT)
    effects = check_provider(batch, ctx, roster) if group[-1]["slot"] == 3 else {}
    items = []
    for member, p in zip(group, roster.promises, strict=True):
        i = member["slot"]
        if not check_native(batch, ctx, i):
            items.append(d.Item(p.root))
            continue
        receipt = inspect_edges(batch, i, p)
        if i == 0:
            proof = version_proofs(ctx, p, batch, inventory)
        elif i == 1:
            proof = dict(receipts=collected(ctx, p, goods))
        else:
            (k,) = p.operations
            receipt_id = effects[ref("operation", p.root, k)]
            effect = e.Effect(k, e.Outcome.APPLIED, receipt_id)
            proof = dict(effects=(bind(ctx, S.PLATFORM, p.root, effect),))
        # Acceptance comes after SQL / Svc, Core and provider readbacks.
        # The immutable article contract stops at approval, not publication.
        accepted = bind(ctx, S.ACCEPTANCE, p.root, e.Acceptance(p, p.outputs, receipt, True))
        settled = bind(
            ctx,
            S.SETTLEMENT,
            p.root,
            e.Settlement(
                p, True, True, (), sha(encode([batch["calls"][i][-1], batch["after"][i]["resolution"]]))
            ),
        )
        items.append(d.Item(p.root, accepted, settled, **proof))
    return tuple(items)


def counterchecks(ctx, roster, items, member, trace):
    def classify(entries=items, intervention=trace):
        return d.account(ctx, roster, member, entries, intervention)

    batch = ref("roster", roster)
    require(classify(intervention=None).unattended is None, "missing trace accepted")
    early = ctx.bind(S.INTERVENTION, batch, e.Intervention(roster, True, ()), ctx.now - 1, ctx.now + 1)
    require(classify(intervention=early).unattended is None, "early trace accepted")
    who = items[0].root
    helped = bind(ctx, S.INTERVENTION, batch, e.Intervention(roster, True, (who,)))
    result = classify(intervention=helped)
    require(
        result.clear and result.unattended is False and result.assisted == (who,), "assistance erased"
    )
    require(classify(items[1:]).remaining == 1, "denominator shrank")
    a, b, c, last = items
    checks = {}

    def minus(name, index, adjusted):
        group = items[:index] + (adjusted,) + items[index + 1 :]
        answer = classify(group)
        require(
            answer.accepted == 3 and not answer.clear and not answer.unattended,
            "lost one proof without reopening item",
        )
        checks[name] = answer.rows[index].gaps

    minus("receiver", 1, replace(b, receipts=b.receipts[:1]))
    minus("foreignEffect", 2, replace(c, effects=last.effects))
    minus("noBusiness", 0, replace(a, versions=replace(a.versions, business=None)))
    minus("noTests", 0, replace(a, versions=replace(a.versions, tests=())))
    minus("wrongRoot", 3, replace(last, acceptance=c.acceptance))
    minus("noSettlement", 2, replace(c, settlement=None))
    run = a.versions.execution.fact
    for key, value in (
        ("job", ref("other", "job")),
        ("revision", run.run.revision - 1),
        ("occurrence", ref("other", "occ")),
        ("run", ref("other", "run")),
        ("request", ref("other", "req")),
        ("idempotency", ref("other", "idempotency")),
        ("payload_hash", ref("other", "payload")),
        ("slot", run.run.slot + 1),
    ):
        other = replace(run, run=replace(run.run, **{key: value}))
        proof = bind(ctx, S.RUNNER, a.root, other)
        minus("changed_" + key, 0, replace(a, versions=replace(a.versions, execution=proof)))
    return dict(missingTrace=None, earlyTrace=None, helped=False, droppedRemaining=1, changes=checks)


def audit(batch, inventory, diff, observation):
    rows = check_start(batch, inventory)
    check_configuration(batch, rows, inventory, diff, observation["publication"])
    groups = partitions(rows, batch["scenario"])
    accounts = []
    keys = []
    mints = []
    negatives = {}
    require(
        observation["closedInput"]
        and observation["sameInputs"]
        and observation["exit"] == 0
        and observation["sha256"] == sha(encode(batch)),
        "not observed as a single fixed run",
    )
    for index, group in enumerate(groups):
        roster = promise_set(group, inventory, batch["planned"] if index == 0 else None)
        key = ref("roster", roster)
        keys.append(key)
        ctx = context(group)
        items = account_items(ctx, roster, batch, inventory, group)
        membership = bind(ctx, S.MEMBERSHIP, key, e.Membership(roster))
        trace = bind(ctx, S.INTERVENTION, key, e.Intervention(roster, True, ()))
        account = d.account(ctx, roster, membership, items, trace)
        if mints:
            foreign = mints[0]
            require(
                d.account(ctx, roster, foreign, items, trace).total is None, "accepted a foreign roster"
            )
        mints.append(membership)
        require(
            account.total == len(group)
            and not account.personal
            and not account.new
            and not account.terminated
            and account.unattended == account.clear,
            "unknown local results",
        )
        if len(group) == 4 and account.clear:
            negatives = counterchecks(ctx, roster, items, membership, trace)
        accounts.append(account)
    require(batch["terms"] == keys, "altered denominator")
    accepted = [r.accepted for acc in accounts for r in acc.rows]
    expected = {
        **dict.fromkeys(ABSENT, [False] * 4),
        "partial": [True, True, False, False],
        "split-no-read": [False, True, True, True],
        FAIL: [False, True, True, True],
    }.get(batch["scenario"], [True] * 4)
    require(accepted == expected, "wrong original results")
    # This is an isolated observer's arithmetic only. No cross-domain account,
    # data projection, action, authority or transfer is returned to any host.
    return dict(
        account=dict(
            accepted=sum(a.accepted for a in accounts),
            total=sum(a.total for a in accounts),
            remaining=sum(a.remaining for a in accounts),
            clear=all(a.clear for a in accounts),
            unattended=all(a.unattended for a in accounts),
        ),
        domains=[asdict(a) for a in accounts],
        controls=negatives,
        nodes=[x["node"] for x in batch["after"]],
        transitions=sum(len(x["submissions"]) - x["before_submissions"] for x in batch["after"]),
        originalDispatches=sum(len(c["sends"]) for run in batch["calls"] for c in run),
        executionProbes=sum(len(run) for run in batch["calls"]),
        effects=len(batch["provider"]),
        scheduler=batch["schedule"]["phase"],
        notification=batch["schedule"].get("deliveryStatus"),
        received=batch["schedule"].get("deliveries", 0),
        predicates=[
            dict(gap=g.value, source=[s.value for s in g.producers], recheck=g.recheck)
            for g in d.Gap
            if any(g in row.gaps for acc in accounts for row in acc.rows)
        ],
    )
