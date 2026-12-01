#!/usr/bin/env python3
"""Executed positive/negative controls for the restricted source adapter."""
from __future__ import annotations

import json
from pathlib import Path
import re
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import source_binding as binding


def replace_once(sources, path, old, new):
    assert old in sources[path], (path, "mutation anchor missing")
    result = dict(sources)
    result[path] = result[path].replace(old, new, 1)
    return result


def arithmetic_literal(sources, name):
    body = binding.function_body(binding.rust_tokens(sources[binding.OUTBOX]), name)
    start = next(i for i in range(len(body) - 4) if body[i:i + 4] == ["sqlx", "::", "query", "("])
    return body[start + 4]


def phase_literal(sources, phase):
    spec = next(entry for entry in binding.PHASES if entry[0] == phase)
    body = binding.function_body(binding.rust_tokens(sources[binding.OWNER]), spec[1])
    call = next(call for call in binding.page_calls(body) if call[2][0] == binding.rust_tokens(spec[3]))
    return next(token for token in call[2][1] if token.startswith('"'))


def change_sql(sources, path, literal, old, new):
    decoded = json.loads(literal, strict=False)
    assert old in decoded, (path, "SQL mutation anchor missing", old)
    return replace_once(sources, path, literal, json.dumps(decoded.replace(old, new, 1)))


def run(repository: Path) -> dict:
    sources = binding.read_sources(repository)
    contract = json.loads((ROOT / "binding-contract.json").read_text())
    binding.check_sources(sources, contract)
    positive = ["actual_source_passes"]
    normal = arithmetic_literal(sources, "mark_attempt_failed")
    reformatted = replace_once(sources, binding.OUTBOX, normal,
                              json.dumps(json.loads(normal, strict=False).replace(" ", "  ")))
    binding.check_sources(reformatted, contract)
    positive.append("SQL_whitespace_does_not_change_semantics")
    cases = []
    for name, old, new in [
        ("counter_without_widening", "attempt_count::bigint + 1", "attempt_count + 1"),
        ("counter_wrong_saturation", "2147483647", "2147483646"),
        ("exponent_clamped_only_after_POWER", "POWER(2, LEAST(GREATEST(attempt_count::bigint + 1, 0), 10))", "POWER(2, attempt_count::bigint + 1)"),
        ("negative_exponent_guard_removed", "GREATEST(attempt_count::bigint + 1, 0)", "attempt_count::bigint + 1"),
        ("exponent_upper_bound_changed", ", 10)", ", 11)"),
        ("delay_cap_changed", ", 600)", ", 601)"),
        ("no_cap_retention_changed", "ELSE dead_lettered_at END", "ELSE now() END"),
        ("delivered_row_guard_removed", "AND delivered_at IS NULL", "AND delivered_at IS NOT NULL"),
    ]:
        cases.append((name, change_sql(sources, binding.OUTBOX, normal, old, new)))
    permanent = arithmetic_literal(sources, "mark_dead_lettered")
    cases.append(("permanent_dead_letter_counter_overflow", change_sql(
        sources, binding.OUTBOX, permanent,
        "LEAST(attempt_count::bigint + 1, 2147483647)::int", "attempt_count + 1")))
    for phase, _, _, _, _, _, _, parameter, column in binding.PHASES:
        literal = phase_literal(sources, phase)
        for kind, old, new in [
            ("non_strict_keyset", f"{column}>{parameter}", f"{column}>={parameter}"),
            ("wrong_order", f"ORDER BY {column}", f"ORDER BY {column} DESC"),
            ("wrong_limit", "LIMIT 64", "LIMIT 65"),
        ]:
            cases.append((phase + ":" + kind,
                          change_sql(sources, binding.OWNER, literal, old, new)))
    for name, old, new in [
        ("child_cursor_uses_workflow_id", "|row: &(Uuid,Uuid)| row.1", "|row: &(Uuid,Uuid)| row.0"),
        ("retirement_reuses_pending_cursor", "&mut cursor.retirements", "&mut cursor.pending"),
        ("active_cursor_binding_swapped", ".bind(actor).bind(after).fetch_all(pool)", ".bind(after).bind(actor).fetch_all(pool)"),
        ("wrap_becomes_unbounded_loop", "if rows.is_empty() && cursor.is_some()", "while rows.is_empty() && cursor.is_some()"),
        ("cursor_never_advances", "*cursor = rows.last().map(key);", "*cursor = None;"),
        ("wrap_reads_old_cursor_again", "rows = query(None).await", "rows = query(*cursor).await"),
        ("active_phase_is_hidden_in_false_branch", "let ids: Vec<Uuid> = page", "if false { return Ok(Vec::new()); } let ids: Vec<Uuid> = page"),
    ]:
        cases.append((name, replace_once(sources, binding.OWNER, old, new)))
    cursor = re.search(r"let mut cursor = [^;]+;", sources[binding.MAIN]).group()
    moved = replace_once(sources, binding.MAIN, cursor, "")
    moved = replace_once(moved, binding.MAIN, "loop {", "loop {\n" + cursor)
    cases.append(("production_cursor_reset_each_tick", moved))
    cases.append(("production_uses_fresh_cursor_API", replace_once(
        sources, binding.MAIN, "reconcile_configured_with_cursor(&producer_pool,actor,gate,&mut cursor)",
        "reconcile_configured(&producer_pool,actor,gate)")))
    for path, function in [(binding.OUTBOX, "mark_attempt_failed"),
                           (binding.OWNER, "reconcile_pending_inner")]:
        declaration = re.search(r"(?m)^.*\basync fn " + function + r"\b.*$", sources[path]).group()
        cases.append(("conditional_compilation_disables_" + function, replace_once(
            sources, path, declaration, "#[cfg(any())]\n" + declaration)))
    state = "let state = AppState::new(pool.clone(), &config);"
    cases.append(("producer_hidden_after_return", replace_once(
        sources, binding.MAIN, state, "return Ok(());\n" + state)))
    hidden = replace_once(sources, binding.MAIN, state, state + "\nif false {")
    hidden = replace_once(hidden, binding.MAIN, "let app =", "}\nlet app =")
    cases.append(("producer_hidden_in_false_branch", hidden))
    bad = cases[0][1]
    for label, decoy in [
        ("comment_does_not_certify_bad_active_SQL", "/* correct unused SQL: " + normal + " */\n"),
        ("unused_constant_does_not_certify_bad_active_SQL", "const UNUSED_CORRECT_SQL: &str = " + normal + ";\n"),
    ]:
        sample = dict(bad)
        sample[binding.OUTBOX] = decoy + sample[binding.OUTBOX]
        cases.append((label, sample))
    negative = []
    for name, sample in cases:
        try:
            binding.check_sources(sample, contract)
        except ValueError as error:
            negative.append({"name": name, "rejected": True, "reason": str(error)})
        else:
            raise AssertionError("false PASS for negative control: " + name)
    return {"schema": "svc-reliability-source-binding-controls/v1", "status": "PASS",
            "positive_controls": positive, "negative_control_count": len(negative),
            "negative_controls": negative}


if __name__ == "__main__":
    print(json.dumps(run(ROOT.parents[1]), ensure_ascii=False, indent=2))
