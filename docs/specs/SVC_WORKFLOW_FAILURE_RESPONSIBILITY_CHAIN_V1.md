---
spec_id: SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1
title: Post-Attempt Failure Recovery Responsibility Chain V1
status: proposed
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_11
scope:
  - mayf3/svc-workflow
  - post-attempt failure recovery responsibility ledger (migration 0033)
  - epoch-fenced responsibility claim/ack/takeover/rewind/close-ac internal endpoints
  - bounded legacy frozen responsibility archive CLI
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
  - SVC_WORKFLOW_WAKE_ALREADY_DUE_SEMANTICS_V1
external_authorities: []
supersedes: []
superseded_by: null
owners:
  - mayf3
date: "2026-12-25"
candidate_base: 9a2c191fc52c48ae8700fdf4251ea286c96b7b49
---

# SVC_WORKFLOW_FAILURE_RESPONSIBILITY_CHAIN_V1

> **Status**: `proposed` — awaiting independent exact-head semantic review and explicit Owner (`mayf3`) acceptance. This proposal grants no new implementation or production apply authority by itself and documents the live authority gap for `migrations/0033_wpb_responsibility_chain.sql` and its associated HTTP/worker/CLI surfaces present on `main@9a2c191fc52c48ae8700fdf4251ea286c96b7b49`.

## 1. Goal & Current Gap

```text
GOAL_OR_TARGET = Govern the side-band post-attempt failure recovery responsibility ledger
                 (migration 0033) and its HTTP, background worker, and legacy archive CLI
                 surfaces under an accepted governing Spec, closing live authority gaps
                 and remediating command-identity and auth-consistency debt.
CURRENT_GAP    = migrations/0033_wpb_responsibility_chain.sql,
                 src/store/postgres/responsibility_chain.rs,
                 src/store/postgres/responsibility_worker.rs,
                 src/http/handlers/responsibility.rs, and
                 src/bin/archive_legacy_responsibilities.rs operate on main@9a2c191 without
                 a governing Spec under docs/specs/.
```

## 2. Scope & Non-Goals (Product Boundary Distinction)

### 2.1 In Scope

- `workflow_responsibility_records` and append-only `workflow_responsibility_claim_audit` tables (`migrations/0033_wpb_responsibility_chain.sql`).
- Internal scheduler-facing endpoints under `/internal/v1/responsibilities` (`POST /`, `/{id}/claim`, `/{id}/ack`, `/{id}/takeover`, `/{id}/rewind`, `/{id}/close-ac`).
- Background lease-expiry worker `responsibility_worker::tick` (`src/store/postgres/responsibility_worker.rs`).
- Bounded one-shot CLI `archive_legacy_responsibilities` (`src/bin/archive_legacy_responsibilities.rs`).

### 2.2 Explicit Non-Goals — Distinction from Forbidden Task Claim/Pull Assignment

Product Boundary V17 (carrying V6 §2.2) forbids **task claim/pull workflow assignment** and **ordinary reassignment**. This Spec governs a **strictly distinct side-band mechanism**:

| Dimension | Forbidden Task Claim/Pull Assignment | Failure Recovery Responsibility Chain (This Spec) |
|---|---|---|
| Mutated entity | `workflow_node_visits.assignee_principal_id` or `workflow_instances` lifecycle | Side-band `workflow_responsibility_records` recovery tracking row only |
| Lifecycle phase | Normal pre-attempt work dispatch/selection | Post-attempt recovery after delivery failure, timeout, or `effect_unknown` |
| Dispatch authority | Creates a pull queue competing with canonical `DISPATCH_INTENT` | Never creates a second dispatch queue, never starts an Agent, never sends a new prompt |
| Reentry mechanism | Arbitrary new execution key or owner swap | Rewinds eligibility on the **original** `node_visit_id` activation only when `effect_evidence = 'trusted_not_executed'` |

This Spec does NOT authorize:

- mutating `workflow_node_visits.assignee_principal_id` or `workflow_instances` state/lifecycle;
- changing `workflow_root_budget` or introducing any global quota/fairness policy;
- issuing new prompts or creating replacement `operation_key`s for `effect_unknown` rows;
- rewriting or deleting historical `workflow_responsibility_claim_audit` rows.

## 3. Authority & Dependencies

