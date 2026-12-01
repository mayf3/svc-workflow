# Bounded unattended reliability repair — 2026-12-01

## Mandate and authority

Owner explicitly requested direct fixes and optimization after the read-only workflow audit. Root delegated these source repairs. No deployment, production database, secret, grant, or original-checkout changes are included.

- Base: `ad24b568503c03266abdca9383be2a81b4661281`.
- Branch: `codex/workflow-svc-reliability-20261201`.
- Route: REUSE / BRIEF / DURABLE / IMPLEMENTATION. Governance adoption is accepted in the base.
- Authorities: `SVC_WORKFLOW_EXECUTION_CONTROL_V3` (bounded exponential backoff and correctness-path retention) and `SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3` (durable unique responsibilities, transaction-bound receipts, known versus unknown failures), at the exact base above.
- Missing parent-document paths are an independently tracked authority-restoration issue. This repair does not rewrite or weaken any business contract.

## Defects and repair

The original retry expression clamps only the result of `POWER`, after the exponent may already have overflowed. Its 32-bit counter increment can also overflow. Both retry settlement paths now widen increment arithmetic and saturate the stored counter at INT_MAX. The exponent is bounded to [0, 10] before evaluation; the existing 600-second cap remains.

There is no database non-negative CHECK on the original counter. Legacy negative values therefore increment normally and remain observable; they use a finite one-second retry delay. At INT_MAX the counter becomes a lower-bound telemetry value. No reset, migration, artificial success, or payload/error loss is introduced. Existing configured retry caps and dead-letter decisions are retained.

An item-level storage error previously aborted the remaining producer batch. Each actor-mismatch, retirement, retired-child cancellation, and pending materialization item now retains its independent transaction and records its error while allowing later items to run. The pass still returns an error. Existing actor/source checks, stable receipt keys, terminal states, and rollback semantics remain authoritative.

Always selecting the same oldest 64 candidates would still starve item 65 when all 64 fail. The real producer now retains four separate UUID keyset cursors across ticks. Each phase selects at most 64 candidates; an empty tail permits exactly one wrap query. The cursor advances before item processing. It is only a traversal hint, never a second responsibility ledger. No business state or retry timestamp is changed to implement fairness, and no unbounded scan loop is added.

The compatibility single-pass APIs use a fresh cursor. Production uses `reconcile_configured_with_cursor` with the cursor allocated outside its tick loop.

## Limits and premises

Progress past a failed prefix assumes the producer continues running for enough bounded passes, each query/transaction finishes, and the candidate set is finite over the traversal interval (or arrivals do not indefinitely postpone wrap). A lower-key insertion is revisited on wrap. A restart resets traversal safely because the database and stable receipts remain authoritative; this is **not durable fairness under arbitrarily frequent restarts**. These changes do not establish total unattended completion or repair unrelated Core/authority/release gaps.

## Validation

All PostgreSQL execution uses a task-owned PostgreSQL 16 cluster on loopback port 55432. Each Owner test creates its own isolated database. No service was connected to production.

- `cargo test --offline --locked --lib store::postgres::outbox::regression_tests -- --test-threads=1 --nocapture`: 9 passed, 0 failed, 0 ignored. Covers retained payload/reason, retry caps, due-row rechecks/locks, kind partitioning, backoff ordering, high exponents, and INT_MAX settlement. The final 9-test repetition also covers INT_MIN, -2, and -1 and passed (0.31 seconds).
- `cargo test --offline --locked --test 46_owner_obligations -- --test-threads=1 --nocapture`: **45 passed, 0 failed, 0 ignored**, 144.68 seconds. Includes actual actor/source/receipt guards, concurrency, retire/cleanup, and the new real failure-injection cases.
- New two-item regression injects a PostgreSQL error after actual create/bind work. The failing item rolls back to PENDING with no receipt/child while the later responsibility materializes once.
- New 65-item regression makes the first 64 real responsibilities fail after create/bind, verifies exactly 64 attempted transactions via a PostgreSQL sequence, and observes the 65th materialize on the second pass. A real newly admitted low-key request is found on the next wrap. Attempts remain bounded, all 64 failures retain their original responsibility, and recovery plus a fresh cursor produces exactly 66 unique conversions and receipts with no duplicates.
- `cargo test --offline --locked --lib page_empty_tail_wrap_is_bounded_and_preserves_low_key_insertions -- --test-threads=1 --nocapture`: **1 passed, 0 failed, 0 ignored**. Empty starts use one query; an empty tail permits exactly two; lower-key insertions are returned after wrap.
- `git diff --check`: passed. Existing unrelated compiler warnings were retained.

The original checkout and production are unchanged. This branch remains reviewable source work, not a deployment claim.
