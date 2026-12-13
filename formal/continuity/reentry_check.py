"""Contrast the original obligation, the latest Case and a successful API reply."""
from dataclasses import replace
from itertools import product

from bindings import S, bind, context, d, e, principal, ref, root_key
from lineup_check import flag, literal, symbols
from sources import require, scratch


def resumption():
    from continuity.test_decisions import CaseTests, k

    f = CaseTests()
    f.setUp()
    # Give every other prerequisite, even a positive termination with a
    # fresh version. A rekeyed execution cannot launder an old resolution.
    for current, execution, pending, settled, fresh in product((False, True), repeat=5):
        old = f.case_key
        new = replace(old, case=k(601))
        query = new if current else old
        ticket = replace(f.open if pending else f.case, key=query)
        runner = replace(f.run, case=new if execution else old, current_version=7 if fresh else 6)
        result = d.assistance(
            f.ctx, f.root, query, f.proof(S.WORKFLOW, ticket),
            attempt=f.attempt, execution=f.proof(S.EXECUTION, runner),
            generation=runner.generation, ending=f.proof(S.TERMINATION, f.end) if settled else None,
        )
        a, b = "⟨1,2,3,4⟩", "⟨1,2,3,5⟩"
        keys = f"{b if current else a} {a} {b if execution else a}"
        flags = " ".join(map(flag, (pending, settled, fresh)))
        yield "case-and-execution", f"Reentry.mayResume {keys} {flags}", result.resume

    for managed, enrolled, current in product((False, True), repeat=3):
        case = replace(f.open, birth=e.Birth.MANAGED if managed else e.Birth.UNKNOWN)
        if enrolled:
            case = replace(case, managed=True, policy_digest=k(45), linked=True,
                           binding=k(46), review_effect=True)
        key = case.key if current else replace(case.key, case=k(601))
        intake = e.Intake(key, k(45), k(46), k(47), k(48), k(49), True)
        result = f.decide(case, intake=f.proof(S.INTAKE, intake))
        yield "separate-intake", "Reentry.taken " + " ".join(map(flag, (managed, enrolled, current))), (
            result.intake is True
        )


def promise_vectors():
    from continuity.test_decisions import AccountTests, k

    f = AccountTests()
    f.setUp()
    # Seven abstract commitments. Counts in a changed form or validator
    # do not define an equivalence between those fields and these outputs.
    wanted = list(range(1, 8))
    keys = lambda xs: tuple(k(i + 300) for i in xs)
    promise = replace(f.second, outputs=keys(wanted))
    roster = replace(f.roster, promises=(f.first, promise))
    batch = ref("roster", roster)
    membership = f.proof(S.MEMBERSHIP, e.Membership(roster, ()), batch)
    for seen in [wanted, wanted[::-1], wanted[:5], wanted[:6], [*wanted, 8], [*wanted[:6], 6],
                 *[wanted[:i] + [8] + wanted[i + 1:] for i in range(7)]]:
        for same, accepted, clear in product((False, True), repeat=3):
            bound = promise if same else replace(promise, commitment=k(999))
            acknowledgement = e.Acceptance(bound, keys(seen), k(116), accepted)
            settled = e.Settlement(promise, clear, True, (), k(117))
            choice = d.Item(promise.root, f.proof(S.ACCEPTANCE, acknowledgement, promise.root),
                            f.proof(S.SETTLEMENT, settled, promise.root))
            result = d.account(f.ctx, roster, membership, (f.item, choice))
            require(result.total == 2 and result.accepted in (1, 2), "lost a root while changing cases")
            yield (
                "promise-preservation",
                f"Reentry.credit 1 {1 if same else 2} {literal(wanted)} {literal(seen)} {flag(accepted)} {flag(clear)}",
                result.accepted == 2,
            )


def budget_vectors():
    from continuity.test_engine import ROOT, Engine, Fixture, digest, install

    # A new engine on every call sees the same durable budget. No new
    # prerequisite after exhausting the two candidates costs nothing.
    with scratch() as folder:
        plan = install(folder)
        host = Fixture(plan)
        require(Engine(plan, host).enroll().status == "ENROLLED", "enrollment failed")
        host.grant = replace(host.grant, first=False)
        host.reject.add("PRE")
        sample = host.facts[ROOT.key]
        consumed = []
        for n in range(1, 10):
            changed = n >= 7
            host.facts[ROOT.key] = replace(sample, version=2*n+1, responsibility=n,
                                           case=digest("next", n), prerequisite=digest("material", n if changed else 1))
            result = Engine(plan, host).step()
            expected = "REJECTED" if n in (1, 2, 7) else "NO_CHANGE" if n < 7 else "EXHAUSTED"
            require((result.reason if expected == "NO_CHANGE" else result.status) == expected, "churn restarted search")
            if result.status == "REJECTED":
                consumed.append(n)
            work = f"⟨⟨1,2,3,4⟩,9,1,true,0,{ROOT.budget},{plan.deadline}⟩"
            yield "case-budget", f"((Reentry.attempts {work} {literal(consumed)}).fuel == {result.remaining})", True
        require(len([p for p in host.probes if p.phase == "PRE"]) == ROOT.budget, "wrong probe count")


def local_vectors():
    yield from resumption()
    yield from promise_vectors()
    yield from budget_vectors()


