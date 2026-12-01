# Svc unattended reliability — independent review, 2026-12-01

## Decision and coordinates

**PASS for the bounded source repair.** No blocking defect was found in the
outbox arithmetic or four-phase per-item producer repair. The PostgreSQL
evidence supports the affected properties, not unconditional unattended
completion, a wall-clock bound, or production health.

```text
SPEC_GOVERNANCE_MODE = REVIEW
REVIEW_KIND = AFFECTED_CONTRACT
REVIEW_TARGET_HEAD = 1f27493d6b4026abc6fe285aebcde5d985b485dd
BASE_HEAD = ad24b568503c03266abdca9383be2a81b4661281
CURRENT_BASE_HEAD_AT_REVIEW = ad24b568503c03266abdca9383be2a81b4661281
REVIEWER_ID = ChatGPT /root/lean_alignment
AUTHOR_ID = ChatGPT /root/scheduler_code
AUTHOR_INDEPENDENCE = PASS
ASSURANCE_LEVEL = DURABLE
REVIEW_SCOPE = DELTA
SCOPE_REASON = Bounded arithmetic and producer traversal/error isolation repair.
AUTHORITY_REVIEW = PASS for the affected accepted Contracts
PRIMITIVE_BOUNDARY_REVIEW = PASS
CONTRACT_REVIEW = PASS with the representation and progress limits below
EVIDENCE_REVIEWABILITY = PASS
MANDATE_SCOPE_REVIEW = PASS
BASE_IMPACT = NONE
BLOCKERS = 0
SPEC_GAPS = 0 for this bounded source repair
MERGE_READY = YES for the delta with the separately restored authority sources
OPERATION_ALLOWED = NOT_APPLICABLE
```

The Owner authorized direct audit repairs; root delegated an independent review
and a persistent record. The reviewer did not author this implementation, edit
the author's checkout, connect to production, or perform deployment/recovery.
This record is not acceptance or a production mandate. The exact historical
authority restoration is a separate reviewed change; this review does not
invent missing acceptance artifacts. The directly affected authorities are
accepted `SVC_WORKFLOW_EXECUTION_CONTROL_V3` and
`SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3`, both allowing source implementation
and granting no production-apply authority.

## Outbox arithmetic

For signed 32-bit input a, widened arithmetic computes:

```text
next_counter = min(a + 1, INT_MAX)
exponent = min(max(a + 1, 0), 10)
retry_delay_seconds = min(2^exponent, 600)
```

The bigint increment is safe over the entire i32 input domain. Clamping the
exponent before POWER prevents the original overflow. Delay stays within one
and 600 seconds. For nonnegative a below INT_MAX, the increment is exact and
the delay matches the old mathematical capped exponential: 512 at a = 8,
600 at a >= 9. Negative counters cannot be assumed absent because the schema
has no nonnegative CHECK. They increment without being silently normalized
and use a finite one-second delay until the normal range is reached.

At INT_MAX the persisted count is **lower-bound telemetry**, not an exact
unbounded attempt count. The prose `attempt_count += 1` is exact only in the
unsaturated representable domain. This qualification is documented by the
author; saturation preserves capped retry behavior and avoids permanently
un-settleable rows. No reset or schema migration occurs.

Both failure settlement functions saturate safely. The cap comparison uses
the widened increment, so configured dead-letter detection still works at
INT_MAX. Calls without a dead-letter cap remain pending; payload, error and
delivered-state predicates are unchanged. Permanent/capped kick dead letters
retain payload and leave delivered_at null. Forum ordering, kind partitioning,
claim locking and channel-specific delivery policy are unchanged.

The real PostgreSQL tests cover INT_MIN, -2, -1, 0, 8, 9, 1023, INT_MAX-1 and
INT_MAX, and both counter-limit dead-letter paths. They query the persisted
counter/delay in the same transaction and check payload/error/status retention.

## Four bounded traversals and the real caller

| Phase | Keyset/order | Cursor key |
| --- | --- | --- |
| Actor mismatch | i.intent_id > after; ORDER BY i.intent_id LIMIT 64 | returned intent, tuple 0 |
| Retirement | i.intent_id > after; ORDER BY i.intent_id LIMIT 64 | returned intent, tuple 0 |
| Retired child cancellation | i.intent_id > after; ORDER BY i.intent_id LIMIT 64 | returned intent, tuple 1 |
| Pending materialization | intent_id > after; ORDER BY intent_id LIMIT 64 | returned intent |

All keys/orderings agree, including the child query whose first returned field
is the managed workflow ID. Each phase has its own cursor. `page` performs one
query, or one additional wrap query only after an empty tail. It returns at
most 64 rows and advances before item processing; a failed full page cannot
pin the next pass. There is no unbounded scan-until-success loop.