- **Parent Product Direction**: `SVC_WORKFLOW_PRODUCT_BOUNDARY_V17` (accepted on `main@9a2c191`).
- **Parent Architecture**: `SVC_WORKFLOW_ARCHITECTURE_V0_4_11` (accepted on `main@9a2c191`).
- **Sibling Governing Specs**:
  - `SVC_WORKFLOW_EXECUTION_CONTROL_V3` (`workflow_outbox` `OWNER_ASSISTANCE_WAKE` delivery contract);
  - `SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3` (`workflow_activations`, `workflow_activation_closures`, `workflow_dispatch_eligibility_events`);
  - `SVC_WORKFLOW_WAKE_ALREADY_DUE_SEMANTICS_V1` (wake/eligibility receipt semantics).
- **Historical Context (Non-Authoritative)**: `docs/WPBC-PHASE0-FAILURE-RESPONSIBILITY-BLUEPRINT-V1.md` and `tests/wpb_b2/`, `tests/08_responsibility_register_guards.rs`, `tests/41_responsibility_lease_and_archive.rs`.

## 4. Normative Contracts

### CTR-FRC-001 — Schema, Closed Four-Value Evidence Set, and Finite Initial Lease

The persistent ledger MUST remain the single schema defined in `migrations/0033_wpb_responsibility_chain.sql`:

1. `effect_evidence` MUST be restricted by DB `CHECK` constraint and Rust enum `EffectEvidence` to the closed four-value set:
   `trusted_not_executed | effect_observed | effect_unknown | missing_precondition_or_auth`.
2. `chk_wpb_resp_wake_condition` MUST require `wake_condition IS NOT NULL` (and non-empty after `.trim()` in application validation; current `responsibility_chain.rs:103` checks `.is_empty()` only — tracked in §6) whenever `effect_evidence = 'missing_precondition_or_auth'`.
3. `chk_wpb_resp_unknown_reconcile` MUST require non-empty `wait_reason` whenever `effect_evidence = 'effect_unknown'`.
4. `status` MUST be restricted to `open | transferred | resolved`, with `claim_epoch BIGINT NOT NULL DEFAULT 0 CHECK (claim_epoch >= 0)`.
5. Every newly inserted `open` record from `register_failure` MUST assign a finite initial `lease_expires_at` (`now() + interval '300 seconds'`).
6. `workflow_responsibility_claim_audit` is append-only for events in `claim | takeover_timeout | ack | late_ack_rejected | eligibility_rewind | ac_closed`.

### CTR-FRC-002 — Terminal, Cancelled, Archived, and Stale-Visit Fencing + Idempotent Registration

