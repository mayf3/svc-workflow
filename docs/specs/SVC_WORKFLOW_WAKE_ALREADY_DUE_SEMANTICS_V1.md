---
spec_id: SVC_WORKFLOW_WAKE_ALREADY_DUE_SEMANTICS_V1
title: Wake already-due semantics — bounded clarification of ACC-VAI-005 / CTR-VAI-008
status: accepted
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
repo: mayf3/svc-workflow
date: 2026-11-29
base_head: c50ab2ac98decceaa26138a282c34dd92ede0ddc
candidate_head: a22a0180ebf0775d42f9e54f09eed33a2de9ed25
accepted_date: 2026-11-29
accepted_by: mayf3
accepted_reviewed_head: cec0187b4d8fb434a94404d7a7a360607b7df739
accepted_reviewed_spec_blob: 617702cc1fc61a681fe3f7eb3886d9aeeca2e90b
accepted_reviewed_spec_sha256: de714dd606ad00f5be33b3342ea94daa8854d093ea2264f8c18abe29e1b697ff
independent_review_record: docs/evidence/wake-final-20261129/spec-review.json
independent_review_record_sha256: bd146d9f8af7390d5ce3d38afe36b72252d734b67398b299236df622fc6d0a67
acceptance_record: docs/evidence/wake-final-20261129/owner-acceptance.json
acceptance_record_sha256: e0294292c9502fda85746304db29474789bd38b10834fd2261513ab50613f3a7
acceptance_delta_class: lifecycle_provenance_only
semantic_delta_from_reviewed_head: none
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_7
scope:
  - mayf3/svc-workflow
  - wake-dispatch-intent-already-due-clarification
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V13
external_authorities:
  - repository: mayf3/svc-workflow
    authority_id: SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
    revision: 24139563a464b6f5c64a6e2ab8f8d1028ee18327
    relation: constrained_by
  - repository: mayf3/svc-workflow
    authority_id: SVC_WORKFLOW_DISPATCH_INTENT_KEYSET_CONTINUATION_V1
    revision: 761ae81c5044c65e46095415310e261be1de0e14
    relation: constrained_by
supersedes: []
superseded_by: null
owners:
  - mayf3
---

# SVC_WORKFLOW_WAKE_ALREADY_DUE_SEMANTICS_V1 — Wake already-due semantics

This is a bounded interpretation amendment under the repository's accepted named-amendment form (see §3). It does not supersede `SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3` and does not change any implementation. The behavior it names already exists in the PR #142 candidate and in the implementation base; this Spec makes the accepted meaning explicit, so that `ACC-VAI-005` and `CTR-DKC-004` no longer read as mutually exclusive.

Status: **accepted** (lifecycle/provenance delta only; the reviewed normative body is unchanged). Accepted by the repository owner on 2026-11-29 after an independent exact-revision review of head `cec0187b...` (record: `docs/evidence/wake-final-20261129/spec-review.json`). Acceptance authorizes no new implementation beyond the already-accepted `CTR-VAI-008` behavior it interprets.

## 1. Goal

```text
GOAL = resolve the ACC-VAI-005 "active due intent" ambiguity with the smallest
       possible accepted-meaning delta, without changing CTR-VAI-008's effects,
       receipt/audit/replay/atomicity obligations, or CTR-DKC-004's feed safety
SUCCESS = a reviewable one-clause clarification such that
          (a) Wake on an active, current, version-matching DISPATCH_INTENT whose
              nextEligibleAt is still in the future is Applied;
          (b) Wake on an active, current, version-matching DISPATCH_INTENT whose
              nextEligibleAt is already at or before the authoritative wake
              instant is a durable ALREADY_DUE NoOp (receipt + attempt audit
              only);
          (c) every other accepted Wake obligation remains verbatim.
```

## 2. Scope and non-goals

In scope: the interpretation of `ACC-VAI-005` and the eligibility precondition already implied by `CTR-VAI-008` in `SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3`; the corresponding acceptance wording.

Non-goals:

