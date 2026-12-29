"""Local, unsealed observations. Only allowlisted measurements leave this module."""

from collections import Counter, defaultdict
import re
from hashlib import sha256
from math import ceil

from replay import verify_retries

FIELDS = """task_us wait_us task_visits return_reentry_visits plans retries owner_resumes
plan_covered_visits readback_checked same_version_repeat unavailable still_current
scheduled closed revalidated within_help repeat_within_help unavailable_within_help
target_identity_unavailable instance_detail_unavailable other_unavailable requests voided
resolved pending""".split()


def check(ok, code):
    if not ok:
        raise ValueError(code)


def expected_attempt(visit, generation):
    key = visit.lower() + ("" if generation == 1 else f"#gen{generation}")
    return "wfeat-" + sha256(key.encode("ascii")).hexdigest()[:24]


def match(rows, wal, left, cut, deliveries):
    visits = {r["visit"]: r for r in rows}
    gen, rev = Counter(), Counter()
    sent, prev, plan = {}, {}, {}
    terminal = set()
    stats = defaultdict(Counter)
    attempts = defaultdict(list)
    links = {}
    for d in deliveries:
        check(d["requestId"] not in links, "DUPLICATE_ROUTER")
        links[d["requestId"]] = d
    prefix = [e for e in wal if e.get("nodeVisitId") in visits and e["atMs"] * 1000 < cut]
    verify_retries(prefix)
    for x in prefix:
        v = x["nodeVisitId"]
        r = visits[v]
        kind = x["kind"]
        if kind == "attempt_planned":
            gen[v] += 1
            if gen[v] == 1:
                check(
                    not {"previousAttemptId", "retryReason", "assistanceResume"}.intersection(x),
                    "FIRST_PLAN",
                )
            check(
                r["intent"]
                and r["intent"] == x["dispatchIntentId"]
                and r["owner"]
                and r["owner"] == x["ownerPrincipalId"]
                and x["workflowInstanceId"] == r["root"]
                and type(x.get("generation", 1)) is int
                and x.get("generation", 1) == gen[v]
                and expected_attempt(v, gen[v]) == x["attemptId"],
                "PLAN_IDENTITY",
            )
            plan[v] = x
            sent.pop(v, None)
            attempts[v].append(dict(generation=gen[v], router_match=None, readbacks=0))
            if left <= x["atMs"] * 1000:
                stats[v]["plans"] += 1
                stats[v]["retries"] += int(gen[v] > 1)
                stats[v]["owner_resumes"] += int(x.get("retryReason") == "owner_assistance_resolved")
        elif kind == "run_delivered":
            check(
                v in plan
                and v not in sent
                and plan[v]["attemptId"] == x["requestId"]
                and x.get("attemptId", x["requestId"]) == x["requestId"]
                and isinstance(x.get("agentId"), str)
                and re.fullmatch(r"agt_[A-Za-z0-9_-]+", x["agentId"])
                and isinstance(x.get("sessionId"), str)
                and x["sessionId"].strip(),
                "RUN_ID",
            )
            sent[v] = x
            d = links.get(x["requestId"])
            if d and d["ts"] * 1000 < cut:
                fields = ("agentId", "sessionId", "reconciliationHandle")
                check(
                    all(not x.get(k) or not d.get(k) or x[k] == d[k] for k in fields), "ROUTER_CONFLICT"
                )
                if all(x.get(k) and x[k] == d.get(k) for k in fields):
                    attempts[v][-1]["router_match"] = True
        elif kind == "stale_superseded" or (kind == "reconciled" and x["verdict"] == "SETTLED"):
            check(v in plan, "ORPHAN_TERMINAL")
            terminal.add(plan[v]["attemptId"])
        elif kind == "readback_checked":
            check(v in sent, "ORPHAN_CHECK")
            p = plan[v]
            a = p["attemptId"]
            check(
                a not in terminal
                and type(x["expectedGeneration"]) is int
                and x["expectedGeneration"] == gen[v]
                and x["expectedAttemptId"] == x["requestId"] == a == sent[v]["requestId"]
                and sent[v]["agentId"] == x["agentId"]
                and all(
                    x[k] == p[k]
                    for k in ("nodeVisitId", "workflowInstanceId", "dispatchIntentId", "ownerPrincipalId")
                ),
                "LINK",
            )
            check(
                all(type(x[k]) is int for k in ("expectedReadbackRevision", "observedAtMs", "atMs"))
                and rev[a] == x["expectedReadbackRevision"]
                and x["observedAtMs"] <= x["atMs"],
                "CHECK_ORDER",
            )
            rev[a] += 1
            result = x["result"]
            if result == "closed":
                terminal.add(a)
            baseline = x.get("observationBaseline")
            sample = None
            if result == "still_current":
                check(
                    baseline
                    and baseline["kind"] == "late_current_read"
                    and baseline["source"] == "target_agent_instance_detail"
                    and type(baseline["version"]) is int
                    and type(baseline["observedAtMs"]) is int
                    and baseline["version"] > 0
                    and baseline["observedAtMs"] == x["observedAtMs"],
                    "OBSERVATION",
                )
                sample = (x["category"], baseline["version"])
            repeat = sample is not None and prev.get(a) == sample
            prev[a] = sample
            if not left <= x["atMs"] * 1000 < cut:
                continue
            check(
                result in {"unavailable", "still_current", "scheduled", "closed", "revalidated"},
                "DISPOSITION",
            )
            q = stats[v]
            q["readback_checked"] += 1
            attempts[v][-1]["readbacks"] += 1
            q[result] += 1
            q["same_version_repeat"] += int(repeat)
            if result == "unavailable":
                q[x["signal"]] += 1
            if any(lo <= x["observedAtMs"] * 1000 < (end or cut) for lo, end, s in r["help"] or []):
                q["within_help"] += 1
                q["repeat_within_help"] += int(repeat)
                q["unavailable_within_help"] += int(result == "unavailable")
    return stats, attempts


