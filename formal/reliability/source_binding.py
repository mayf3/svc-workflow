"""Restricted structural adapter for this reviewed Rust/SQL slice.

This is not a Rust compiler or PostgreSQL refinement checker. Complete active
function bodies are matched as tokens, with only the inspected SQL slots
abstracted. Actual arithmetic slots are parsed, evaluated, and translated to
Lean definitions whose equalities to the proved model are kernel checked.
"""
from __future__ import annotations

import json
from pathlib import Path
import re

OUTBOX = "src/store/postgres/outbox.rs"
OWNER = "src/store/postgres/workflow_instance_repository/owner_obligation/reconcile.rs"
MAIN = "src/main.rs"
SOURCE_PATHS = (OUTBOX, OWNER, MAIN)
I32_MAX = 2147483647
PAGE_LIMIT = 64
BOUNDARIES = [-2147483648, -2, -1, 0, 8, 9, 1023, 2147483646, 2147483647]


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def rust_tokens(source: str) -> list[str]:
    """Tokenize the supported Rust surface; comments/strings cannot be code."""
    out: list[str] = []
    pos = 0
    while pos < len(source):
        if source[pos].isspace():
            pos += 1
        elif source.startswith("//", pos):
            end = source.find("\n", pos)
            pos = len(source) if end < 0 else end
        elif source.startswith("/*", pos):
            depth = 1
            pos += 2
            while depth and pos < len(source):
                if source.startswith("/*", pos):
                    depth += 1
                    pos += 2
                elif source.startswith("*/", pos):
                    depth -= 1
                    pos += 2
                else:
                    pos += 1
            require(depth == 0, "unterminated Rust comment")
        else:
            match = re.match(r'''"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'|[A-Za-z_][A-Za-z_0-9]*|[0-9]+|::|->|=>|&&|\|\||>=|<=|!=|==|[^\s]''', source[pos:])
            require(match is not None, "unsupported Rust token")
            out.append(match.group())
            pos += len(match.group())
    return out


def matching(tokens: list[str], start: int) -> int:
    pair = {"(": ")", "[": "]", "{": "}"}
    require(tokens[start] in pair, "expected delimiter")
    stack = [pair[tokens[start]]]
    for pos in range(start + 1, len(tokens)):
        token = tokens[pos]
        if token in pair:
            stack.append(pair[token])
        elif token in pair.values():
            require(stack and stack.pop() == token, "mismatched Rust delimiters")
            if not stack:
                return pos
    raise ValueError("unterminated Rust delimiter")


def function_body(tokens: list[str], name: str) -> list[str]:
    positions = [i for i in range(len(tokens) - 1) if tokens[i:i + 2] == ["fn", name]]
    require(len(positions) == 1, f"expected exactly one function {name}")
    pos = positions[0]
    require(tokens[:pos].count("{") == tokens[:pos].count("}"), f"{name} must be top-level")
    require(not {"cfg", "cfg_attr"}.intersection(tokens[:pos]),
            f"conditional compilation before {name} is outside the adapter")
    start = tokens.index("{", pos)
    return tokens[start + 1:matching(tokens, start)]


def split_arguments(tokens: list[str]) -> list[list[str]]:
    result: list[list[str]] = []
    start = pos = 0
    while pos < len(tokens):
        if tokens[pos] in ("(", "[", "{"):
            pos = matching(tokens, pos)
        elif tokens[pos] == ",":
            result.append(tokens[start:pos])
            start = pos + 1
        pos += 1
    if start < len(tokens):
        result.append(tokens[start:])
    return result


def sql_tokens(sql: str) -> list[str]:
    pattern = re.compile(r"\s+|'(?:''|[^'])*'|\$[0-9]+|[A-Za-z_][A-Za-z_0-9]*|[0-9]+|::|=>|<>|>=|<=|!=|[(),.=+<>*]")
    result: list[str] = []
    pos = 0
    while pos < len(sql):
        match = pattern.match(sql, pos)
        require(match is not None, "unsupported SQL token (including comments)")
        token = match.group()
        if not token.isspace():
            result.append(token if token.startswith("'") else token.lower())
        pos = match.end()
    return result