- no change to the Wake HTTP surface, scopes, roles, receipts, audit rows, DTOs, migrations, or transaction boundaries;
- no change to `CTR-DKC-004` (feed safety, keyset cursor identity, next-sweep exhaustion) or to `CTR-DKC-002/003`;
- no decision on future `SCHEDULER_DEFER` time sampling, event ordering, or coordination mechanisms (explicitly deferred; see §13);
- no new database lock, trigger, table, state machine, or scheduler platform;
- no claim that the current production topology exercises the Applied path, or that the two known MVCC windows are production-reachable (see §4-§7 and the referred report).

## 3. Authority and dependencies — EXPLICIT AMENDMENT A (no silent override)

This Spec is the single reviewable artifact for the clarification; the accepted contract it interprets is amended here, in the open. The accepted lifecycle commits of the two referenced authorities are `24139563a464b6f5c64a6e2ab8f8d1028ee18327` (`VAI V3`) and `761ae81c5044c65e46095415310e261be1de0e14` (`Keyset V1`); this Spec interprets the former and consumes the latter unchanged. The governance form is the repository's accepted named-amendment precedent (`SVC_WORKFLOW_WORK_EXECUTION_CLASS_V1` §3: a new Spec ID, `supersedes: []`, explicit non-supersession declaration, and named in-body amendments), itself citing the earlier accepted named-amendment precedent. This Spec **does not supersede** `SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3`: the whole authority survives in full except for the exact interpretation named below. Whole-authority supersession would retire unrelated accepted contracts for a one-sentence ambiguity.

### AMENDMENT A — SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3 / ACC-VAI-005 and CTR-VAI-008

The accepted ACC-VAI-005 sentence:

```text
Wake on active due intent applies eligibility fact + one Event + one version + receipt;
stale/closed wake is a no-op with receipt/audit; unauthorized caller gets 403 and an
audit row; same key+request replays.
```

is clarified as follows, with no other change:

1. "active due intent" in ACC-VAI-005 means an **active** `DISPATCH_INTENT` activation that is `current` for the Instance, matches the requested `expectedWorkflowStateVersion`, and whose current `nextEligibleAt` is **strictly later than** the authoritative wake instant used by the command. Only such a Wake is Applied.
2. A Wake whose activation satisfies every other `CTR-VAI-008` condition but whose current `nextEligibleAt` is **at or before** the authoritative wake instant is the durable `ALREADY_DUE` NoOp, not Applied.
3. `CTR-VAI-008`'s applied effect list (one eligibility fact with `previous = current` and `new = server now`, one `workflowStateVersion` increment, exactly one `WAKE_DISPATCH_INTENT` Event, one Receipt, one attempt audit, all atomic) is unchanged for case 1.
4. `CTR-VAI-008`'s NoOp obligations are unchanged for case 2: HTTP 200 `{wakeApplied:false, reason:"ALREADY_DUE"}`, exactly one durable receipt and one attempt audit, no version increment, no Event, no eligibility fact; same principal + idempotency key + identical request replays the exact persisted outcome; a different request conflicts.
5. Nothing else in `CTR-VAI-008` — authorization, `GLOBAL_SCHEDULER_READ` gate, 403 audit, deterministic-rejection persistence, receipt scope/hash, replay-before-fresh-state ordering, commit atomicity, or the other NoOp reasons (`INSTANCE_CLOSED`, `ACTIVATION_CLOSED`, `VISIT_NOT_CURRENT`, `VERSION_MISMATCH`) — is changed.
6. `SVC_WORKFLOW_DISPATCH_INTENT_KEYSET_CONTINUATION_V1` is **not amended**: `CTR-DKC-004` guarantee 1 keeps its absolute wording for the current writer topology, and this Spec does not add, narrow, or accept any concurrent exception. The clarified ACC reading is what makes the two accepted texts jointly satisfiable.
7. **Evaluation order is unchanged.** The `ALREADY_DUE` determination is reached only after all existing, unchanged checks have passed, in their existing order: receipt acquisition/replay classification; optional cause validation; actor (principal) validation; the instance `FOR UPDATE` including the Instance-existence check; activation resolution (including the `DISPATCH_INTENT` kind and `DispatchIntentNotFound`); and then the no-op chain's instance-state (`INSTANCE_CLOSED`), activation-closed (`ACTIVATION_CLOSED`), current-visit (`VISIT_NOT_CURRENT`), and `expectedWorkflowStateVersion` (`VERSION_MISMATCH`) checks. `ALREADY_DUE` follows those reasons; the residual NULL-eligibility branch continues to map to `ACTIVATION_CLOSED`. An earlier failing check keeps its existing error or NoOp reason; this amendment does not reorder, merge, or change the precedence of any existing rejection or NoOp outcome.

