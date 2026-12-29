"""Offline proof obligations. Run with Python and z3-solver, not required for reports."""

import z3 as z


def prove(name, assumptions, claim, *, witness=False):
    solver = z.Solver()
    solver.add(*assumptions)
    if solver.check() != z.sat:
        raise AssertionError(f"{name}: invalid premises")
    solver.add(z.Not(claim))
    answer = solver.check()
    if answer != (z.sat if witness else z.unsat):
        raise AssertionError(f"{name}: unexpected {answer}")
    print(name, answer)


def bit(x):
    return z.If(x, 1, 0)


# One WAL occurrence and one distinct Svc Visit. All clocks below are integer microseconds.
# Lookup is total over TASK histories of the selected BUSINESS definitions, not all tenants.
left, cut, entered, end, write = z.Ints("left cut entered end write")
scope, same, recent, read = z.Bools("in_scope exact_identity active_root readback")
valid = [left < cut, entered <= end, end <= cut]
target = z.And(scope, same, read, left <= write, write < cut)
resident = end > z.If(entered > left, entered, left)
old = z.And(target, z.Or(end > left, z.And(recent, end == left)))
prove(
    "old-window-counterexample",
    valid + [scope, same, recent, read, end == left - 1000, write == left + 1000000, cut > write],
    old == target,
    witness=True,
)
# The report can drop a row only if it contributes neither residence nor a window fact.
original = z.Or(end > left, z.And(recent, end == left))
materialize = z.Or(original, target)
included = z.And(materialize, target)
prove(
    "exactly-one-bucket",
    valid,
    bit(target) == bit(z.And(included, resident)) + bit(z.And(included, z.Not(resident))),
)
prove(
    "no-residence-inflation",
    valid + [target, z.Not(resident)],
    z.And(end <= z.If(entered > left, entered, left), z.Not(z.And(included, resident))),
)
prove(
    "cut-and-scope",
    valid + [z.Or(write < left, write >= cut, z.Not(scope), z.Not(same))],
    z.Not(included),
)
total, local, late = z.Ints("total local late")
prove(
    "count-induction",
    valid + [total == local + late],
    total + bit(target)
    == local + bit(z.And(included, resident)) + late + bit(z.And(included, z.Not(resident))),
)
# Multi-generation entries have a separate history gate. Native acceptance is a *premise*
# obtained by replaying the selected prefix, not inferred from knowing its length.
hot = z.And(included, original)
supplement = z.And(included, z.Not(original))
prove(
    "projection-preserved",
    valid,
    z.And(z.Implies(supplement, z.Not(resident)), bit(target) == bit(hot) + bit(supplement)),
)
old_gen, gen = z.Ints("old_generation generation")
delivered, native, identity, owner, marker, ended, evidence, used, unknown = z.Bools(
    "delivered replay_ok same_identity owner stale_marker ended_without_submission proof used unknown"
)
ordered = z.And(old_gen >= 1, gen == old_gen + 1, identity)
dispatched, observed, baseline, new_baseline = z.Ints("dispatch observed baseline next_baseline")
stable = z.And(
    dispatched > 0,
    observed == dispatched,
    new_baseline == dispatched,
    z.Or(baseline == -1, baseline == dispatched),
)
stale = z.And(z.Not(owner), marker, stable)
request, resolution = z.Ints("request resolution")
chronology = z.And(0 < baseline, baseline < request, request < resolution, resolution <= new_baseline)
resume = z.And(owner, ended, evidence, z.Not(used), chronology)
grant = z.And(ordered, delivered, native, z.Not(unknown), z.Or(stale, resume))
prove(
    "old-generation-counterexample",
    [ordered, delivered, z.Not(marker), z.Not(ended)],
    z.Implies(ordered, grant),
    witness=True,
)
prove("no-count-without-predecessor", [z.Not(marker), z.Not(ended)], z.Not(grant))
prove("version-change-blocks-stale", [z.Not(owner), z.Not(stable)], z.Not(grant))
prove("unresolved-owner-blocked", [owner, z.Not(chronology)], z.Not(grant))
prove("distinct-reasons", [grant], z.Xor(stale, resume))
prove(
    "closed-on-missing-proof",
    [
        z.Or(
            z.Not(native),
            z.Not(delivered),
            unknown,
            z.Not(identity),
            gen != old_gen + 1,
            z.And(owner, z.Or(used, z.Not(evidence))),
        )
    ],
    z.Not(grant),
)
prove("stale-nonempty", [grant, z.Not(owner)], marker)
prove("owner-nonempty", [grant, owner], z.And(ended, evidence, z.Not(used)))
# Membership of an arbitrary case x is monotone across Owner and stale generations.
same_case, prior = z.Bools("same_case prior_member")
after = z.Or(prior, z.And(grant, owner, same_case))
prove("consumption-monotone", [prior], after)
prove("owner-consumed", [grant, owner, same_case], after)
prove("no-reuse", [owner, used], z.Not(grant))
# Induction over the WAL. A rejected or unverified prefix cannot publish later counts.
prefix, next_ok, repeat = z.Bools("prefix_valid next_valid subsequent_plan")
ok = z.And(prefix, next_ok, z.Implies(repeat, grant))
counted = z.And(ok, repeat, left <= write, write < cut)
prove("prefix-failure-sticky", [z.Or(z.Not(prefix), z.Not(next_ok))], z.Not(ok))
prove("no-unchecked-retry", [counted], z.And(native, ordered, delivered, z.Or(stale, resume)))
prove("window-end-excluded", [write == cut], z.Not(counted))

# A run_delivered tag alone does not witness a valid delivery. Identity is part of
# the receipt. Terminal is absorbing for the same attempt, including before L.
agent, session, terminal, closes, typed = z.Bools("agent session terminal closes strict_integer_fields")
receipt = z.And(delivered, agent, session)
eligible = z.And(receipt, typed, z.Not(terminal))
check_now = z.And(target, eligible)
next_terminal = z.Or(terminal, closes)
check_next = z.And(target, receipt, typed, z.Not(next_terminal))
prove("receipt-identity", [z.Or(z.Not(agent), z.Not(session))], z.Not(z.And(grant, receipt)))
prove("terminal-absorbing", [terminal], next_terminal)
prove("no-second-closure", [check_now, closes], z.Not(check_next))
prove("no-check-after-prior-terminal", [terminal], z.Not(check_now))
prove("boolean-is-not-a-revision", [z.Not(typed)], z.Not(check_now))
prove("valid-closure-counts", [eligible, target, closes], check_now)