class Expression:
    """Only integer literals, one counter, casts, +, LEAST/GREATEST/POWER."""

    def __init__(self, tokens: list[str]):
        self.tokens, self.pos = tokens, 0

    def eat(self, value: str) -> None:
        require(self.pos < len(self.tokens) and self.tokens[self.pos] == value,
                f"expected arithmetic token {value}")
        self.pos += 1

    def primary(self):
        require(self.pos < len(self.tokens), "incomplete arithmetic expression")
        token = self.tokens[self.pos]
        self.pos += 1
        if token.isdigit():
            result = ["literal", int(token)]
        elif token == "attempt_count":
            result = ["counter"]
        elif token == "(":
            result = self.addition()
            self.eat(")")
        elif token in ("least", "greatest", "power"):
            self.eat("(")
            left = self.addition()
            self.eat(",")
            right = self.addition()
            self.eat(")")
            result = [token, left, right]
        else:
            raise ValueError(f"unsupported arithmetic identifier {token}")
        while self.pos < len(self.tokens) and self.tokens[self.pos] == "::":
            self.pos += 1
            require(self.pos < len(self.tokens) and self.tokens[self.pos] in ("int", "bigint"),
                    "unsupported arithmetic cast")
            result = ["cast", self.tokens[self.pos], result]
            self.pos += 1
        return result

    def addition(self):
        result = self.primary()
        while self.pos < len(self.tokens) and self.tokens[self.pos] == "+":
            self.pos += 1
            result = ["add", result, self.primary()]
        return result

    def parse(self):
        result = self.addition()
        require(self.pos == len(self.tokens), "unconsumed arithmetic tokens")
        return result


def evaluate(tree, counter: int) -> int:
    op = tree[0]
    if op == "counter":
        return counter
    if op == "literal":
        return tree[1]
    if op == "cast":
        value = evaluate(tree[2], counter)
        bits = {"int": 32, "bigint": 64}[tree[1]]
        require(-(2 ** (bits - 1)) <= value < 2 ** (bits - 1), "adapter cast overflow")
        return value
    left, right = evaluate(tree[1], counter), evaluate(tree[2], counter)
    if op == "add":
        return left + right
    if op == "least":
        return min(left, right)
    if op == "greatest":
        return max(left, right)
    require(op == "power" and 0 <= right <= 63, "unsafe adapter POWER evaluation")
    return left ** right


def expected_arithmetic() -> dict:
    increment = ["add", ["cast", "bigint", ["counter"]], ["literal", 1]]
    exponent = ["least", ["greatest", increment, ["literal", 0]], ["literal", 10]]
    counter = ["cast", "int", ["least", increment, ["literal", I32_MAX]]]
    delay = ["least", ["power", ["literal", 2], exponent], ["literal", 600]]
    return dict(counter=counter, exponent=exponent, delay=delay, increment=increment)


def update_parts(sql: str, permanent: bool) -> dict:
    tokens = sql_tokens(sql)
    require(tokens[:3] == ["update", "workflow_outbox", "set"], "wrong update target")
    where = tokens.index("where")
    require(tokens[where:] == sql_tokens(
        "WHERE outbox_id=$1 AND delivered_at IS NULL AND outbox_kind <> 'CROSS_WORKFLOW_WAKE'"),
            "failure settlement predicate changed")
    fields = {}
    for assignment in split_arguments(tokens[3:where]):
        require(len(assignment) >= 3 and assignment[1] == "=", "invalid SET field")
        require(assignment[0] not in fields, "duplicate SET field")
        fields[assignment[0]] = assignment[2:]
    require(set(fields) == ({"attempt_count", "last_error", "dead_lettered_at"}
                            if permanent else {"attempt_count", "next_attempt_at", "last_error", "dead_lettered_at"}),
            "failure settlement write set changed")
    require(fields["last_error"] == ["$2"], "last_error binding changed")
    parsed = {"counter": Expression(fields["attempt_count"]).parse()}
    if permanent:
        require(fields["dead_lettered_at"] == sql_tokens("now()"), "permanent dead letter changed")
    else:
        due = fields["next_attempt_at"]
        prefix = sql_tokens("now() + make_interval(secs =>")
        require(due[:len(prefix)] == prefix and due[-1:] == [")"], "retry timestamp wrapper changed")
        parsed["delay"] = Expression(due[len(prefix):-1]).parse()
        case = fields["dead_lettered_at"]
        prefix = sql_tokens("CASE WHEN $3::int IS NOT NULL AND")
        suffix = sql_tokens(">= $3 THEN now() ELSE dead_lettered_at END")
        require(case[:len(prefix)] == prefix and case[-len(suffix):] == suffix,
                "retry cap or no-cap retention branch changed")
        parsed["increment"] = Expression(case[len(prefix):-len(suffix)]).parse()
    expected = expected_arithmetic()
    for name, value in parsed.items():
        require(value == expected[name], f"SQL {name} AST differs from the proved arithmetic")
    return parsed


