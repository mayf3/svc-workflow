# Wake / Due Feed MVCC windows and future defer admission — evidence record (2026-11-29)

Status: evidence and obligation record; **not Product Authority**. The bounded interpretation it supports is proposed in `docs/specs/SVC_WORKFLOW_WAKE_ALREADY_DUE_SEMANTICS_V1.md`. Owner decision directions recorded 2026-11-29: Decision 1 = B (already-due → durable ALREADY_DUE NoOp), Decision 2 = A (keep `CTR-DKC-004` absolute; no unverified concurrent exception), Decision 3 = deferred (future `SCHEDULER_DEFER` decides time semantics).

This record preserves the two reproduced counterexamples and the admission obligations so they are not lost when no production writer can currently reach them. It does not claim any production defect, deployment, or acceptance.

## 1. Current conclusion

Under the writer topology verified at candidate `a22a0180...` (see §5), no production path can produce a **not-yet-due** `DISPATCH_INTENT`:

- every activation is born due (`activation_at = initial_next_eligible_at = NOW()`);
- the only eligibility writer is Wake, writing `new = db_now` (transaction start, never future);
- the fact tables reject UPDATE/DELETE; `SCHEDULER_DEFER` has no production writer;
- concurrent Wake regressions are additionally blocked by the `VERSION_MISMATCH` guard evaluated before the due classification.

Consequence, **under the inspected writer topology, lawful initial data (`initial_next_eligible_at = activation_at = NOW()` at creation), and a normally functioning database clock**: the Wake Applied branch is unreachable today; every valid Wake lands in a NoOp (`ALREADY_DUE` for an otherwise valid active intent). Both MVCC windows and the ACC/DKC textual tension are **latent**: mechanically real (reproduced), currently unreachable. `CTR-DKC-004` guarantee 1 holds vacuously. This is not a claim about arbitrary production database states: manual SQL, imported or restored historical rows with future timestamps, clock anomalies, and any future writer are outside the inspected premises and are covered only by the future-writer admission gate (`CTR-WDS-004`). The consumer fence (external WAE) dedupes by `nodeVisitId`, so an eligibility-key regression cannot mint a second attempt on a shared-ledger single-poller deployment — but production poller enablement and multi-replica topology are UNKNOWN, which is why Decision 2 stays at A.

## 2. Window 1 — lock wait across the due instant (2026-11-28)

Real Wake Rust, unmodified candidate; the future eligibility key is a labeled test fixture (`SCHEDULER_DEFER`), since no production writer can create one.

| Event | Database clock (UTC) |
|---|---|
| A holds the Instance row lock | experiment start |
| Wake transaction B start (`now()` = tx start) | 15:27:01.099645 |
| Feed returns the target while B waits | before A commit |
| A commit bracket | 15:27:05.169495 - 15:27:05.170167 |
| B acquires the lock, runs `SELECT now()::timestamptz` | 15:27:05.171 (wall) → returns 15:27:01.099645 |
| Target key (fixture) | 15:27:05.088521 |
| Result | HTTP 200 Applied; new eligibility = 15:27:01.099645; **returned key moved backward 3.988876 s**; version/Event/fact each +1; same-key replay unchanged |

Controls (3/3): already-due before the lock → `ALREADY_DUE`, zero deltas; still-future after the lock → Applied; crossed case → Applied with backward key. The `clock_timestamp()` variant for this window was a counterfactual computed from the measured post-lock wall clock, not an executed modified Wake (the evidence log labels it `post_lock_wall_clock_counterfactual`).

## 3. Window 2 — feed reads the old snapshot before Wake commit (2026-11-29)

Real Wake Rust via the real HTTP route; real due feed via `GET /internal/v1/dispatch-intents` with a real `REPEATABLE READ` snapshot and scheduler role check; a test-only AFTER INSERT trigger parks the Wake after the eligibility insert and before commit. Two clock variants.

| Variant | Wake tx start | clock sample | target key T | feed returned T while uncommitted | Wake commit | key after commit | regression |
|---|---|---|---|---|---|---|---|
| Native `now()` | 22:49:48.611529 | 22:49:48.611529 | 22:49:52.606040 | 22:49:52.684-685 | 22:49:52.692 | 22:49:48.611529 | **3.994511 s backward** |
| Post-lock `clock_timestamp()` (writer-only shadow) | 22:50:01.894360 | 22:50:01.896480 | 22:50:05.888282 | 22:50:05.967-968 | 22:50:05.978 | 22:50:01.896480 | **3.991802 s backward** |

