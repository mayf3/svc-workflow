"""Replay Lean vectors and compare only the corresponding native observations."""
from collections import Counter
from copy import deepcopy
import hashlib
import re

from exercise import (CALIBRATION, LAYERS, PROGRAMS, check_trace, encoded, initial, optimizer, search,
                      sha, trial, valid, workflow)
from isolate import require
from witness import agrees, mutation_controls


def compare_model(result, *, scope=True):
    rows = result["vectors"]
    groups = Counter(row["type"] for row in rows)
    require(groups == {"view": 128, "route": 6, "search": 320, "custody": 1, "renewal": 16, "share": 60, "anchor": 32},
            "missing Lean vectors")
    audit = result["theorem_audit"]
    names = set()
    for statement in audit:
        match = re.fullmatch(r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[(.*)\])",
                             statement)
        require(match is not None, f"unexpected theorem output {statement}")
        axioms = set(match[2].split(", ")) if match[2] else set()
        require(axioms <= {"propext", "Classical.choice", "Quot.sound"}, "unexpected axiom")
        names.add(match[1])
    require(len(names) == len(audit) == (68 if scope else 60), "incomplete theorem audit")
    require(sum(k.startswith("Unattended.Readback.") for k in names) == 10,
            "missing rollout proof")
    require(sum(k.startswith("Unattended.Scope.") for k in names) == (8 if scope else 0),
            "scope proof missing")
    require(sum(k.startswith("Unattended.Isolation.") for k in names) == 6,
            "missing independent service proof")
    require(sum(k.startswith("Unattended.Witness.") for k in names) == 6,
            "missing witness proof")
    anchors = set()
    shares = set()
    views, routing, renewals, search_keys = {}, {}, {}, set()
    for row in rows:
        if row["type"] == "view":
            views[row["mask"]] = row["visible"]
        elif row["type"] == "renewal":
            renewals[row["mask"]] = row["renew"]
        elif row["type"] == "route":
            routing[row["kind"]] = row["action"]
        elif row["type"] == "custody":
            require(all(row[k] for k in ("accepted", "late", "stale", "noProof")), "custody vector")
        elif row["type"] == "anchor":
            mask = row["mask"]
            anchors.add(mask)
            truth = [7, 3, 11, 2, 9]
            actual = [0 if mask & (1 << i) else n for i, n in enumerate(truth)]
            require(agrees(actual, truth) == row["valid"] == (mask == 0), "identity vector")
        elif row["type"] == "share":
            width, start, hint = row["width"], row["start"], row["hint"]
            shares.add((width, start, hint))
            # Independent round-robin calendar. Start counts other slots before
            # the first attempt. The candidate IDs in this example are 1 and 2.
            remaining = [1, 2]
            waits, ranks = [], []
            for t in range(2 * width + 1):
                ranks.append(len(remaining))
                waits.append((start - t) % width)
                if t % width == start and remaining:
                    _, answer = trial(2, 2 - len(remaining), hint - 1 if hint is not None else None,
                                      lambda i: i == 1)
                    remaining = remaining[1:] if answer is None else []
            require(not ranks[-1] and row["ranks"] == ranks and row["wait"] == waits,
                    "reserved service share diverged")
        elif row["type"] == "search":
            n, good, hint = row["size"], row["answer"], row["hint"]
            search_keys.add((n, good, hint))
            ranks, done, pos, ok = [n], [False], 0, False
            for _ in range(n):
                if not ok:
                    _, answer = trial(n, pos, hint, lambda i: i == good)
                    ok = answer is not None
                    pos += 1
                ranks.append(0 if ok else n - pos)
                done.append(ok)
            require(ranks == row["ranks"] and done == row["done"] and ok == (good < n),
                    f"search divergence {n},{good},{hint}")
    require(anchors == set(range(32)), "missing identity vector")
    require(shares == {(w, s, h) for w in range(1, 6) for s in range(w) for h in (None, 0, 2, 7)},
            "missing service calendars")
    require(views == {m: m == 63 for m in range(128)}, "visibility masks")
    require(renewals == {m: m == 15 for m in range(16)}, "renewal masks")
    require(search_keys == {(n, c, h) for n in range(8) for c in range(8)
                            for h in (None, 0, 1, 7, 8)}, "search coverage")
    require(routing == dict(TECHNICAL="repair", EFFECT_UNKNOWN="readOriginal",
                            THIRD_PARTY_WAIT="wait", EXISTING_DECISION="reuse",
                            UNCLASSIFIED="collect", PERSONAL_DECISION="prompt"), "routing")
    summary = {k: v for k, v in result.items() if k != "vectors"}
    summary.update(counts=dict(groups), sha256_of_canonical_rows=hashlib.sha256(encoded(rows)).hexdigest())
    return summary, (views, routing, renewals)