def single_sql_query(body: list[str]) -> tuple[str, list[str]]:
    hits = [i for i in range(len(body) - 4) if body[i:i + 4] == ["sqlx", "::", "query", "("]]
    require(len(hits) == 1, "expected one active failure-settlement SQL query")
    index = hits[0] + 4
    require(body[index].startswith('"') and
            (body[index + 1] == ")" or body[index + 1:index + 3] == [",", ")"]),
            "SQL must be one direct literal (with optional trailing comma)")
    skeleton = body.copy()
    skeleton[index] = "@ARITHMETIC_SQL"
    return json.loads(body[index], strict=False), skeleton


PHASES = [
    ("actor_mismatches", "stop_actor_mismatches", "rows", "cursor", "query_as",
     "|after| sqlx::query_as(SQL).bind(actor).bind(after).fetch_all(pool)",
     "|row: &(Uuid,Uuid,Option<Uuid>,bool)| row.0", "$2", "i.intent_id"),
    ("retirements", "cleanup_retired", "candidates", "&mut cursor.retirements", "query_as",
     "|after| sqlx::query_as(SQL).bind(after).fetch_all(pool)",
     "|row: &(Uuid,Uuid)| row.0", "$1", "i.intent_id"),
    ("retired_children", "cleanup_retired", "children", "&mut cursor.retired_children", "query_as",
     "|after| sqlx::query_as(SQL).bind(actor).bind(after).fetch_all(pool)",
     "|row: &(Uuid,Uuid)| row.1", "$2", "i.intent_id"),
    ("pending", "reconcile_pending_inner", "ids", "&mut cursor.pending", "query_scalar",
     "|after| sqlx::query_scalar(SQL).bind(after).fetch_all(pool)",
     "|id: &Uuid| *id", "$1", "intent_id"),
]


def page_calls(body: list[str]) -> list[tuple[int, int, list[list[str]]]]:
    result = []
    depth = 0
    for pos, token in enumerate(body):
        if token == "{":
            depth += 1
        elif token == "}":
            depth -= 1
        elif token == "page" and body[pos + 1:pos + 2] == ["("]:
            require(depth == 0, "page call must be an active top-level phase statement")
            end = matching(body, pos + 1)
            require(body[end + 1:end + 5] == [".", "await", "?", ";"], "page error propagation changed")
            result.append((pos, end, split_arguments(body[pos + 2:end])))
    return result


def producer_block(main: list[str]) -> list[str]:
    anchor = rust_tokens("let state = AppState::new(pool.clone(), &config);")
    starts = [i + len(anchor) for i in range(len(main)) if main[i:i + len(anchor)] == anchor]
    require(len(starts) == 1 and main[starts[0]] == "{", "producer must be directly after AppState creation")
    start = starts[0]
    require(main[:start].count("{") == main[:start].count("}"),
            "producer must be an active top-level main block")
    end = matching(main, start)
    require(main[end + 1:end + 3] == ["let", "app"], "unexpected producer control-flow wrapper")
    block = main[start + 1:end]
    expected = rust_tokens('''
      let actor = state.workflow_policy_actor_principal_id;
      let producer_pool = pool.clone();
      let admission_client = state.admission_client.clone();
      tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(2));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut cursor = svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::reconcile::ReconcileCursor::default();
        loop {
          tick.tick().await;
          let gate = AdmissionGate::new(admission_client.as_ref()).with_pool(Some(&producer_pool));
          if let Err(error) = svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::reconcile::reconcile_configured_with_cursor(&producer_pool,actor,gate,&mut cursor).await {
            tracing::warn!(code=%error.code,"owner obligation producer deferred");
          }
        }
      });
    ''')
    require(block == expected, "active producer block/cursor lifetime differs from the model adapter")
    require(main.count("reconcile_configured_with_cursor") == 1 and "reconcile_configured" not in main,
            "unexpected additional producer call")
    return block


