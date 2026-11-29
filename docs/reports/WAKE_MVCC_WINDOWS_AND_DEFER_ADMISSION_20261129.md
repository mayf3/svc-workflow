# Wake / Due Feed MVCC windows and future defer admission — evidence record (2026-11-29)

Status: evidence and obligation record; **not Product Authority**. The bounded interpretation it supports is proposed in `docs/specs/SVC_WORKFLOW_WAKE_ALREADY_DUE_SEMANTICS_V1.md`. Owner decision directions recorded 2026-11-29: Decision 1 = B (already-due → durable ALREADY_DUE NoOp), Decision 2 = A (keep `CTR-DKC-004` absolute; no unverified concurrent exception), Decision 3 = deferred (future `SCHEDULER_DEFER` decides time semantics).

This record preserves the two reproduced counterexamples and the admission obligations so they are not lost when no production writer can currently reach them. It does not claim any production defect, deployment, or acceptance.

## 1. Current conclusion

Under the writer topology verified at candidate `a22a0180...` (see §5), no production path can produce a **not-yet-due** `DISPATCH_INTENT`:

- every activation is born due (`activation_at = initial_next_eligible_at = NOW()`);
- the only eligibility writer is Wake, writing `new = db_now` (transaction start, never future);
- the fact tables reject UPDATE/DELETE; `SCHEDULER_DEFER` has no production writer;
- concurrent Wake regressions are additionally blocked by the `VERSION_MISMATCH` guard evaluated before the due classification.

Consequence: the Wake Applied branch is unreachable today; every valid Wake lands in a NoOp (`ALREADY_DUE` for an otherwise valid active intent). Both MVCC windows and the ACC/DKC textual tension are **latent**: mechanically real (reproduced), currently unreachable. `CTR-DKC-004` guarantee 1 holds vacuously. The consumer fence (external WAE) dedupes by `nodeVisitId`, so an eligibility-key regression cannot mint a second attempt on a shared-ledger single-poller deployment — but production poller enablement and multi-replica topology are UNKNOWN, which is why Decision 2 stays at A.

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

## 4. Verification chain and binding

- Source head `a22a0180ebf0775d42f9e54f09eed33a2de9ed25`; 471 inputs, 469 byte-identical to the head, 2 test-only overlay files (`tests/visit_activation_v1/wake_receipts.rs` modified, `mvcc_commit_probe.rs` added).
- Test overlay SHA-256 `7640ea7c1036cbc10fd23eeefef91100d829885131c6f79445b8432034ab5912`; runner SHA-256 `8ba41d5d5c33d0226758578922e45d35c70d98315d2409dca0ca7cbbeeb67a25`; verifier SHA-256 `13977784b16f29f4d3f3890043ca6951d5815982656029a31d85c6f0cbffbbc9`; verified observations SHA-256 `b8913c9e84bc90d72ba6f1191d27730243c082a63fcbd0a3a64020d82e919c72`.
- PostgreSQL 16.16 (Homebrew), disposable loopback cluster; cargo/rustc 1.98.1. The runner strips `PG*`/`DATABASE_URL`/`TEST_DATABASE_URL` from the environment, verifies cluster ownership before writes, and asserts sources unchanged.
- Window-1 evidence hashes: stdout `4f72d20b478446ce65e287828eb29ac465cf46d1a7cdd2fb6eb2a82ffb6b4f0b`, PostgreSQL log `c186e6f87a713b53333d9d61063473e8e70358a4ed24d0e6bed6cbde007b95e5`, receipt `759cc8030b4fd48be8992eeba104ffb2a252c93fac14f1ed4f427eae4778dced`, test overlay `e099fe4ae4450ff94470bdfc058b8d4d2a0559d8ef6cc9ca68189ae929954553`, runner `19b47d05bc3445916384f437c9b34bb7f32f56f6157231949a614d0d30b6bc6b`.
- Window-2 evidence hashes: stdout `801d2c66c08cac61da7ab19dacad1ca9125a7f31fd9a75d0752cc0517a2c20ce`, PostgreSQL log `37d094ac97346fa8ce72906bd3c8e6eda2d8d0730faf81d7cb7ede9f3eed0b30`, receipt `e5b921a0e7e951381b5a5e7803aecdac442bfbe869fc467c4cbfdf86b8b17307`, source manifest `157a252ccc97478df2120f1f909ca5a916b55b92aad1b190edcfda23221eb44d`.
- HTTP 403 probe evidence: receipt `bf2c5b2334802264e19258f1891f7e393d40cf85e1b12ab6398da124ac1e71d0`, PostgreSQL log `c4b7817381cf28e6dde33e65672da70f640a302f6fd997844042b98fa0bd7eb6`, source manifest `31840edfa30944d74cdc7c562740cc0a7d9aa725bbac81c0e96f6a97c42314bc`.
- Independent-review artifacts: `REPORT.md` SHA-256 `c9a144a8555701efadb2d3e90a8eece07a974f7e7781269c889b3f8a3831ef61`; `REVIEW.md` SHA-256 `f261a80b1a3a356a1b0739898fb5a365f357e09f588028d8f721e6a68651c78c`.
- Original logs are retained in their local evidence bundles and are not copied into Git; the hashes above bind the exact files. Reproduction commands are in `formal/wake/README.md` (model) and `scripts/run_formal_regressions.py` (database).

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
