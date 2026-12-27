#!/usr/bin/env python3
"""Compare two pinned executions against a separately reviewed finite contract.

The inputs are evidence, never code to execute. The command checks the requested
finite comparison, without issuing product approval or authenticating the caller.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys
from typing import NamedTuple


class Row(NamedTuple):
    must_pass: bool
    must_block: bool
    old: bool
    new: bool


class Summary(NamedTuple):
    blocked_case: bool = False
    served: bool = False
    violation: bool = False
    gain: bool = False
    debt: bool = False


def advance(s: Summary, row: Row) -> Summary:
    p, n, old, new = row
    violation = ((p and n) or (n and new) or (p and old and not new)
                 or (not p and not n and old != new))
    repaired = (p and not old and new) or (n and old and not new)
    return Summary(s.blocked_case or n, s.served or (p and new),
                   s.violation or violation, s.gain or repaired, s.debt or (p and not new))


def finish(s: Summary) -> tuple[str, bool]:
    if s.violation or not (s.blocked_case and s.served):
        return "rejected", False
    return ("strict" if s.gain else "equivalent"), not s.debt


def classify(rows: list[Row]) -> tuple[str, bool]:
    """Decision projection of PrimitiveCore.RuleEvolution, in the same field order."""
    state = Summary()
    for row in rows:
        state = advance(state, row)
    return finish(state)


def require(ok, msg):
    if not ok:
        raise ValueError(msg)


def exact(value, keys, label):
    require(isinstance(value, dict) and set(value) == set(keys), f"invalid {label} fields")


def token(value):
    return isinstance(value, str) and re.fullmatch(r"[a-zA-Z0-9_.:/-]+", value)


def hex_id(value, size):
    return isinstance(value, str) and bool(re.fullmatch(f"[a-f0-9]{{{size}}}", value))


def unique(pairs):
    obj = {}
    for key, value in pairs:
        require(key not in obj, "duplicate JSON member")
        obj[key] = value
    return obj


def read_bound(data, digest):
    require(hashlib.sha256(data).hexdigest() == digest, "artifact digest mismatch")
    return json.loads(data.decode("utf-8"), object_pairs_hook=unique)


def by_case(rows, fields):
    require(isinstance(rows, list) and rows, "case list missing or empty")
    index = {}
    for row in rows:
        exact(row, fields, "case")
        key = row["id"]
        require(token(key) and key not in index, "missing or repeated case id")
        require(hex_id(row["input_sha256"], 64), "invalid input digest")
        require(isinstance(row["effects"], list) and all(token(x) for x in row["effects"]),
                "effects must be ordered event identifiers")
        index[key] = row
    return index


def observations(run, plan, side, plan_digest, cases):
    fields = ["schema", "side", "plan_sha256", "revision", "adapter", "cases"]
    exact(run, fields + (["variant"] if "variants" in plan else []), "run")
    if "variants" in plan:
        require(run["variant"] == plan["variants"][side], f"{side} variant mismatch")
    require(run["schema"] == "rule-observation/v1" and run["side"] == side
            and run["plan_sha256"] == plan_digest and run["revision"] == plan[side]
            and run["adapter"] == plan["adapter"], f"{side} binding mismatch")
    items = by_case(run["cases"], ["id", "input_sha256", "allow", "effects", "cost"])
    require(items.keys() == cases.keys(), f"{side} missing or unexpected case")
    for key, item in items.items():
        require(item["input_sha256"] == cases[key]["input_sha256"], f"{side} input mismatch: {key}")
        require(type(item["allow"]) is bool, f"{side} missing decision: {key}")
        cost = item["cost"]
        require((cost is None and plan["cost_unit"] is None) or
                (type(cost) is int and cost >= 0 and plan["cost_unit"] is not None),
                f"{side} missing or invalid cost: {key}")
    return items


def compare(plan_bytes: bytes, baseline_bytes: bytes, candidate_bytes: bytes, *,
            plan_sha256: str, baseline_sha256: str, candidate_sha256: str) -> dict:
    plan = read_bound(plan_bytes, plan_sha256)
    fields = ["schema", "subject", "authority", "baseline", "candidate", "adapter", "cost_unit", "cases"]
    variants = isinstance(plan, dict) and "variants" in plan
    exact(plan, fields + (["variants"] if variants else []), "plan")
    if variants:
        exact(plan["variants"], ["baseline", "candidate"], "variants")
        require(all(token(v) for v in plan["variants"].values()), "invalid variant")
    same_entry = not variants or plan["variants"]["baseline"] == plan["variants"]["candidate"]
    require(plan["schema"] == "rule-comparison/v1" and token(plan["subject"])
            and token(plan["authority"]), "invalid comparison subject")
    require(all(hex_id(plan[k], 40) for k in ("baseline", "candidate", "adapter")),
            "full revision pins required")
    require(plan["cost_unit"] is None or token(plan["cost_unit"]), "invalid cost unit")
    cases = by_case(plan["cases"], ["id", "input_sha256", "obligation", "effects", "max_cost"])
    seen = set()
    for key, case in cases.items():
        label = case["obligation"]
        require(label in ("pass", "block", "preserve"), f"unknown obligation: {key}")
        cap = case["max_cost"]
        require(cap is None or (plan["cost_unit"] is not None and type(cap) is int and cap >= 0),
                f"invalid cost cap: {key}")
        require(case["input_sha256"] not in seen, "duplicate case input")
        seen.add(case["input_sha256"])
    old = observations(read_bound(baseline_bytes, baseline_sha256), plan, "baseline", plan_sha256, cases)
    new = observations(read_bound(candidate_bytes, candidate_sha256), plan, "candidate", plan_sha256, cases)
    rows, improvements, failures, debt, costs, effect_repairs = [], [], [], [], {}, []
    if not any(c["obligation"] == "block" for c in cases.values()):
        failures.append("no forbidden control")
    for key, case in cases.items():
        a, b = old[key], new[key]
        if same_entry and plan["baseline"] == plan["candidate"]:
            require(a["allow"] == b["allow"] and a["effects"] == b["effects"],
                    f"inconsistent replay of same revision and entry: {key}")
        label = case["obligation"]
        row = Row(label == "pass", label == "block", a["allow"], b["allow"])
        rows.append(row)
        if row.must_pass and not row.new:
            debt.append(key)
            if row.old:
                failures.append(f"lost success: {key}")
        if row.must_block and row.new:
            failures.append(f"forbidden acceptance: {key}")
        if label == "preserve" and (row.old != row.new or a["effects"] != b["effects"]):
            failures.append(f"unreviewed change: {key}")
        if (row.must_pass and row.new and not row.old) or (row.must_block and row.old and not row.new):
            improvements.append(key)
        if b["effects"] != case["effects"]:
            failures.append(f"effect mismatch: {key}")
        elif label != "preserve" and a["effects"] != b["effects"]:
            effect_repairs.append(key)
        if plan["cost_unit"] is not None:
            costs[key] = b["cost"] - a["cost"]
        if case["max_cost"] is not None and b["cost"] > case["max_cost"]:
            failures.append(f"budget exceeded: {key}")
    if not any(r.must_pass and r.new for r in rows):
        failures.append("no served positive control")
    verdict, full = classify(rows)
    # Check the driver against the set criterion on the ORIGINAL observations.
    # This covers arbitrary list lengths, including a skipped or misprojected row.
    positives = {k for k in cases if cases[k]["obligation"] == "pass"}
    negatives = {k for k in cases if cases[k]["obligation"] == "block"}
    unchanged = cases.keys() - positives - negatives
    before = {k for k in cases if old[k]["allow"]}
    after = {k for k in cases if new[k]["allow"]}
    ok = bool(negatives and positives & after and not negatives & after
              and before & positives <= after and before & unchanged == after & unchanged)
    gains = ((after - before) & positives) | ((before - after) & negatives)
    expected = ("strict" if gains else "equivalent") if ok else "rejected"
    require(verdict == expected and full is (ok and positives <= after)
            and set(debt) == positives - after and set(improvements) == gains,
            "inconsistent decision projection")
    return {
        "schema": "rule-comparison-result/v1", "subject": plan["subject"], "authority": plan["authority"],
        "baseline": plan["baseline"], "candidate": plan["candidate"], "adapter": plan["adapter"],
        "variants": plan.get("variants"), "comparison": "same-entry" if same_entry else "cross-variant",
        "pins": {"plan": plan_sha256, "baseline": baseline_sha256, "candidate": candidate_sha256},
        "scope": "FROZEN_CASES_ONLY", "case_count": len(rows), "decision_verdict": verdict,
        "decision_obligations_met": full, "corrected_decisions": improvements, "corrected_effects": effect_repairs,
        "unserved": debt, "failures": failures, "cost_unit": plan["cost_unit"], "cost_delta": costs,
        "contract_met": full and not failures,
        "product_acceptance": "UNKNOWN",
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("plan", "baseline", "candidate"):
        parser.add_argument("--" + name, type=Path, required=True)
        parser.add_argument("--" + name + "-sha256", required=True,
                            help="digest fixed by an independent source")
    parser.add_argument("--require-strict", action="store_true",
                        help="also require an independently labelled decision error to be corrected")
    parser.add_argument("--require-revision-gain", action="store_true",
                        help="require strict improvement between commits at the same declared entry")
    args = parser.parse_args(argv)
    try:
        report = compare(args.plan.read_bytes(), args.baseline.read_bytes(), args.candidate.read_bytes(),
                         plan_sha256=args.plan_sha256, baseline_sha256=args.baseline_sha256,
                         candidate_sha256=args.candidate_sha256)
    except (OSError, ValueError, RecursionError) as error:
        print(json.dumps({"contract_met": False, "decision_verdict": "UNKNOWN", "error": str(error)}))
        return 2
    print(json.dumps(report, sort_keys=True, indent=2))
    if args.require_revision_gain:
        if report["comparison"] != "same-entry" or report["baseline"] == report["candidate"]:
            return 1
    strict = args.require_strict or args.require_revision_gain
    return 0 if report["contract_met"] and (not strict or report["decision_verdict"] == "strict") else 1


if __name__ == "__main__":
    sys.exit(main())