def top_level_positions(tokens: list[str], value: str) -> list[int]:
    result, depth = [], 0
    for i, token in enumerate(tokens):
        if token == "{":
            depth += 1
        elif token == "}":
            depth -= 1
        elif token == value and depth == 0:
            result.append(i)
    return result


def extract_sources(sources: dict[str, str]) -> dict:
    tokens = {path: rust_tokens(sources[path]) for path in SOURCE_PATHS}
    skeletons, opaque_predicates, parsed_updates = {}, {}, {}
    for name, permanent in [("mark_attempt_failed", False), ("mark_dead_lettered", True)]:
        body = function_body(tokens[OUTBOX], name)
        sql, skeletons[name] = single_sql_query(body)
        parsed_updates[name] = update_parts(sql, permanent)

    helper = function_body(tokens[OWNER], "page")
    expected_helper = rust_tokens('''
      let mut rows = query(*cursor).await.map_err(storage)?;
      if rows.is_empty() && cursor.is_some() {
        rows = query(None).await.map_err(storage)?;
      }
      *cursor = rows.last().map(key);
      Ok(rows)
    ''')
    require(helper == expected_helper, "complete page helper differs from the two-read transition")
    skeletons["page"] = helper
    phase_functions = {entry[1] for entry in PHASES}
    test_marker = rust_tokens("#[cfg(test)]")
    test_starts = [i for i in range(len(tokens[OWNER])) if tokens[OWNER][i:i + len(test_marker)] == test_marker]
    production = tokens[OWNER][:test_starts[0]] if test_starts else tokens[OWNER]
    require(sum(production[i:i + 2] == ["page", "("] for i in range(len(production) - 1)) == 4,
            "unexpected or hidden production page call")
    bodies = {name: function_body(tokens[OWNER], name) for name in phase_functions}
    skeletons.update({name: body.copy() for name, body in bodies.items()})
    calls = {name: page_calls(body) for name, body in bodies.items()}
    require(sum(map(len, calls.values())) == 4, "expected all four active phase page calls")
    phase_results = []
    for phase, function, variable, cursor, method, closure, key, parameter, column in PHASES:
        body = bodies[function]
        matching_calls = [call for call in calls[function] if call[2][0] == rust_tokens(cursor)]
        require(len(matching_calls) == 1, f"{phase}: cursor does not bind one active page call")
        start, end, args = matching_calls[0]
        require(len(args) == 3, f"{phase}: page argument count changed")
        strings = [i for i, token in enumerate(args[1]) if token.startswith('"')]
        require(len(strings) == 1, f"{phase}: query must have one direct SQL literal")
        query_closure = args[1].copy()
        literal = query_closure[strings[0]]
        query_closure[strings[0]] = "SQL"
        require(query_closure == rust_tokens(closure), f"{phase}: query/bind/fetch closure changed")
        require(args[2] == rust_tokens(key), f"{phase}: wrong last-row cursor tuple/key")
        lets = [i for i in top_level_positions(body, "let") if i < start]
        require(lets and body[lets[-1] + 1] == variable and body[start - 1] == "=",
                f"{phase}: page is not the active variable initializer")
        loops = []
        for pos in top_level_positions(body, "for"):
            opening = body.index("{", pos)
            if body[opening - 2:opening] == ["in", variable] and pos > end:
                loops.append(pos)
        require(len(loops) == 1, f"{phase}: selected rows must feed the actual phase loop")
        sql = json.loads(literal, strict=False)
        parsed = sql_tokens(sql)
        suffix = sql_tokens(f"AND ({parameter}::uuid IS NULL OR {column}>{parameter}) ORDER BY {column} LIMIT {PAGE_LIMIT}")
        require(parsed[-len(suffix):] == suffix, f"{phase}: comparison/order/limit/parameter mismatch")
        opaque_predicates[phase] = parsed[:-len(suffix)]
        literal_positions = [i for i in range(start, end + 1) if body[i] == literal]
        require(len(literal_positions) == 1, f"{phase}: ambiguous active SQL slot")
        skeletons[function][literal_positions[0]] = "@PAGE_SQL:" + phase
        phase_results.append({"phase": phase, "function": function, "variable": variable,
                              "cursor_argument": cursor, "comparison": ">", "order": column,
                              "limit": int(parsed[-1]), "cursor_parameter": parameter,
                              "key_closure": key, "query_api": method,
                              "reads": "independent PgPool fetch_all calls"})

    for name in ["reconcile_configured", "reconcile_configured_with_cursor", "reconcile_pending"]:
        skeletons[name] = function_body(tokens[OWNER], name)
    cursor_marker = tokens[OWNER].index("ReconcileCursor")
    cursor_start = tokens[OWNER].index("{", cursor_marker)
    cursor_fields = tokens[OWNER][cursor_start + 1:matching(tokens[OWNER], cursor_start)]
    require(cursor_fields == rust_tokens('''
        actor_mismatches: Option<Uuid>, retirements: Option<Uuid>,
        retired_children: Option<Uuid>, pending: Option<Uuid>,
    '''), "four independent UUID cursors changed")
    skeletons["ReconcileCursor"] = cursor_fields
    main = function_body(tokens[MAIN], "main")
    fn_main = next(i for i in range(len(tokens[MAIN]) - 1) if tokens[MAIN][i:i + 2] == ["fn", "main"])
    require("cfg" not in tokens[MAIN][:fn_main], "conditional main is outside the adapter")
    skeletons["main_producer_block"] = producer_block(main)
    # Protect main's surrounding control flow too: a correct block after an
    # early return, or a later change to its runtime lifetime, is not conformance.
    skeletons["main"] = main
    return {"skeletons": skeletons, "opaque_predicates": opaque_predicates,
            "arithmetic": expected_arithmetic(), "actual_updates": parsed_updates,
            "phases": phase_results}