def measure(row, q, attempts, left, cut):
    start, end = row["start_us"], row["end_us"]
    check(row["paired"] and start <= end <= cut, "VISIT_INTERVAL")
    lo = max(start, left)
    intervals = []
    pending = False
    for a, b, state in row["help"] or []:
        check(
            state in ("OWNER_PENDING", "HUMAN_REQUIRED", "VOIDED", "RESOLVED")
            and (b is None) == (state in ("OWNER_PENDING", "HUMAN_REQUIRED")),
            "CASE_STATE",
        )
        stop = b if b is not None else cut
        check(start <= a <= stop <= end, "CASE_INTERVAL")
        pending |= b is None
        if left <= a < cut:
            q["requests"] += 1
            q["pending" if b is None else state.lower()] += 1
        if stop > lo:
            intervals.append((max(lo, a), stop))
    check(not pending or row["open"], "OPEN_CASE")
    last = lo
    for a, b in sorted(intervals):
        q["wait_us"] += max(0, b - max(last, a))
        last = max(b, last)
    q["task_us"] = max(0, end - lo)
    q["task_visits"] = int(end > lo)
    q["plan_covered_visits"] = int(end > lo and bool(attempts))
    q["return_reentry_visits"] = int(left <= start < cut and row["effect"] == "RETURN" and row["nth"] > 1)
    row["state"] = "CLOSED" if not row["open"] else "WAIT" if pending or row["waiting"] else "UNKNOWN"
    row["duration"] = end - start if left <= start and row["transitioned"] else None
    row["counts"] = q
    row["attempts"] = attempts


def summarize(rows, *, active=None):
    cnt = Counter()
    for row in rows:
        cnt.update(row["counts"])
    states = Counter(r["state"] for r in rows)
    # The snapshot cannot prove prerequisite readiness, dependency outages or actual delivery.
    stall = dict(
        open=states["WAIT"] + states["UNKNOWN"],
        excluded_wait=states["WAIT"],
        excluded_dep_outage=None if states["UNKNOWN"] else 0,
        unknown=states["UNKNOWN"],
        rate=None,
        reason="UNKNOWN_READINESS" if states["UNKNOWN"] else "EMPTY_DENOMINATOR",
    )
    check(
        cnt["readback_checked"]
        == sum(cnt[k] for k in ("scheduled", "still_current", "unavailable", "closed", "revalidated"))
        and cnt["unavailable"]
        == sum(
            cnt[k]
            for k in ("target_identity_unavailable", "instance_detail_unavailable", "other_unavailable")
        ),
        "DISPOSITION_TOTAL",
    )
    durations = sorted(
        r["duration"] for r in rows if r["duration"] is not None and r["counts"]["task_visits"]
    )

    def percentile(p):
        return durations[ceil(len(durations) * p) - 1] / 1000 if durations else None

    return dict(
        **{k: cnt[k] for k in FIELDS},
        active_instances=active
        if active is not None
        else len({r["root"] for r in rows if r["recent"] and r["counts"]["task_visits"]}),
        cancelled_instances=len({r["root"] for r in rows if r["cancelled"]}),
        wait_fraction=cnt["wait_us"] / cnt["task_us"] if cnt["task_us"] else None,
        p50_ms=percentile(0.5),
        p90_ms=percentile(0.9),
        missing_duration_visits=cnt["task_visits"] - len(durations),
        stall_at_cut=stall,
        delivery_rate=None,
    )


def grouped(rows, key):
    groups = defaultdict(list)
    for r in rows:
        groups[r[key]].append(r)
    return groups


