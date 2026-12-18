# Workflow Timer & HR Escalation Formal Model

This directory models the Stage 1.5 Lean 4.19.0 invariants required by
`docs/specs/SVC_WORKFLOW_TIMER_ESCALATION_V1.md` Section 5 and contracts
`CTR-WTE-001` through `CTR-WTE-006`.

The model is `WorkflowTimer.lean` (namespace `SvcWorkflow.WorkflowTimer`) and
contains **68 explicit Lean theorems**. `verify.py` performs a clean build with
`-DwarningAsError=true`, scans the proof source for forbidden tokens
(`sorry`, `admit`, custom `axiom`, `native_decide`, `unsafe`, `partial`,
`run_tac`, `run_elab`, `implemented_by`), prints the transitive axioms of every
named theorem, and enumerates the compiled module declarations. Only the
standard axioms `propext`, `Quot.sound` and `Classical.choice` are allowed.

## Coverage

| Job requirement | Representative theorems |
| --- | --- |
| Terminal state monotonicity | `terminal_states_are_exactly_fired_cancelled_exhausted`, `terminal_timer_step_unchanged`, `terminal_timer_never_returns_to_armed`, `terminal_timer_stays_terminal_under_arbitrary_actions`, `duplicate_registration_never_rearms_terminal_timer`, `restart_preserves_terminal_state`, `cancel_visit_timers_preserves_terminal_states` |
| Idempotent registration & non-extension | `duplicate_registration_preserves_table`, `duplicate_registration_preserves_hard_deadline`, `new_registration_creates_armed_timer_with_deadline`, `new_registration_preserves_existing_keys`, `second_registration_is_ignored`, `restart_preserves_hard_deadline`, `restart_then_duplicate_registration_preserves_hard_deadline` |
| Lease exclusivity & bounded retries | `claim_grants_bounded_lease`, `claim_rejected_during_active_lease`, `valid_lease_owner_unique`, `claim_rejected_when_attempt_budget_exhausted`, `completion_requires_valid_lease`, `failure_requires_valid_lease`, `step_preserves_attempt_bound`, `arbitrary_actions_preserve_attempt_bound`, `failed_attempt_below_max_returns_armed_with_bounded_backoff`, `failure_at_max_attempts_transitions_to_exhausted`, `exhausted_timer_never_fires`, `exhausted_timer_cannot_be_claimed` |
| `BUSINESS`-only, active visit, feature flag | `timer_wake_requires_enabled_business_active_current_visit`, `disabled_flag_emits_zero_timer_wakes`, `non_business_timer_never_emits_wake`, `non_business_context_never_emits_wake`, `inactive_instance_never_emits_wake`, `stale_visit_never_emits_wake`, `terminal_timer_never_emits_timer_wake` |
| `/execution-unrunnable` idempotency & anti-storm | `accepted_error_code_is_closed`, `same_key_payload_mismatch_returns_409_without_state_change`, `stale_visit_returns_409_without_state_change`, `inactive_instance_returns_409_without_state_change`, `non_business_fast_feedback_returns_409_without_state_change`, `accepted_fast_feedback_enqueues_wake`, `accepted_fast_feedback_cancels_visit_timers`, `fast_feedback_replay_is_idempotent`, `duplicate_wake_key_keeps_existing_outbox_entry`, `fast_feedback_disabled_flag_enqueues_zero_wakes` |
| Strict ACK & bounded backoff | `exact_ack_marks_entry_delivered`, `acknowledged_implies_exact_ack`, `deliver_entry_delivers_only_on_acknowledged`, `non_200_response_never_acknowledged`, `wrong_request_id_200_is_not_acknowledged`, `ok_false_200_is_not_acknowledged`, `missing_request_id_200_is_not_acknowledged`, `deterministic_4xx_stops_retry`, `deterministic_4xx_marks_dead_without_delivery`, `terminal_delivery_entry_never_retries`, `backoff_schedule_values`, `backoff_bounded`, `retry_delay_bounded`, `retry_schedules_within_600_seconds` |

## Model abstraction and limits

- `workflow_timers` and `workflow_outbox` are represented extensionally as
  key-indexed partial maps. This models `UNIQUE (timer_kind, target_key)` and
  the outbox event-key uniqueness, but does not prove SQL constraints,
  transactions, `FOR UPDATE SKIP LOCKED`, `clock_timestamp()` behavior, MVCC
  or crash safety.
- IDs, timestamps, generations and retry counters are symbolic natural
  numbers. A 30-second lease is enforced as the model constant
  `maxLeaseSeconds = 30`; wall-clock behavior is an implementation obligation.
- The model's `stepTimer` is one serialized action on one timer. Actual
  multi-worker claim interleavings are reduced to the lease predicate; the
  database locking protocol itself is outside this model.
- Fast-feedback HTTP authentication, request parsing, `idempotencyKey`
  persistence and the real `409` response mapping are abstracted by
  `validateFeedback` / `processFastFeedback` / `FastFeedbackReply.status`.
- ACK modeling begins after JSON extraction into `(status, ok, requestId)`.
  Strict JSON decoding, loopback-only transport, redirect rejection, token
  invalidation and credential handling remain implementation obligations.
- `implementation_context` in `model-manifest.json` is hashed before and after
  verification. It binds the reviewed spec and existing Rust context only; it
  is not a refinement proof.
- No production deployment, task completion, liveness or migration-phase
  availability is asserted.

## Reproduce

From the repository root:

```bash
python3 formal/timer_escalation/verify.py \
  --lean /absolute/path/to/lean-4.19.0-linux/bin/lean \
  --out /tmp/wte-svc-formal-out
```

The verifier writes `verification.json` and `axioms.txt` under `--out`. CI uses
`$RUNNER_TEMP/formal-proof-evidence/timer_escalation` so no evidence is written
into the worktree.