def to_lean_int(tree) -> str:
    op = tree[0]
    if op == "counter":
        return "a"
    if op == "literal":
        return str(tree[1])
    if op == "cast":
        return to_lean_int(tree[2])
    if op == "add":
        return f"({to_lean_int(tree[1])} + {to_lean_int(tree[2])})"
    require(op in ("least", "greatest"), "unsupported Int translation")
    return f"({'min' if op == 'least' else 'max'} {to_lean_int(tree[1])} {to_lean_int(tree[2])})"


def to_lean_nat(tree) -> str:
    if tree[0] == "literal":
        return str(tree[1])
    if tree[0] == "least":
        return f"(min {to_lean_nat(tree[1])} {to_lean_nat(tree[2])})"
    require(tree[0] == "power", "unsupported Nat translation")
    return f"((({to_lean_int(tree[1])} : Int).toNat) ^ (({to_lean_int(tree[2])} : Int).toNat))"


def generated_lean(observed: dict) -> str:
    # These definitions come from actual parsed SQL, not the expected AST.
    actual = observed["actual_updates"]["mark_attempt_failed"]
    counter, delay, increment = actual["counter"], actual["delay"], actual["increment"]
    exponent = delay[1][2]
    limit = observed["phases"][0]["limit"]
    return f'''import RetryArithmetic
import OwnerKeyset

namespace SvcWorkflow.Reliability.SourceBindings

def sqlCounter (a : Int) : Int := {to_lean_int(counter)}
def sqlExponent (a : Int) : Int := {to_lean_int(exponent)}
def sqlDelay (a : Int) : Nat := {to_lean_nat(delay)}
def sqlCapIncrement (a : Int) : Int := {to_lean_int(increment)}

def producerPage (cursor : Option Nat) (firstRead wrapRead : List Nat) : List Nat :=
  if OwnerKeyset.query {limit} cursor firstRead = [] ∧ cursor ≠ none
  then OwnerKeyset.query {limit} none wrapRead
  else OwnerKeyset.query {limit} cursor firstRead

def producerAdvance (cursor : Option Nat) (firstRead wrapRead : List Nat) : Option Nat :=
  (producerPage cursor firstRead wrapRead).getLast?

theorem sql_counter_matches_model (a : Int) : sqlCounter a = RetryArithmetic.nextCounter a := by rfl
theorem sql_exponent_matches_model (a : Int) :
    sqlExponent a = RetryArithmetic.clampedExponent a := by rfl
theorem sql_delay_matches_model (a : Int) : sqlDelay a = RetryArithmetic.delay a := by rfl
theorem sql_cap_comparison_matches_model (a cap : Int) :
    cap ≤ sqlCapIncrement a ↔ RetryArithmetic.capReached a cap := by rfl
theorem producer_selection_matches_two_read_model (cursor : Option Nat) (firstRead wrapRead : List Nat) :
    producerPage cursor firstRead wrapRead = OwnerKeyset.selected 64 cursor firstRead wrapRead := by rfl
theorem producer_advance_matches_two_read_model (cursor : Option Nat) (firstRead wrapRead : List Nat) :
    producerAdvance cursor firstRead wrapRead = OwnerKeyset.advance 64 cursor firstRead wrapRead := by rfl
theorem bound_counter_stays_i32 (a : Int) (h : RetryArithmetic.InI32 a) :
    RetryArithmetic.InI32 (sqlCounter a) := RetryArithmetic.full_i32_counter_remains_representable a h
theorem bound_delay_is_positive_and_capped (a : Int) :
    1 ≤ sqlDelay a ∧ sqlDelay a ≤ 600 := RetryArithmetic.delay_is_positive_and_capped a
theorem bound_page_has_at_most_sixty_four (cursor : Option Nat) (firstRead wrapRead : List Nat) :
    (producerPage cursor firstRead wrapRead).length ≤ 64 :=
  OwnerKeyset.selected_page_is_bounded 64 cursor firstRead wrapRead

end SvcWorkflow.Reliability.SourceBindings
'''