def service_shares():
    """Exercise the actual local search one saved trial at a time.

    Three indefinitely blocked synthetic roots precede the available repair.
    This harness implements no external request, user contact or Svc scheduling.
    """
    import json

    class YieldToNext(Exception):
        pass

    class Slot:
        def __init__(self):
            self.state = initial()
            self.wheel = 0
            self.slots = [0] * 4

        def next_step(self, policy):
            i = self.wheel
            self.slots[i] += 1
            if i == 3:
                # The other seats model a bounded original-key read, an
                # unanswered personal task and a third-party wait respectively.
                previous = self.state["ticks"]

                def commit(step):
                    self.state = json.loads(encoded(step))
                    raise YieldToNext

                try:
                    search(deepcopy(self.state), commit)
                except YieldToNext:
                    pass
                require(self.state["ticks"] == previous + 1, "lost or unbounded quantum")
            if policy == "reserved":
                self.wheel = (i + 1) % 4
            elif policy == "reset_at_each_restart":
                self.wheel = 0
            elif policy == "head_until_resolved":
                require(i == 0, "unknown effect unexpectedly reconciled")
            else:
                raise ValueError(policy)

    result = {}
    bound = 4 * sum(len(v) for v in PROGRAMS.values())
    for policy in ("head_until_resolved", "reset_at_each_restart", "reserved"):
        slot = Slot()
        for _ in range(bound):
            slot.next_step(policy)
            if len(slot.state["fixed"]) == len(LAYERS):
                break
        solved = slot.state["fixed"] == list(LAYERS)
        require(solved == (policy == "reserved"), "lost head-of-line counterexample")
        require(not solved or (max(slot.slots) == min(slot.slots) == slot.state["ticks"] and
                all(valid(k, slot.state["program"]) for k in LAYERS)), "service shares or repair failed")
        result[policy] = dict(visits=slot.slots, steps=sum(slot.slots), solved=solved,
                              fixed=slot.state["fixed"], budget=bound, other_roots_resolved=0)
    return result


def ablation():
    # Same catalogues and verifier. The oracle looks at the *finished*
    # blind search and measures a best case only. Never sent to the worker.
    baseline = search(initial(), lambda _: None)
    winners = {name: PROGRAMS[name].index(tuple(baseline["program"][name])) for name in LAYERS}
    results = {}
    for name, hint in [("repeat_zero", lambda _: 0), ("abstain", lambda _: None),
                       ("out_of_range", lambda _: 10000), ("repeat_future_raw", lambda _: 4),
                       ("repeat_future_memo", lambda _: 4),
                       ("oracle", winners.get)]:
        log = []
        r = search(initial(), lambda d: log.append((len(d["fixed"]), d["cursor"])), hint,
                   memo=name != "repeat_future_raw")
        require(r["program"] == baseline["program"] and r["fixed"] == list(LAYERS),
                "proposal influenced verified output")
        require(all(x < y for x, y in zip(log, log[1:])), "frontier regression")
        results[name] = dict(ticks=r["ticks"], checks=r["checks"], fixed=len(r["fixed"]),
                             saved_checks=r["saved_checks"], bundle=sha(r["program"]))
    before, after = results["repeat_future_raw"], results["repeat_future_memo"]
    require(before["checks"] > after["checks"] and
            before["checks"] - after["checks"] == after["saved_checks"], "memo control")
    require(results["oracle"]["ticks"] == len(LAYERS), "oracle did not save work")
    # Same number of invocations as the blind search, advice alone or
    # durable cursor discarded after every three checks.
    for name, restart in (("advice_only", 1), ("reset_at_three", 3)):
        attempts = [i % restart for i in range(baseline["ticks"])]
        outcomes = [valid(LAYERS[0], {**initial()["program"], LAYERS[0]: list(PROGRAMS[LAYERS[0]][i])})
                    for i in attempts]
        require(not any(outcomes), "negative proposal control unexpectedly passed")
        results[name] = dict(ticks=len(attempts), checks=len(attempts), distinct=len(set(attempts)), fixed=0)
    mode, costs = optimizer(baseline["program"], CALIBRATION)
    cheapest = min(costs, key=lambda m: costs[m][1])
    wrong = sum(workflow(baseline["program"], rows, cheapest)[0] != truth for rows, truth in CALIBRATION)
    require(cheapest == "firstOnly" and wrong > 0 and mode == "index" and
            costs["scan"][0] and costs[mode][0] and costs[mode][1] < costs["scan"][1],
            "cost-only counterexample missing")
    return dict(policies=results, service_shares=service_shares(), catalogues={k: len(x) for k, x in PROGRAMS.items()},
                plans=costs, incorrect_batches_min_cost=wrong, sample_batches=len(CALIBRATION),
                activation=mode)