The due-feed consumer implementation is external to this repository. `CTR-WDS-004` requires evidence about that consumer's deployed fence before a future writer is enabled, but it neither governs nor amends the external authority.

The authoritative wake instant remains the database clock read already used by the command (`SELECT now()::timestamptz` in the Wake transaction). This amendment does not change that implementation; the choice of a future defer-time sampling scheme is deferred (§13).

## 4. Current State

- `STATE-WDS-001` — PR #142 candidate `a22a0180ebf0775d42f9e54f09eed33a2de9ed25` on base `c50ab2ac98decceaa26138a282c34dd92ede0ddc` implements the ALREADY_DUE classification and durable NoOp exactly as clarified here: `src/store/postgres/workflow_instance_repository/wake_transaction.rs:451-501` (clock read, `current <= db_now` → `ALREADY_DUE`, audit + receipt + commit) and `:503-618` (applied effects). Observed by exact-byte source inspection, 2026-11-29. Basis: `OBS-WDS-001`.
- `STATE-WDS-002` — The current production writer topology (base and candidate identical for this surface) can write `nextEligibleAt` only as (a) activation creation `NOW()` (`activation_facts.rs:33-63`) or (b) Wake's `db_now` (`wake_transaction.rs:451`, `:513`); the fact tables reject UPDATE/DELETE (`migrations/0023_visit_activation_v1.sql:152-162`); `SCHEDULER_DEFER` has no production writer. Consequence, **under the inspected topology, lawful initial data (`initial_next_eligible_at = activation_at = NOW()` at creation), a normally functioning database clock, and the existing `VERSION_MISMATCH` guard on lawful API requests**: no production path produces a not-yet-due intent, so the Wake Applied branch is unreachable and every Wake lands in a NoOp (`ALREADY_DUE` for an otherwise valid active intent). The version guard is load-bearing for this bound: without it, a Wake transaction that started before an activation-creating transaction but acquired the instance lock after its commit could observe a later `activation_at` as not-yet-due; the server-generated visit and version coordinates make that interleaving outside lawful API input. This is not a claim about arbitrary production database states: manual SQL, imported or restored historical rows carrying future timestamps, clock anomalies, and any future writer lie outside these inspected premises and are governed only by the future-writer admission gate (`CTR-WDS-004`). Observed by whole-repository source scan at the candidate head, 2026-11-29. Basis: `OBS-WDS-005`.

## 5. Observations

### OBS-WDS-001 — Candidate implements ALREADY_DUE durable NoOp

- Subject: Wake command storage path
- Source revision: `a22a0180ebf0775d42f9e54f09eed33a2de9ed25`
- Environment: source inspection (exact bytes)
- Observed at: 2026-11-29
- Method: read `wake_transaction.rs` and `activation_facts.rs` at the candidate head; confirm the comparison, effects, receipt, and audit statements
- Result: `current <= db_now` yields `ALREADY_DUE`; the NoOp branch writes attempt audit and completes the receipt in the same transaction; the Applied branch writes one eligibility fact, one version increment, one Event, one receipt, one audit
- Provenance: candidate tree bound by the PR #142 evidence bundle (see §7)

### OBS-WDS-002 — Executed PostgreSQL regressions pass on the candidate