Both controls (commit before T) show no backward move. The verifier re-checked every observation against the PostgreSQL statement log: 3 `SET TRANSACTION ISOLATION LEVEL REPEATABLE READ` + 3 due `SELECT` + 3 `COMMIT` per case, the parked INSERT blocking PIDs, park/resume `command_id`, and commit ordering (`resume < first commit < feed read #3`). 4/4 verifier pass, exit 0, 2026-11-29.

Field-semantics observation under the post-lock variant: `new_next_eligible_at` = wall sample `22:50:01.896480` while eligibility `created_at` = transaction start `22:50:01.894360`; the due feed's `updatedAt` follows `created_at` while `nextEligibleAt` follows the wall sample — a measured split. This is exactly the open Decision 3 question and is **not** a reason to change production now.

## 4. Verification chain, attribution, and retrievable evidence

Every execution is separately attributable; none borrows another run's coordinates. All runs used an owned disposable loopback PostgreSQL 16.16 (Homebrew) cluster, cargo 1.98.1, rustc 1.98.1.

| Run | When (local) | Source coordinate | Overlay | Result | Committed evidence | Raw logs (local bundle, hash-bound) |
|---|---|---|---|---|---|---|
| Historical execution | 2026-11-27 | execution checkout `c50ab2a`; 470-input manifest `8d9b0917…`, all 470 bytes match final head | none | codec 2/2, PG 17/17 | `docs/evidence/wake-formal-20261127/candidate/` (SHA `6b88f810…`) | `svc-wake-pr142-20261128.we8KZl/binding/` |
| Exact-head rerun | 2026-11-28 23:24-23:26 | clean checkout `a22a0180`; same manifest `8d9b0917…` | none | codec 2/2, PG 17/17 | `docs/evidence/wake-final-20261129/exact-head-rerun/` | `svc-wake-pr142-20261128.we8KZl/binding/candidate/` |
| HTTP 403 supplement | 2026-11-28 23:26-23:28 | `a22a0180` + test-only overlay; 469/470 inputs identical | `denial-observed-test-only.diff` | 1/1: one rejection-only audit, zero receipts, counts `[1,1,0]` | `docs/evidence/wake-final-20261129/denial-403/` | `svc-wake-pr142-20261128.we8KZl/binding/denial/` |
| Lock-wait window 1 | 2026-11-28 23:27 | `a22a0180` + test-only overlay; 470-input manifest `e062ad22…` | `lock-wait-test.overlay.diff` (`e099fe4a…`) | 3/3 | `docs/evidence/wake-final-20261129/lock-wait/` | `svc-wake-pr142-20261128.we8KZl/lock/run-1/` |
| MVCC window 2, run 1 (superseded) | 2026-11-29 06:48 | `a22a0180` + earlier overlay `b5132346…`, earlier runner `67496727…` | probe tests | 4/4; provenance only | run-1 receipt (superseded marker) | `svc-wake-pr142-final-20261129.NDfQsD/mvcc/run-1/` |
| MVCC window 2, run 2 (authoritative) | 2026-11-29 06:49-06:52 | `a22a0180` + overlay `7640ea7c…`; runner `8ba41d5d…`; verifier `13977784…` | probe tests | 4/4 verifier pass; both cross cases regress | `docs/evidence/wake-final-20261129/mvcc/` | `svc-wake-pr142-final-20261129.NDfQsD/mvcc/run-2/` |
| Final-head regression | 2026-11-29 08:43-08:46 | final head `56bbd1b`; same manifest `8d9b0917…` | none | codec 2/2, PG 17/17, sources unchanged | `docs/evidence/wake-final-20261129/final-head/` | `svc-wake-pr142-finalhead-20261129/` |

The manifest identity `8d9b0917…` across the historical execution, the exact-head rerun, and the final-head run is the byte-level statement that no code or compile input changed across those heads; the overlay runs carry their own manifests because a test file differed. `docs/evidence/wake-final-20261129/README.md` holds the full attribution, the hash table for the raw logs, and the reproduction commands; the committed runners are `run-lock.py`, `run-mvcc.py`, `run-observed-denial.py`, and `scripts/run_formal_regressions.py`. The raw PostgreSQL logs and stdout streams are not copied into Git; the table above plus the SHA-256 list in that README bind the exact local files, which are required for any future defer-regression execution.

Independent-review artifacts: `REPORT.md` SHA-256 `c9a144a8…`, `REVIEW.md` SHA-256 `f261a80b…` (local evidence bundle; not copied into Git).

## 5. Writer-topology evidence (candidate coordinates)