def analyze(data, wal, deliveries=(), timelines=False):
    cut, days, rows = data["cut_us"], data["days"], data["visits"]
    check(type(days) is int and 7 <= days <= 14 and type(cut) is int, "WINDOW")
    left = cut - days * 86400 * 1000000
    # Join by WAL write time even when the visit ended before the window.
    # These extra visits supply readbacks only. Keep the original rows first so
    # they retain their node aliases, order and timeline time origin.
    scope = rows + data["history"]
    check(all(type(r["version"]) is int and type(r["rank"]) is int for r in scope), "BAD_IDENTITY")
    check(len(scope) == len({r["visit"] for r in scope}), "DUPLICATE_VISIT")
    writes = Counter(
        x["nodeVisitId"]
        for x in wal
        if x["kind"] == "readback_checked" and left <= x["atMs"] * 1000 < cut
    )
    extra = [r for r in data["history"] if writes[r["visit"]]]
    selected = rows + extra
    # Event counts include archives of tasks completed before the window.
    # Reconcile each version with its own observed visits and proven prior departures.
    population = defaultdict(dict)
    for p in data["population"]:
        versions = population[p["rank"]]
        check(
            p["version"] not in versions and 0 <= p["outside"] <= p["active"] and p["active"] > 0,
            "COHORT",
        )
        versions[p["version"]] = p
    check(sum(p["active"] for p in data["population"]) == data["selected_instances"], "ROOT_COUNT")
    check(sorted(population) == list(range(1, min(data["active_templates"], 5) + 1)), "RANKS")
    check(all(r["rank"] in population for r in selected), "UNKNOWN_RANK")
    counters, attempts = match(selected, wal, left, cut, deliveries)
    for r in selected:
        check(counters[r["visit"]]["readback_checked"] == writes[r["visit"]], "READBACK_COUNT")
    for r in rows:
        measure(r, counters[r["visit"]], attempts[r["visit"]], left, cut)
    for r in extra:
        check(r["paired"], "HISTORICAL_VISIT")
        counts = counters[r["visit"]]
        for k in ("plans", "retries", "owner_resumes"):
            counts.pop(k, None)
        r.update(counts=counts, recent=False, cancelled=False, state="CLOSED", duration=None)
    templates = []
    details = []
    groups = grouped(selected, "rank")
    for rank, cohorts in sorted(population.items()):
        items = groups[rank]
        definition = f"t{rank}"
        nodes = grouped(items, "node")
        names = {node: f"n{i}" for i, node in enumerate(nodes, 1)}

        def breakdown(subset):
            return [
                dict(node=names[n], metrics=summarize(bucket))
                for n, bucket in grouped(subset, "node").items()
            ]

        versions = []
        tasks = grouped(items, "version")
        for version in sorted(tasks.keys() | cohorts.keys()):
            subset = tasks[version]
            cohort = cohorts.get(version, {"active": 0, "outside": 0})
            recent = {r["root"] for r in subset if r["recent"]}
            check(len(recent) + cohort["outside"] == cohort["active"], "ROOT_COUNT")
            versions.append(
                dict(
                    schema="wti.cohort/0.1",
                    version=version,
                    metrics=summarize(subset, active=cohort["active"]),
                    nodes=breakdown(subset),
                )
            )
            if timelines:
                for path in grouped((r for r in subset if "attempts" in r), "root").values():
                    start = min(r["start_us"] for r in path)
                    details.append(
                        dict(
                            schema="wti.timeline/0.1",
                            instance_ref=f"r{len(details) + 1}",
                            definition_key=definition,
                            version=version,
                            model_requests=None,
                            tokens=None,
                            tool_errors=None,
                            visits=[
                                dict(
                                    node=names[r["node"]],
                                    enter_ms=(r["start_us"] - start) / 1000,
                                    duration_ms=r["duration"] / 1000
                                    if r["duration"] is not None
                                    else None,
                                    window_wait_us=r["counts"]["wait_us"],
                                    attempts=r["attempts"],
                                )
                                for r in sorted(path, key=lambda r: r["start_us"])
                            ],
                        )
                    )
        templates.append(
            dict(
                definition_key=definition,
                metrics=summarize(items, active=sum(p["active"] for p in cohorts.values())),
                nodes=breakdown(items),
                versions=versions,
            )
        )
    return dict(
        schema="wti.hotspots/0.1",
        days=days,
        cut_us=cut,
        active_templates=data["active_templates"],
        active_instances=data["active_instances"],
        evidence=dict(trace="NATIVE_UNSEALED", source_coverage="BEST_EFFORT", complete=False),
        totals=summarize(selected, active=data["selected_instances"]),
        templates=templates,
        timelines=details,
    )