- Subject: Wake receipt/replay/audit regressions
- Source revision: `a22a0180...` (verified final-head clean checkout)
- Environment: disposable loopback PostgreSQL 16.16 cluster, Rust 1.98.1
- Observed at: 2026-11-27 (commit-time run) and 2026-11-28 (clean-head rerun)
- Method: `scripts/run_formal_regressions.py` with an owned cluster; codec + `28_visit_activation_v1` suites
- Result: codec 2/2; PostgreSQL 17/17; negative control against the base Rust 10 passed / 7 failed; HTTP 403 probe 1/1 with one audit, zero receipts, unchanged business counts
- Provenance: `docs/evidence/wake-formal-20261127/` in the PR; receipts and logs committed there

### OBS-WDS-003 — Window 1 reproduced (lock wait across the due instant)

- Subject: real Wake Rust against a fixture future eligibility
- Source revision: `a22a0180...` (candidate); fixture cause `SCHEDULER_DEFER` (test-only)
- Environment: disposable loopback PostgreSQL 16.16 cluster
- Observed at: 2026-11-28 (UTC+8 evening)
- Method: transaction A holds the Instance row lock; the real Wake transaction B starts, waits, then classifies with its transaction-start clock after acquiring the lock; an independent due-feed read occurs while B waits
- Result: `CrossedWhileWaiting` — B transaction start `15:27:01.099645`, target key `15:27:05.088521`, feed returned the old key while B waited, B applied with new = `15:27:01.099645`; the returned key moved backward `3.988876 s`. Controls: already-due → `ALREADY_DUE` with zero deltas; still-future → Applied. 3/3.
- Provenance: local evidence bundle `svc-wake-pr142-20261128.we8KZl/lock/run-1/` (stdout SHA-256 `4f72d20b...`, PostgreSQL log `c186e6f8...`, receipt `759cc803...`); not copied into Git

### OBS-WDS-004 — Window 2 reproduced (feed reads old snapshot before Wake commit)

- Subject: same real Wake Rust; two clock variants (`now()` and a writer-only post-lock `clock_timestamp()` shadow); real due-feed entrypoint
- Source revision: `a22a0180...`; test-only overlay `7640ea7c...`
- Environment: disposable loopback PostgreSQL 16.16 cluster (runner `8ba41d5d...`)
- Observed at: 2026-11-29 (06:49-06:52 UTC+8)
- Method: test-only AFTER INSERT barrier parks the Wake after the eligibility insert and before commit; an independent REPEATABLE READ due-feed read occurs after the old key's due instant and before the barrier release; then the Wake commits
- Result: NativeNow — old key `22:49:52.606040` returned while uncommitted, commit `22:49:52.692`, new key `22:49:48.611529` (backward `3.994511 s`); post-lock wall — old key `22:50:05.888282` returned while uncommitted, commit `22:50:05.978`, new key `22:50:01.896480` (backward `3.991802 s`); both controls no backward move. 4/4 verifier pass, including statement-log ordering per case.
- Provenance: local evidence bundle `svc-wake-pr142-final-20261129.NDfQsD/mvcc/` (verified observations SHA-256 `b8913c9e...`, stdout `801d2c66...`, PostgreSQL log `37d094ac...`); not copied into Git

### OBS-WDS-005 — Writer topology and consumer fence status

- Subject: production write paths for `nextEligibleAt`; due-feed consumer fence
- Source revision: candidate `a22a0180...`; external consumer checkout `production-dsh-agent-core` HEAD `1b24e267...` (`release/707-evicted-ranges`)
- Environment: read-only source scan; no runtime access claimed
- Observed at: 2026-11-29
- Method: whole-repository INSERT/UPDATE/DELETE scan, migration trigger inspection, external consumer source inspection
- Result: one production eligibility writer (Wake) with a past-dated value; no UPDATE/DELETE path; no `SCHEDULER_DEFER` writer; consumer fence is per-`nodeVisitId` with identity-triple assertion, append-only fsync ledger and cross-process OwnerLock; last production evidence (2026-10-20) records the WAE poller **disabled** (`WORKFLOW_EXECUTION_POLLER_AGENT_ID` unset) with enablement gated by an Owner poller-WHO decision; multi-replica/shared-volume topology and exactly-once are **UNKNOWN** (fence is at-most-once delivery plus evidence-gated reconciliation)
- Provenance: `REVIEW.md` §A/§B (local bundle, SHA-256 `f261a80b...`); external consumer paths cited there