| Fact | Evidence |
|---|---|
| Activation creation writes `NOW()` for `activation_at` and `initial_next_eligible_at` | `src/store/postgres/workflow_instance_repository/activation_facts.rs:33-63` (SQL `:44-53`) |
| Only production eligibility writer is Wake, `new = db_now` | `activation_facts.rs:176-203` (SQL `:187-192`); sole call site `wake_transaction.rs:513`; `db_now` = `SELECT now()::timestamptz` at `wake_transaction.rs:451` |
| All activation creation goes through the same helper | `create_transaction/facts.rs:342`, `transition_transaction.rs:826`, `admin_recovery_repository/override_transaction.rs:487` |
| Fact tables reject UPDATE/DELETE | `migrations/0023_visit_activation_v1.sql:152-162`; function `migrations/0006_triggers_constraints.sql:45-52` |
| Migration triggers only assert; no migration inserts keys | `migrations/0030_composite_command_event_integrity.sql:143-144`, `migrations/0031_owner_obligation_workflows.sql:216-230` |
| No `SCHEDULER_DEFER` production writer | zero production occurrences; fixtures at `tests/28_visit_activation_v1.rs:654`, `tests/29_dispatch_intent_keyset.rs:247`, `tests/35_work_execution_class.rs:246`, `tests/authorized_actions_r4/coverage.rs:186`, `tests/visit_activation_v1/wake_receipts.rs:73`, `tests/visit_activation_v1/mvcc_commit_probe.rs:193` |

## 6. Consumer fence evidence (external, read-only)

- Sole due-feed consumer: `dsh-agent-core` WAE poller (`production-runtime/src/workflow-execution-runtime.js:255` → broker capability `workflow_dispatch_intents.list_ready` → svc `GET /internal/v1/dispatch-intents`). Checked at `production-dsh-agent-core` HEAD `1b24e267e6b7847c5626a5bfd123261fba0c7620` (`release/707-evicted-ranges`).
- Fence: per-`nodeVisitId` persistent one-attempt mint (`workflow-execution/src/ledger-admission.js:22-99`), identity triple asserted (`attempt-identity.js:27-56`), append-only `attempts.jsonl` with per-event fsync and parent-directory fsync (`ledger.js:247-259`), cross-process OwnerLock (`scheduler/src/store/lock.js`), write-ahead `delivery_started` before delivery (`engine.js:101-103`), no silent replay of UNKNOWN (`projection.js:52-56`), cursorless sweep per poll (`engine.js:325`).
- Boundaries (UNKNOWN, must not be read as verified): production poller last evidenced **disabled** (2026-10-20 release packet: `WORKFLOW_EXECUTION_POLLER_AGENT_ID` unset; wake 503 `poller_unconfigured`; enablement gated by `POLLER_WHO_OWNER_DECISION`); multi-replica/shared-volume topology unproven; exactly-once not claimed (at-most-once delivery + evidence-gated reconciliation; business idempotency remains svc receipts).

## 7. Future defer admission obligations

Before any production writer that can produce not-yet-due intents is enabled, all nine conditions in `SVC_WORKFLOW_WAKE_ALREADY_DUE_SEMANTICS_V1` §9 `CTR-WDS-004` MUST have executed evidence in that feature's authority record: (1) lock-wait-across-due window, (2) post-lock-to-commit window, (3) returned-key stability, (4) eligibility ordering and time-field semantics, (5) cursorless-sweep re-discovery, (6) persistent per-visit fence under concurrent delivery/restart/regression, (7) production poller enablement, (8) single-replica or shared-ledger deployment premise, (9) crash recovery and UNKNOWN boundary. This record is the obligation pointer; `CTR-DKC-004`'s existing "future defer authority must preserve guarantee 1" remains the normative source.

## 8. Regression-asset policy

The two counterexample experiments, overlays, runners, and verified observations are **retained** as future defer regression assets:

- lock-wait overlay `e099fe4a...` and runner `19b47d05...` under `svc-wake-pr142-20261128.we8KZl/lock/`;
- MVCC overlay `7640ea7c...`, runner `8ba41d5d...`, verifier `13977784...`, observations `b8913c9e...` under `svc-wake-pr142-final-20261129.NDfQsD/mvcc/`.

They are not deleted, not rewritten, and not promoted to production code. Any future defer PR should reuse them as its acceptance matrix.

## 9. Boundaries

- Feed response bodies are evidenced by harness stdout plus PostgreSQL statement-log ordering; PostgreSQL logs statements, not result sets. The harness binaries are SHA-bound and run against an owned cluster.
- Window 1's `clock_timestamp()` comparison is a counterfactual; window 2's variant is an executed writer-only clock shadow with production SQL unchanged.
- The future eligibility value in both experiments is a labeled test fixture; no production `SCHEDULER_DEFER` writer is claimed.
- No production database, service, scheduler state, or deployment was touched by any of this evidence.