def accounts(report):
    """Two original rosters. The extra case never enrolls an extra root.

    Test the sufficient blocker (an open case) both with no outputs and
    under an optimistic *synthetic* acceptance of every other premise.
    Neither execution creates a positive business receipt.
    """
    from contract import GOALS

    opened = report["opening"]["opened"]
    after = report["after"]
    for group in (opened[:1], opened[1:]):
        ctx = context(group)
        promises = []
        pending = {}
        for start in group:
            i, root = start["slot"], root_key(start)
            last = after["originals"][i]
            current, = [c for c in after["cases"] if c["root"] == last["root"] and c["status"] == "OWNER_PENDING"]
            require(current["visit"] == last["current_visit"] == start["visit"] and root_key(last) == root
                    and last["origin_submissions"] == 0 and last["original_active"], "broken original")
            key = e.CaseKey(ref("instance", current["root"]), ref("visit", current["visit"]),
                            ref("case", current["case"]))
            actions = (report["reread"]["owner_detail"]["detail"]["authorized_actions"]
                       if i == 0 else start["owner_actions"])
            offered = tuple(e.Action(a["operation"]) for a in actions
                            if a["operation"] in tuple(e.Action) and a["assistance_case_id"] == current["case"])
            birth = e.Birth.UNKNOWN if current["birth"] is None else e.Birth.MANAGED
            case = e.Case(key, last["version"], e.CaseStatus(current["status"]), ref("intent", last["intent"]),
                          principal(last["current_assignee"]), last["original_active"], principal(last["owner"]),
                          offered, birth, last["managed"], None, current["children"] > 0, None)
            held = d.assistance(ctx, root, key, bind(ctx, S.WORKFLOW, root, case))
            require(held.open and not held.resume and held.owner_actions == (e.Action.RESOLVE,)
                    and held.intake is None and current["intakes"] == 0, "incorrect owner classification")
            if i == 0:
                old_key = replace(key, case=ref("case", start["case"]))
                stale = d.assistance(ctx, root, old_key, bind(ctx, S.WORKFLOW, root, case))
                require(stale == d.Assistance(), "old case acquired new powers")
            pending[root] = held.open
            goal = ref("goal", GOALS[i], start["family"], start["goal"])
            promises.append(e.Promise(root, goal, ref("subject", start["definition"], start["context_sha256"]),
                                      ref("revision", start["definition_version"], start["visit"]), (goal,)))
        roster = e.Roster(ref("control", tuple(pending)), ref("sample", 1), tuple(promises))
        membership = bind(ctx, S.MEMBERSHIP, ref("roster", roster), e.Membership(roster, ()))
        for optimistic in (False, True):
            items = []
            for p in promises:
                mask = e.Acceptance(p, p.outputs, ref("hypothetical", p.root), True) if optimistic else None
                settlement = e.Settlement(p, not pending[p.root], optimistic, (), ref("control", p.root, optimistic))
                items.append(d.Item(p.root, bind(ctx, S.ACCEPTANCE, p.root, mask) if mask else None,
                                    bind(ctx, S.SETTLEMENT, p.root, settlement)))
            result = d.account(ctx, roster, membership, tuple(items))
            require(result.remaining == result.total == len(group) and result.accepted == 0
                    and not result.clear and not result.unattended, "new case lost an obligation")
            for item in result.rows:
                require(d.Gap.ASSISTANCE in item.gaps and (not optimistic or item.gaps == (d.Gap.ASSISTANCE,)),
                        "open case was not independently blocking")
                args = f"{'[1]' if optimistic else '[]'} {flag(optimistic)} {flag(not pending[item.root])}"
                yield "native-debt", "Reentry.credit 1 1 [1] " + args, item.accepted


def native_vectors(report):
    from native.reentry import verify_reentry

    summary = verify_reentry(report)
    token = symbols()
    opening = report["opening"]["opened"][0]
    old, new = report["after"]["cases"][:2]
    final = report["after"]["originals"][0]

    def key(row, fact):
        ids = [token(row["domain"]), token(fact["root"]), token(fact["visit"]), token(fact["case"])]
        return "⟨" + ",".join(map(str, ids)) + "⟩"

    def work(row, fact):
        pending = flag(fact["status"] == "OWNER_PENDING")
        # Fuel, deadline and promise are inert in this Svc-only observation.
        return f"⟨{key(row, fact)},0,{row['version']},{pending},{row['origin_submissions']},0,0⟩"

    initial = work(opening, opening)
    observed = work(final, new)
    previous, latest = key(opening, old), key(final, new)
    next_id = token(new["case"])
    require(summary["old_replay_status"] == 200 and not summary["submitted"], "wrong old command reply")
    yield "native-reentry", f"decide (Reentry.turn {initial} {next_id} = {observed})", True
    yield "native-reentry", f"decide (Reentry.resolve {observed} {previous} = {observed})", (
        not summary["old_receipt_reused"]
    )
    yield "native-reentry", f"Reentry.mayResume {latest} {previous} {previous} true true true", (
        summary["old_resume"]
    )
    birth = new["birth"]["managed"]
    yield "native-reentry", f"Reentry.taken {flag(birth)} {flag(final['managed'])} {flag(new['intakes'] > 0)}", (
        summary["new_intakes"] > 0
    )
    require(report["after"]["counts"]["roots"] == 4 and summary["unresolved"] == 4,
            "wrong original population")
    yield from accounts(report)