1. `register_failure` MUST check whether the bound `workflow_instance_id` is `cancelled`, `archived_at IS NOT NULL`, or currently at a `TERMINAL` node; if so, it MUST return `RegisterOutcome::TerminalNoop` with zero rows written.
2. `register_failure` MUST deduplicate open registrations on `(workflow_instance_id, node_visit_id IS NOT DISTINCT FROM, original_op_key, effect_evidence)` where `status = 'open'`, returning `RegisterOutcome::Existing` without inserting a duplicate row.
3. `responsibility_worker::tick` MUST apply the terminal/cancelled/archived/**stale-visit** fence prior to calling `take_over_timeout`, skipping any row where the instance is `cancelled`, `archived_at IS NOT NULL`, currently at a `TERMINAL` node, or where `node_visit_id IS NOT NULL AND current_node_visit_id <> node_visit_id` (note: on `main@9a2c191`, `responsibility_worker.rs:48-68` checks `archived_at IS NOT NULL, cancelled` only; the `TERMINAL` and stale-visit checks exist in unmerged commits `0518ff2` / `37a4ea4` — NOT `9a33616` / `8846416`, which only touch `execution_escalation.rs` — and are tracked as open conformance debt in §6).

### CTR-FRC-003 — Monotonic `claim_epoch` CAS, Late-ACK Rejection, and Zero Second Dispatch on `effect_unknown`

1. `claim` MUST atomically advance `claim_epoch = claim_epoch + 1` via conditional `UPDATE ... WHERE responsibility_id = $1 AND claim_epoch = $2 AND status = 'open'`, ensuring at most one winner under concurrent callers, and emit a `claim` audit row.
2. `take_over_timeout` MUST advance `claim_epoch = claim_epoch + 1` only when `status = 'open' AND lease_expires_at IS NOT NULL AND lease_expires_at < now()`, transferring recovery ownership only without changing `effect_evidence` or dispatching work, and emit a `takeover_timeout` audit row.
3. `acknowledge` MUST lock the row `FOR UPDATE`; if `ack_epoch != current_epoch` or `status != 'open'`, it MUST NOT alter the responsibility row, MUST insert a durable `late_ack_rejected` audit row in the same transaction, and return `AckOutcome::LateRejected`.
4. Only `effect_evidence = 'trusted_not_executed'` is eligible for `rewind_original_eligibility`. `effect_unknown`, `effect_observed`, and `missing_precondition_or_auth` MUST NEVER trigger eligibility rewind or a second dispatch/new `operation_key`; the worker MAY emit at most one `OWNER_ASSISTANCE_WAKE` outbox row per `(responsibility_id, claim_epoch)` when an active `OWNER_PENDING`/`HUMAN_REQUIRED` assistance case and enabled `DOMAIN_OWNER` exist.

### CTR-FRC-004 — Original Acceptance Closure (`close-ac`)

`close_on_ac_satisfied` (`POST /internal/v1/responsibilities/{id}/close-ac`) MUST transition `status` from `open` to `resolved` only when:

1. `claim_epoch` equals `expected_epoch`;
2. `node_visit_id IS NOT NULL`; and
3. an activation row for `node_visit_id` in `workflow_activations` has a committed closure row in `workflow_activation_closures` (note: current `responsibility_chain.rs:413-416` does not restrict `activation_kind` on this join, relying on `uq_activation_node_visit` one-activation-per-visit uniqueness).

On success, it MUST record an `ac_closed` audit row in the same transaction.

### CTR-FRC-005 — Authorization, Canary Write Gate, and OBO `TEMPORARY_BRIDGE`

1. All six `/internal/v1/responsibilities/*` endpoints MUST require `workflow.execute` scope and a server-side verified enabled `GLOBAL_SCHEDULER_READ` binding (reusing `wake::require_global_scheduler_read`, with durable denied security audits).
2. All six write endpoints MUST be protected by `canary_write_guard` so `AUTH_V1_CANARY_WRITE_ENABLED=false` halts writes consistently across the service.
3. **Convergence Disposition — OBO Poller Allowance (`TEMPORARY_BRIDGE`)**:
   - Current runtime (`responsibility.rs:authorize`) omits `require_direct_token(&principal)` to accommodate an OBO poller caller.
   - Disposition: `TEMPORARY_BRIDGE`.
   - **Exit Condition**: Once the `dsh-agent-core` poller caller is verified to authenticate using a direct access token (no `delegating_principal_id`), a follow-up implementation change MUST enforce `require_direct_token(&principal)` uniformly with `wake.rs` and `escalations.rs`.
   - Note: This Spec records the current gap and exit condition; it does not claim the bridge is already retired.

### CTR-FRC-006 — Deterministic & Idempotent `rewind` Command Identity

Replaces the current random fallback (`unwrap_or_else(Uuid::new_v4)`) in `POST /internal/v1/responsibilities/{id}/rewind` upon accepted follow-up implementation:

1. If `command_id` is supplied and is not a valid UUID string, the handler MUST reject the request with HTTP `422` (`invalid_command_id`) rather than silently generating a random UUID.
2. If `command_id` is omitted, the handler MUST derive a deterministic UUIDv5 over a fixed module namespace binding `format!("{responsibility_id}:{claim_epoch}")` (single unambiguous contract; no random UUIDv4 fallback).
3. Repeating `rewind` with the same `(activation_id, command_id)` MUST replay idempotently without inserting duplicate `workflow_dispatch_eligibility_events` rows.

### CTR-FRC-007 — Bounded Legacy Frozen Responsibility Archive CLI

`archive_legacy_responsibilities` MUST:

1. Default to `--dry-run` (zero database writes); mutation requires explicit `--apply`.
2. Target strictly `status = 'open' AND effect_evidence = 'effect_unknown' AND lease_expires_at IS NULL AND claimed_by IS NULL AND created_at < $cutoff`.
3. Archive by setting `status = 'resolved'` without deleting rows, remaining idempotent on repeated invocations and leaving rows with non-null leases or claims untouched.

## 5. Acceptance Criteria

| ID | Contracts | Verification Method & Required Evidence | Negative Control / Failure Condition |
|---|---|---|---|
| ACC-FRC-001 | CTR-FRC-001 | Migration `0033` DDL on disposable PG16 + `tests/41_responsibility_lease_and_archive.rs` | Non-null missing `wake_condition` accepted, NULL initial lease, or unknown `effect_evidence` accepted |
| ACC-FRC-002 | CTR-FRC-002 | `tests/08_responsibility_register_guards.rs` + `responsibility_worker::tick` test on terminal and stale-visit rows | Duplicate open row created, or terminal/stale-visit row repeatedly taken over |
| ACC-FRC-003 | CTR-FRC-003 | Concurrent two-connection CAS claim test, stale-epoch ACK audit assertion, and `effect_unknown` zero-rewind test | Two winners for one epoch, stale ACK mutating status without `late_ack_rejected` audit, or `effect_unknown` rewound |
| ACC-FRC-004 | CTR-FRC-004 | Disposable PG16 test calling `close-ac` before and after `workflow_activation_closures` insert | Row marked `resolved` while canonical activation remains open |
| ACC-FRC-005 | CTR-FRC-005 | HTTP tests verifying 403 without `workflow.execute`, without `GLOBAL_SCHEDULER_READ`, and under `AUTH_V1_CANARY_WRITE_ENABLED=false` | Write succeeds with canary write gate disabled or missing scheduler role |
| ACC-FRC-006 | CTR-FRC-006, CTR-FRC-007 | HTTP test sending malformed `command_id` (expects 422) and repeated omitted/same `command_id` (expects single eligibility event); CLI `--dry-run` vs `--apply` idempotency test | Malformed `command_id` silently replaced with random UUID, duplicate eligibility event, or `--dry-run` mutates rows |

## 6. Open Follow-Up Debt (Tracked, Not Hidden)

1. `src/store/postgres/responsibility_worker.rs:48-68` on `main@9a2c191` currently checks `archived_at IS NOT NULL, cancelled` only; the `TERMINAL` node and stale-visit (`current_node_visit_id <> node_visit_id`) checks exist only in unmerged commits `0518ff2` / `37a4ea4`, and DB lookup errors currently fall back to `None` (fail-open to takeover).
2. `src/http/handlers/responsibility.rs` currently omits `canary_write_guard` (remediated in follow-up implementation after acceptance of `CTR-FRC-005`).
3. `src/http/handlers/responsibility.rs` currently falls back to `Uuid::new_v4()` on missing/invalid `command_id` in `rewind` (remediated in follow-up implementation after acceptance of `CTR-FRC-006`).
4. `src/http/handlers/responsibility.rs` currently omits `require_direct_token` (tracked as `TEMPORARY_BRIDGE` under `CTR-FRC-005`).
5. `src/store/postgres/responsibility_chain.rs:103` checks `wake_condition` with `.is_empty()` rather than `.trim().is_empty()`.
6. `claim` and `take_over_timeout` write their `workflow_responsibility_claim_audit` rows outside the `UPDATE` transaction; `responsibility_worker.rs:81` passes `Uuid::new_v4()` as `command_id` to `rewind_original_eligibility`.
7. `src/http/handlers/responsibility.rs` bypasses `src/application/` directly into `src/store::postgres::responsibility_chain` (architectural refactoring follow-up).

## 7. Required `SPEC_FORMAT_V0` State, Evidence, Decision & Readiness Summary

- **`STATE-FRC-001`**: On `main@9a2c191`, `migrations/0033_wpb_responsibility_chain.sql` and all 5 modules listed in §1 exist without an accepted governing Spec.
- **`OBS-FRC-001`**: Direct source read of `0033`, `responsibility_chain.rs`, `responsibility_worker.rs`, `responsibility.rs`, and `archive_legacy_responsibilities.rs` at `9a2c191`.
- **`EVD-FRC-001`**: `OBS-FRC-001` supports `STATE-FRC-001` and documents the gaps enumerated in §6.
- **`DEC-FRC-001`** (`proposed`): Govern post-attempt recovery responsibility as a side-band ledger distinct from V17 task claim/pull assignment, with deterministic `rewind` identity and `canary_write_guard`.
- **`ALT-FRC-001`** (`rejected`): Folding recovery tracking into `workflow_node_visits.assignee_principal_id` or deleting `0033` without migrating live callers.
- **Migration / Compatibility / Rollback**: Additive schema already deployed at migration `0033`. No new migration is introduced by this Spec. Rollback of future `CTR-FRC-005`/`006` code changes reverts HTTP/worker code only.

```text
OPEN_OWNER_DECISIONS          = NONE
NORMATIVE_TBD                 = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION          = NONE
READY_TO_MARK_ACCEPTED        = NO (awaiting Owner mayf3 exact-head review & acceptance)
```