def compare_native(before, after, model):
    views, routing, renewal = model
    require((before["passed"], before["failed"], before["exit"]) == (1, 10, 101), "old controls")
    require((after["passed"], after["failed"], after["exit"]) == (12, 0, 0), "candidate suite")
    old = {x["phase"]: x for x in before["observations"] if x["phase"] != "route"}
    new = {x["phase"]: x for x in after["observations"] if x["phase"] != "route"}

    def check(record, phase, **fields):
        require(all(record[phase][k] == v for k, v in fields.items()), f"unexpected {phase}")

    # The old application is allowed to fail the assertions. It must actually
    # exhibit the intended counterexamples, not merely be red for some reason.
    check(old, "handoff", overwrite=200, late=200, stale=200, old="WAITING", receipt_kept=False)
    check(old, "race_http", winner=200, loser=200)
    check(old, "pending", other=200, no_condition=200, state="ACCEPTED")
    check(old, "owner_replaced", old_accepted=True, closed_accepted=True)
    check(old, "source_offer", decisions=[200, 200, 200, 200], pending=0)
    check(old, "routing_key", replay=409, recovery=409, changed=200, revision=2)
    check(old, "renewal_key", retry=409, same=False)
    check(old, "unchanged_basis", revision=3, answers=2, status=200)
    check(old, "legacy_enrollment", managed=False, code=200, routes=1)

    check(new, "handoff", overwrite=409, late=409, stale=409, old="ACCEPTED", receipt_kept=True)
    check(new, "race_http", winner=200, loser=409)
    check(new, "competing_accepts", commits=1, new_pool_same=True)
    check(new, "pending", other=403, no_condition=422, state="PENDING_HANDOFF")
    check(new, "source_offer", decisions=[422, 422, 422, 403], pending=4)
    check(new, "owner_replaced", old_accepted=False, closed_accepted=False)
    check(new, "routing_key", replay=200, recovery=200, changed=409, revision=1,
          same=True, no_key=400, impersonated=403, self=200, state="ACCEPTED")
    check(new, "renewal_key", retry=200, same=True, wire=200, other_class=422)
    check(new, "unchanged_basis", revision=2, answers=2, status=422, same_deadline=True)
    check(new, "fresh_basis", reuse=422, unsupported=422, missing=422)
    check(new, "legacy_enrollment", managed=False, code=409, routes=0, state="OWNER_PENDING")
    check(new, "upgrade", before=43, after=44, failed_ddl_rolled_back=True, ready_after=200,
          ready_before=503, legacy_write="23514", false_backfills=0, orphan_receipts=0,
          receipt_edit="23514", new_revision=2)
    require(new["upgrade"]["projection_failure"] >= 500, "write fault not exercised")
    phases = dict(open=(63, 1), owner_current=(63, 1), owner_changed=(55, 1),
                  answered_v1=(127, 1), renewed_v2=(63, 2), answered_v2=(127, 2),
                  verified_pending_resolution=(127, 1), resolved=(126, 1), reword_only=(127, 2))
    summary = []
    for name, (mask, revision) in phases.items():
        expected = revision if views[mask] else None
        check(new, name, list=expected, exact=expected)
        summary.append({"phase": name, "model_mask": mask, "expected": expected,
                        "old_list": old[name]["list"], "old_detail": old[name]["exact"],
                        "new_list": new[name]["list"], "new_detail": new[name]["exact"]})
    require(renewal[15] and new["renewed_v2"]["list"] == 2 and
            not renewal[7] and not renewal[11] and new["reword_only"]["list"] is None,
            "verified renewal versus repeat")
    expected_negative = {k for k, action in routing.items() if action != "prompt"}
    for run in [before, after]:
        negative = [x for x in run["observations"] if x["phase"] == "route"]
        require(len(negative) == 5 and {row["kind"] for row in negative} == expected_negative and
                all((x["attempts"], x["cards"], x["escalations"], x["status"]) == (2, 0, 0, "OWNER_PENDING")
                    for x in negative), "nonpersonal guard")
    require(routing["PERSONAL_DECISION"] == "prompt" and new["open"]["list"] == 1, "positive control")
    def metric(prefix):
        return dict(wrong_pairs=sum(any(r[prefix + "_" + m] != r["expected"] for m in ("list", "detail"))
                                    for r in summary),
                    stale_detail=sum(r["expected"] is None and r[prefix + "_detail"] is not None for r in summary),
                    stale_list=sum(r["expected"] is None and r[prefix + "_list"] is not None for r in summary),
                    missing_personal=sum(r["expected"] is not None and r[prefix + "_list"] is None for r in summary))
    return dict(paired_tests=11, extra_candidate_upgrade_test=1, old=metric("old"), new=metric("new"),
                views=summary, nonpersonal_proposals=10, route_scope="escalation and Svc question only")