Across four phases, a configured pass has at most eight enumeration queries
and 256 selected item-processing positions. This bounds query count and rows,
not query-plan cost, transaction duration, or total SQL statements. An
enumeration failure remains an error, not automatic schema/outage recovery.

`src/main.rs:54–65` retains the cursor outside the two-second timer loop and
passes it on every tick. It survives a returned Err or skipped tick. A source
call-site search found this as the production caller. The compatibility APIs
deliberately start with a fresh cursor and do not independently promise
cross-call traversal progress.

For a finite stable set, successful enumerations advance strictly through
UUID order and wrap. Enough uninterrupted passes reach a tail item despite
permanent earlier item failures. A lower-key insertion is reached on wrap.
Finite membership at each instant is insufficient if arrivals indefinitely
extend the unvisited tail; arbitrary frequent restarts can repeatedly reset
the scan before its tail. These limits are explicit in the author's report.
The cursor is only a hint, not a durable responsibility/permission ledger.

## Partial failure and original atomic responsibility

Each selected item retains its own transaction. A per-item error is logged
with phase/intent, retained as an error result, and allows later selected items
to run. A completed pass that saw such an error returns Err; independent
successful items may already have committed. This does not claim all-or-none
atomicity for the batch. The guarantee is per-item after enumeration: a failed
phase enumeration can still end that phase/cleanup subroutine. Progress needs
successful enumeration and terminating dependency/transaction calls.

The complete `materialize` function is byte-identical to base (hash recorded
in the receipt). It retains the Domain fence and intent-row lock, configured
enabled AGENT policy actor/digest check, active-source recheck, and stable
`owner-auto:{intent}` receipt identity. Create/bind, managed relation, intent
state and final receipt keep their transaction/savepoint boundaries. A known
deterministic failure still rolls back business facts and records BLOCKED_KNOWN.
An unknown/storage error grants no new responsibility or key; subsequent passes
reread the durable state rather than assuming zero effects.

Stop/retirement retain locked source rechecks. Child cleanup retains the same
actor, `owner-cleanup:{intent}` key, hash and existing cancel transaction.
Continuing other items does not bypass their own guards. No deletion, actor
substitution, new responsibility identity or UNKNOWN reinterpretation appears.

## Executed evidence reviewed

The reviewer read actual author logs/return-code files, hashed them, inspected
the tests, and bound the frozen source. These are **author-executed results**,
not claimed independent reruns. They use a task-owned PostgreSQL 16 cluster at
loopback port 55432; Owner fixtures create isolated databases and outbox
fixtures use temporary tables.

| Suite | Observed result | Coverage |
| --- | --- | --- |
| Owner | 45 passed, 0 failed/ignored, exit 0; 144.68 s | Actor/source/receipt, concurrency, stop/cleanup and new real faults |
| Final outbox | 9 passed, 0 failed/ignored, exit 0; 0.31 s | Negative/high/INT_MAX arithmetic and retention/order/claim regressions |
| Final page helper | 1 passed, 0 failed/ignored, exit 0 | Empty start, single wrap, lower-key insertion and row bound |

The two-item fault occurs after real create/bind work. It leaves the failed
intent PENDING without child/receipt, commits the healthy later responsibility
once, and returns 503. The 65-item case counts actual attempts using a sequence
that survives rollback: 64 attempts on pass one, only item 65 on pass two,
then a newly admitted lower-key request on wrap. After fault removal and fresh
cursor/restart it finds exactly 66 conversions, 66 receipts and 66 MATERIALIZED
intents, without duplication.

This new failed-prefix fault test specifically exercises pending materialization.
The other three phases have shared-helper and direct key/guard review plus
existing actor/retirement/cleanup integration coverage. This record does not
claim a separate identical 65-item fault test for every phase. No redundant
rerun of all 45 tests was necessary to resolve a remaining review risk.

Commands, summaries, hashes, source bindings and original log locations are in
[`review.json`](../evidence/unattended-reliability-review-20261201/review.json).

## Lean impact and system boundary

All **14 inputs** of the fresh Wake receipt were compared to final reviewed
source: six model/verifier files and eight implementation/authority context
files. **None changed.** The proof receipt is bound to
`0c8eca195aafa54b8ae73a0050f26de4dd4fd9f3`; its result remains reusable for those
identical bytes after this delta.

This is an impact check, not a new theorem. Wake proofs cover different
functions and do not prove this arithmetic, traversal, producer fairness,
SQL/Rust refinement, deployment or business completion. No disconnected Lean
model was added. Final integration must retain the distinction between bounded
source/test conformance, unchanged conditional Wake proofs and runtime premises.