def check_sources(sources: dict[str, str], contract: dict) -> dict:
    require(contract["schema"] == "svc-reliability-structural-adapter/v1", "wrong adapter contract schema")
    observed = extract_sources(sources)
    require(observed["skeletons"] == contract["skeletons"],
            "complete active Rust function/control-flow skeleton changed")
    require(observed["opaque_predicates"] == contract["opaque_predicates"],
            "reviewed eligibility predicate/projection changed")
    actual = observed["actual_updates"]["mark_attempt_failed"]
    # The evaluator is bounded independently even for malformed source input.
    vectors = [{"before": a, "counter": evaluate(actual["counter"], a),
                "exponent": evaluate(actual["delay"][1][2], a),
                "delay": evaluate(actual["delay"], a)} for a in BOUNDARIES]
    return {"schema": "svc-reliability-source-binding/v1", "status": "PASS_SELECTED_SOURCE_BINDING",
            "actual_arithmetic_asts": observed["actual_updates"], "phase_bindings": observed["phases"],
            "checked_complete_bodies": sorted(observed["skeletons"]), "boundary_vectors": vectors,
            "generated_lean": generated_lean(observed),
            "limits": [
                "A restricted reviewed structural adapter, not a Rust/SQLx/PostgreSQL refinement proof.",
                "Cast-erasing mathematical translation applies to the database's signed-i32 input domain; separate Lean theorems establish bigint and persisted-int range safety.",
                "PostgreSQL UUID ordering is represented by order-preserving finite-universe ranks; SQL comparison, order, limit, bindings and tuple projection are checked.",
                "Eligibility/transaction/authorization predicates are protected by exact reviewed token context, not proved semantically here.",
                "Initial and optional wrap queries are independent read samples; progress requires target presence in both used samples and successful terminating queries.",
                "No wall-clock, deployment, arbitrary-restart fairness, or successful business-effect guarantee.",
            ]}


def read_sources(repository: Path) -> dict[str, str]:
    return {path: (repository / path).read_text() for path in SOURCE_PATHS}