## 6. Claims and assumptions

- `CLM-WDS-001` — Under the inspected writer topology, lawful initial data, a normally functioning database clock, and the existing `VERSION_MISMATCH` guard (`OBS-WDS-005`), no production path can create a not-yet-due intent, so the Wake Applied branch is unreachable; both reproduced windows and the ACC/DKC textual tension are latent, and `CTR-DKC-004` guarantee 1 holds vacuously. Support: SUPPORTED by `OBS-WDS-003/004/005`. Uncertainty: the claim is bounded to those premises and coordinates; arbitrary database states (manual SQL, imported/restored future-dated rows, clock anomalies) and any future writer are outside it, and a topology change is exactly what §9's future obligation gates.
- `CLM-WDS-002` — Reading ACC-VAI-005's "active due intent" as "active and not yet due" is the only reading jointly satisfiable with `CTR-DKC-004` guarantee 1 under the accepted writer set, and it matches the implemented and tested ALREADY_DUE behavior. Support: SUPPORTED by `OBS-WDS-001/002/003/004`.
- `CLM-WDS-003` — The consumer fence dedupes repeated observations of the same visit regardless of `nextEligibleAt` regression, because its key is `nodeVisitId` with an identity-triple assertion; a key regression cannot mint a second attempt on the same ledger. Support: SUPPORTED by external code inspection (`OBS-WDS-005`), limited to the fence implementation and shared-ledger single-poller deployment; production enablement and multi-replica behavior remain UNKNOWN.
- `CLM-WDS-004` — The two clock variants measured differ only in the classification instant; neither alone removes window 2, which is a visibility/commit-order property. Support: SUPPORTED by `OBS-WDS-004`.

## 7. Evidence relations

Contract conformance for `CTR-WDS-001/002/003` is recorded in the committed final-head regression receipt (`docs/evidence/wake-final-20261129/final-head/`) and its evidence index, in the Conformance Record role; the Evidence relations here target the Claims and State assertions they support.

- `EVD-WDS-001` — `OBS-WDS-001/002` support `CLM-WDS-002` and `STATE-WDS-001`. Coordinates: candidate `a22a0180...`, disposable PostgreSQL 16.16, 2026-11-27/28. Sufficiency: enough to accept the already-implemented NoOp semantics. Limitation: does not by itself prove production exercise of the Applied path.
- `EVD-WDS-002` — `OBS-WDS-003/004` support `CLM-WDS-001/004`. Coordinates: candidate `a22a0180...`, test-only overlays `e099fe4a...`/`7640ea7c...`, 2026-11-28/29. Sufficiency: enough to establish that the two interleavings are mechanically real and that the current writer topology cannot reach them. Limitation: feed response bodies are evidenced by harness stdout plus statement-log ordering; the future eligibility value is a labeled test fixture; window 1's `clock_timestamp()` comparison is a counterfactual, not an executed modified Wake.
- `EVD-WDS-003` — `OBS-WDS-005` supports `CLM-WDS-001/003`. Coordinates: candidate head and external consumer HEAD, 2026-11-29. Sufficiency: enough for the current-topology conclusion and for stating the fence's scope. Limitation: deployment topology, poller enablement, and exactly-once remain UNKNOWN and are listed as future verification conditions.

## 8. Decisions