def compare_exercise(record, controls, builds, previous):
    require(record["predecessor_sha256"] == previous and record["binary_sha256"] == builds,
            "mixed drill binaries")
    require(record["actor"] == "finite-catalogue" and
            record["exits"] == [79, 73, 75, 76, 77, 78, 74, 0] and record["exit"] == 0,
            "restart coverage")
    require(record["detected"] == record["repaired"] == list(LAYERS) and
            record["held_out_workloads"] == 64 and record["rejected_incomplete"] == 1,
            "layer coverage")
    require(record["upgrade"] == dict(recovered_schema=43, schema=44, old_routing_preserved=True,
                                        backfilled_receipts=0), "DDL recovery")
    require(record["previous_write"]["accepted_unchanged"] and record["previous_write"]["status"] >= 500,
            "rolled-back writer was not blocked")
    blind = controls["policies"]["repeat_zero"]
    require(record["active_after"] == blind["bundle"] != record["active_before"] and
            record["ticks"] == blind["ticks"] and record["checks"] == blind["checks"] and
            record["cost"]["mode"] == controls["activation"] and
            encoded(record["cost"]["costs"]) == encoded(controls["plans"]), "frontier and cost")
    expected = dict(answers=0, cards=0, claims=1, human_escalations=0, original_visit=True, version=4,
                    submissions=1, resolved=True, terminal=True, resolution_receipt="COMPLETED",
                    submission_receipt="COMPLETED", same_payload=True)
    require(all(record["original"][k] == v for k, v in expected.items()), "original outcome")
    require(all(re.fullmatch(r"[0-9a-f]{64}", record["original"][k])
                for k in ("root_sha256", "delivery_sha256")), "instance or submission digest")
    require(record["provenance"] == check_trace(record["trace"], record["exits"]),
            "native lineage record does not match")
    # Adverse controls operate on detached copies after the process exited.
    # Recompute all hashes so a valid checksum alone cannot pass these tests.
    negatives = []
    for problem in ("missing_step", "foreign_actor", "intervening_file_change", "wrong_image"):
        trace = deepcopy(record["trace"])
        step = next(i for i, e in enumerate(trace) if e["kind"] == "bridge")
        second = next(i for i, e in enumerate(trace) if e["kind"] == "worker" and e["turn"] == 1)
        if problem == "missing_step":
            del trace[step]
        if problem == "foreign_actor":
            trace[step]["actor"] = 0
        if problem == "intervening_file_change":
            trace[second]["files"]["root.json"] = "0" * 64
        if problem == "wrong_image":
            trace[step]["image"] = "current"
        prev = None
        for i, event in enumerate(trace):
            event.update(seq=i, previous=prev)
            del event["digest"]
            prev = event["digest"] = sha(event)
        try:
            check_trace(trace, record["exits"])
        except RuntimeError:
            negatives.append(problem)
        else:
            raise RuntimeError(f"accepted {problem} after rehash")
    return negatives + mutation_controls(record)
