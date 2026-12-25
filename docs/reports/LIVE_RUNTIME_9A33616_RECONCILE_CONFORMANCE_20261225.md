# Conformance & Independent Review Report — Live Runtime `9a33616` / `8846416`

```text
SPEC_GOVERNANCE_MODE    = REVIEW + COMPLIANCE
REPOSITORY              = mayf3/svc-workflow
BASE_HEAD               = 9a2c191fc52c48ae8700fdf4251ea286c96b7b49
CANDIDATE_BRANCH        = fix/live-9a33616-runtime-reconcile-20261225
CANDIDATE_COMMIT        = 8846416 (tree af222f6c03c1bde6f7a85738f53c96bb83151464)
LIVE_8989_COMMIT        = 9a33616b8b866cf4addeb83bfdd5433cc3458704 (identical tree)
TREE_DIFF_9A33616_8846416 = EMPTY (0 bytes)
REVIEWER_ID             = independent-semantic-reviewer-subagent (9935ebb1)
VERDICT                 = FAIL
BLOCKER_COUNT           = 1
MERGE_READY             = NO
```

*(Note: This report is persisted on `docs/governance-closure-20261225` so that `fix/live-9a33616-runtime-reconcile-20261225` retains a 100% byte-identical Git tree to live `:8989` commit `9a33616`.)*

## 1. Per-File Verdict (`9a2c191..8846416`)

| File | Commit on `8846416` | Verdict | Summary |
|---|---|---|---|
| `src/store/postgres/outbox.rs` | `0518ff2` | `CONCERNS` | Adds `AND earlier.dead_lettered_at IS NULL` to `FORUM_EVENT` anti-overtake subquery and clears `dead_lettered_at = NULL` in `mark_delivered`. No current writer sets `dead_lettered_at` on `FORUM_EVENT`, but `SVC_WORKFLOW_EXECUTION_CONTROL_V3` Delta 3/4 scopes dead-lettering to `EXECUTION_KICK` only. |
| `src/store/postgres/responsibility_worker.rs` | `0518ff2` | `CONFORMS` | Adds `TERMINAL` node and stale-visit (`node_visit_id IS NOT NULL AND current_visit != node_visit_id`) fence before `take_over_timeout`, matching proposed `SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1` `CTR-FRC-002.3`. |
| `src/store/postgres/workflow_instance_repository/execution_escalation.rs` | `4d15452` + `8846416` | `CONFORMS` | Arms `TimerKind::HrEscalationSla` atomically on policy-created `OWNER_PENDING` cases, matching `assistance_transaction/write.rs:186` and proposed `SVC_WORKFLOW_TIMER_ESCALATION_V1` `CTR-WTE-001`. |
| `src/store/postgres/workflow_instance_repository/query_ready_intents.rs` | `4d15452` | **`DRIFTS` (BLOCKER)** | Replaces fail-closed `?` / `.map_err(...)` with blanket `tracing::warn! + continue`. |

## 2. Blocker

### Blocker 1 — `CONTRACT_VIOLATION` (`src/store/postgres/workflow_instance_repository/query_ready_intents.rs`)

- **SOURCE**: Accepted `SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V4` (`CTR-SWPO-005` & `CTR-SWPO-008`: *"An unavailable database/read remains an existing transport/storage error and must not be converted to a synthetic UNKNOWN success object."*).
- **COUNTEREXAMPLE**: Both `owner_obligation::guards::readiness` and `prerequisite::project` already convert domain/lineage/parse defects into `Ok(Some({"status": "UNKNOWN", ...}))`. Blanket `Err(e) => { warn!; continue; }` swallows actual storage/5xx/consistency errors into silent partial `200 OK` responses, and does not avoid PostgreSQL `25P02 IN_FAILED_SQL_TRANSACTION` on the shared `&mut tx`.
- **IMPACT**: Masks infrastructure/consistency failures as healthy empty/partial scheduler polls.
- **MINIMAL_CLOSURE**: Restore `?` / `.map_err(|e| WorkflowQueryError::StorageError(e.code))?` in `query_ready_intents.rs`. Map any genuine closed per-instance domain defect to `UNKNOWN / LINEAGE_INCONSISTENT` inside `guards::readiness` / `prerequisite::project` rather than swallowing all `Err` values at the poll loop boundary.

## 3. Non-Blocking Findings

- **`SPEC_GAP-1`** (`outbox.rs`): Amend `SVC_WORKFLOW_EXECUTION_CONTROL_V3` Delta 3/4 explicitly if poison `FORUM_EVENT` quarantine bypass is desired.
- **`SPEC_GAP-2`** (`execution_escalation.rs` & `responsibility_worker.rs`): Both `SVC_WORKFLOW_TIMER_ESCALATION_V1` and `SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1` remain `status: proposed` on `main`.
- **`FOLLOW_UP-1`** (`outbox.rs`): Restrict clearing `dead_lettered_at = NULL` to explicit requeue if desired per Delta 3.
- **`FOLLOW_UP-2`** (`responsibility_worker.rs`): Pre-existing `Err(error) => None` on fence lookup proceeds to `take_over_timeout`; consider changing to fail-closed `continue`.
- **`FOLLOW_UP-3`** (`execution_escalation.rs`): Verify whether `managed_stop == true` cases should arm `HrEscalationSla`, and share one SLA-parsing / `target_key` helper with `assistance_transaction/write.rs`.

## 4. Merge Sequencing Recommendation

1. **Do NOT merge `8846416` as-is** due to Blocker 1 (`query_ready_intents.rs`).
2. **After fixing `query_ready_intents.rs`** (restoring fail-closed `?`):
   - Merge `execution_escalation.rs` **only after** `SVC_WORKFLOW_TIMER_ESCALATION_V1` is revised, re-reviewed, and marked `accepted` on `main`.
   - Merge `responsibility_worker.rs` **after** `SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1` is accepted on `main` (or under an explicit Owner containment mandate).
   - Either drop `earlier.dead_lettered_at IS NULL` in `outbox.rs` or amend `SVC_WORKFLOW_EXECUTION_CONTROL_V3` Delta 3/4 first.

## 5. Executed Verification Evidence on `8846416` (`== 9a33616` tree)

- **Governance Lock**: `verify_governance.py --target . --require-accepted` -> `PASS`.
- **Lean 4 Formal Proofs**:
  - `formal/timer_escalation/verify.py` -> `PASS_CONDITIONAL_MODEL_PROOFS` (71 theorems, axioms `["Quot.sound", "propext"]`).
  - `formal/reliability/verify_unified.py` -> `PASS` (3 Lean modules, 9 boundary vectors, 27 differential cases).
  - `formal/owner_followup/verify.py` -> `PASS_CONDITIONAL_MODEL_PROOFS` (23 theorems, axioms `["Classical.choice", "Quot.sound", "propext"]`).
- **Disposable PostgreSQL 16 (private Unix socket, torn down cleanly on exit)**:
  - Migration ledger: `47 | max=47 | bool_and(success)=true`.
  - `17_workflow_runtime::test_transition_same_key_hash_replay` -> `1 passed; 0 failed`.
  - `08_responsibility_register_guards` -> `5 passed; 0 failed`.
  - `41_responsibility_lease_and_archive` -> `2 passed; 0 failed`.
  - `cargo test --lib --frozen -- --test-threads=1` -> `392 passed; 1 failed (expected missing M5 private socket / M503B_TLS_DIR env); 1 ignored`.