- `DEC-WDS-001` — Decision owner: repository owner (2026-11-29 decision direction). Decision: a naturally already-due active `DISPATCH_INTENT` returns the durable `ALREADY_DUE` NoOp; only an active, current, version-matching, not-yet-due intent is Applied. Rejected alternative: literal "already-due Applied" reading (would delay due work and break `CTR-DKC-004` guarantee 1's rationale). Reason: preserves wake's "bring work forward" purpose and keeps the feed-safety guarantee absolute.
- `DEC-WDS-002` — Decision owner: repository owner. Decision: keep `CTR-DKC-004` guarantee 1 absolute for now; do not accept a bounded in-flight exception before the consumer fence has production evidence (poller enabled, deployment topology proven, fence acceptance executed). Rejected alternative: accepting the bounded exception on implementation evidence alone. Reason: the exception's safety depends on consumer behavior that is currently UNKNOWN in production.
- `DEC-WDS-003` — Decision owner: repository owner. Decision: defer the future `SCHEDULER_DEFER` time-sampling, event-ordering, and coordination decisions to that feature's own authority. Reason: no production writer exists; deciding now would widen this clarification beyond its scope.

## 9. Contracts

### CTR-WDS-001 — Wake Applied requires a not-yet-due intent

The `ALREADY_DUE` determination MUST be evaluated only after the existing authorization, receipt-acquisition/replay, optional cause and actor validation, the instance lock and Instance-existence check, activation resolution, and the no-op chain's instance-state (`INSTANCE_CLOSED`), activation-closed (`ACTIVATION_CLOSED`), current-visit (`VISIT_NOT_CURRENT`), and `expectedWorkflowStateVersion` (`VERSION_MISMATCH`) checks, in their existing order. It follows those reasons; the residual NULL-eligibility branch continues to map to `ACTIVATION_CLOSED`. It MUST NOT change the precedence of any existing deterministic error or NoOp reason.

Subject to that order, a Wake command MUST be Applied only when the activation exists, is `DISPATCH_INTENT`, is active, is the Instance's current visit, matches `expectedWorkflowStateVersion`, and its current `nextEligibleAt` is strictly later than the authoritative wake instant used by the command. If the current `nextEligibleAt` is at or before that instant, the command MUST take the durable `ALREADY_DUE` NoOp path.

### CTR-WDS-002 — ALREADY_DUE effects are exactly the durable NoOp effects

An `ALREADY_DUE` Wake MUST return HTTP 200 with `{wakeApplied:false, reason:"ALREADY_DUE"}` and MUST persist exactly one receipt and one attempt audit in one transaction on a fresh attempt. It MUST NOT increment `workflowStateVersion`, write a Workflow Event, or append an eligibility fact. Same principal + idempotency key + identical request MUST replay the exact persisted outcome without a new audit; a different request MUST conflict. Deterministic rejections and the other NoOp reasons are unchanged.

### CTR-WDS-003 — No other Wake obligation changes

Receipt scope/hash binding, replay-before-fresh-state ordering, `GLOBAL_SCHEDULER_READ` authorization and 403 audit behavior, deterministic-rejection persistence and exact replay, transaction atomicity, and all other `CTR-VAI-008` obligations remain exactly as accepted. This amendment changes no wire shape, migration, or storage layout.

### CTR-WDS-004 — Future writer admission obligation (bounded obligation of this Spec)

This Spec records the admission verification it requires before any future production writer that can produce not-yet-due intents is enabled. It elaborates the preservation requirement already stated in `CTR-DKC-004` ("any future defer authority must preserve guarantee 1 and is out of scope here") into a bounded procedural gate; it does not amend that contract. Before any such writer is enabled, all of the following MUST have executed evidence in that feature's authority record:

1. lock-wait-across-due window re-verified against the new writer;
2. post-lock-to-commit MVCC window re-verified;
3. stability of an already-returned eligibility key re-verified;
4. eligibility-event ordering and time-field semantics defined and tested (`new_next_eligible_at`, `created_at`, Event `created_at`, Instance `updated_at`, receipt timestamps);
5. scheduler cursorless-sweep re-discovery re-verified;
6. the deployed due-feed consumer's persistent per-`nodeVisitId` fence re-verified (concurrent due rows, restart, regression re-delivery); the consumer implementation is external and is not re-governed here;
7. production poller enablement recorded;
8. single-replica or shared-ledger deployment premise recorded;
9. crash recovery and the UNKNOWN boundary re-verified.

Failure of any item forbids enabling the writer. This contract adds no defer implementation authority and decides no time semantics.

## 10. Acceptance

### ACC-WDS-001 — Already-due clarification (CTR-WDS-001/002/003)

- Contracts: `CTR-WDS-001`, `CTR-WDS-002`, `CTR-WDS-003`
- Method: existing Wake codec + `28_visit_activation_v1` PostgreSQL regressions against a disposable owned cluster, plus the old-implementation negative control; replay/ALREADY_DUE cases included; Applied positive case uses the labeled future-eligibility fixture
- Environment: disposable loopback PostgreSQL 16.16, Rust 1.98.1
- Required evidence: executed receipts and logs bound to the exact source head, committed under `docs/evidence/wake-formal-20261127/` (historical execution) and `docs/evidence/wake-final-20261129/` (exact-head rerun, 403 probe, window experiments, final-head run); the evidence index records each run's environment, time, and coordinates
- Expected result: Applied only for not-yet-due; `ALREADY_DUE` 200/`wakeApplied:false` with zero version/Event/fact deltas; same-key replay byte-identical; rejections persisted and replayed exactly; existing error/NoOp precedence unchanged, with `ALREADY_DUE` following the other NoOp reasons and the residual NULL-eligibility branch still mapping to `ACTIVATION_CLOSED`
- Failure condition: any already-due Wake producing a fact/Event/version; any replay misclassifying NoOp as Applied; any deterministic rejection returning without a committed receipt/audit

### ACC-WDS-002 — Future writer admission (CTR-WDS-004)

- Contracts: `CTR-WDS-004`
- Method: that feature's authority review gate
- Environment: the feature's implementation environment
- Required evidence: all nine conditions with executed evidence, referenced by the new writer's authority record
- Expected result: all nine pass before enablement
- Failure condition: any missing item, or enablement evidence that reuses this Spec as authorization to enable a writer
- Current state: NOT_APPLICABLE (no such writer exists; `SCHEDULER_DEFER` remains reserved)

## 11. Alternatives and disposition

- `ALT-WDS-001` — Literal reading A: already-due Wake applies. Rejected by `DEC-WDS-001`: it would push due work later and break `CTR-DKC-004` guarantee 1's premise.
- `ALT-WDS-002` — Amend `CTR-DKC-004` to accept the reproduced bounded exception. Rejected by `DEC-WDS-002`: the consumer fence's production enablement and multi-replica behavior are UNKNOWN; accepting the exception now would rest on unverified consumer behavior.
- `ALT-WDS-003` — Add a deferrable commit-time trigger to close window 2 absolutely. Rejected: the precondition is unreachable today, the trigger adds a migration mechanism and a new UNKNOWN failure mode, and DKC-004 already assigns future-writer safety to the future feature. Retained as a future option inside that feature's authority.
- `ALT-WDS-004` — Whole-authority V4 supersession of VAI V3. Rejected: it would retire unrelated accepted contracts for a one-sentence clarification; the repository's accepted named-amendment form exists for exactly this case.

## 12. Migration, compatibility, and rollback

- No schema, migration, wire, or code change is introduced or authorized by this Spec; it interprets already-accepted behavior. Rollback is withdrawal of this proposed Spec before acceptance; after acceptance, replacement follows the ordinary supersede/amend rules.
- Existing receipts replay by their persisted body and status; historical NoOp receipts are unaffected.
- Consumers of the due feed are unaffected: the feed projection, ordering, and keyset contract are untouched.

## 13. Open questions

Acceptance readiness (per `SPEC_FORMAT_V0` §13):

```text
OPEN_OWNER_DECISIONS = NONE
NORMATIVE_TBD = NONE
UNRESOLVED_AUTHORITY_CONFLICT = NONE
PARTIAL_SUPERSESSION = NONE
```

- Decision 3 is deferred: the future `SCHEDULER_DEFER` authority must decide the authoritative instant (transaction start vs post-lock wall clock), whether `new_next_eligible_at`, eligibility `created_at`, Workflow Event `created_at`, and Instance `updated_at` share one effective instant or carry distinct definitions, and whether coordination (commit-boundary re-check or another mechanism) is required. Until then, `CTR-WDS-004` gates any such writer. This deferral is a non-normative follow-up; it does not change this Spec's Decisions or Contracts.
- The reproduced window-2 residual under a future writer is not claimed closed by this Spec; it remains an admission condition, not an accepted exception.
