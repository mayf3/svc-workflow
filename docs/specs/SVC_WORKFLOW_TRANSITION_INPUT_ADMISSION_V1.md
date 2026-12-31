---
spec_id: SVC_WORKFLOW_TRANSITION_INPUT_ADMISSION_V1
title: Ordinary transition input validation before durable command admission
status: accepted
accepted_by: "Root under delegated repository maintenance authority from mayf3"
accepted_date: "2026-12-31"
accepted_at: "2026-12-31T13:17:32+00:00"
accepted_proposal_head: c1348c747b897996a1275556aaab6c6ac3566a11
accepted_proposal_spec_sha256: 52bd25501eabcc9c7cad2af98cf534278c80f92978f797076b3b8949fe64d01a
acceptance_scope: "Effective only after independent final-head clearance, passing checks and merge to main. No production activation or historical changes."
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repo: mayf3/svc-workflow
candidate_base: 5c2ce36a7cbfd64b153811f36fa65b5c647a9751
scope: [transition-input-admission]
governed_by: [SVC_WORKFLOW_PRODUCT_BOUNDARY_V19, SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3, SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V2, SVC_WORKFLOW_INVALID_RETURN_REFERENCES_HTTP_422_V1, SVC_WORKFLOW_CUSTODY_DELIVERY_V1, SVC_WORKFLOW_MODEL3_DELIVERY_BINDING_V1]
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_13
external_authorities: []
supersedes: []
superseded_by: null
owners: [mayf3]
---

# Transition input admission

## 1. Goal

A caller can correct a structurally invalid submission at the original command position before the service accepts any command there.

## 2. Scope

Only ordinary model 3 execute-transition requests for versions outside CTR-ODB-005, including the existing optional context input. Preserve models 1 and 2 (CTR-VAI-012), entire original-delivery binding versions, human work items, combined commands, other operations and prior receipts. No new endpoint, migration, credential, retry, history edit or production authorization.

## 3. Authority

NEW / BRIEF / CONTROLLED. The inherited architecture §5.10 (V0.4.0 through V0.4.13) defers deterministic completion to child contracts. This admission rule precedes the command outcomes in `docs/contracts/WORKFLOW_TRANSITION_CONTRACT_V0_1.md` (IMPLEMENTATION_CONTRACT, 5e828d83101c76111380b3c0de40175bc884b6ff, §§15–17). Its legacy completed-failure table applies to admitted commands. The specific structural failures in CTR-TIA-001 now fail *before* admission. This changes the durable outcome for those inputs. No accepted command loses its replay semantics. Keep POSTGRES_STORAGE_CONTRACT_V0_4 including CTR-PGS04-002, independent entry and rejection evidence under CTR-STS-003, CTR-ACB-004/005, access order, immutable evidence and existing public error mappings.

## 4. State

STATE-001 at the candidate base. The ordinary path reserves the principal and key ahead of locked validation. Missing payload, size, schema and malformed return fields can enter the same failure completion path as a business refusal.

## 5. Observation

OBS-001. In `src/store/postgres/workflow_instance_repository/transition_transaction.rs`, steps 1 and 12 share the transaction. A completed response fixes its hash. A different valid payload can then only conflict.

## 6. Claim

CLM-001. Rolling back a tentative reservation for invalid input retains the original uniqueness and lock order. Racing valid writers still have one winner.

## 7. Evidence

EVD-001. OBS-001 supports STATE-001. Only the real database tests below establish CLM-001 for the exercised interleavings.

## 8. Decision

DEC-001. Keep the reservation inside the transaction. Decide whether to admit under the same locks used for the command. A client correction cannot create a replacement key or authorize resending a possible effect.

## 9. Contracts

### CTR-TIA-001 — Structural rejection

The existing locked instance, version and trusted ingress determine eligibility before classification. Use the authoritative model and original-delivery binding marker in the exact version's context schema. Presence of `x-workflow-delivery-binding-v1`, even malformed, excludes the entire version including edges without an annotation. Missing or inconsistent authoritative information cannot opt in. The separate `x-workflow-delivery` final acceptance annotation alone is no exclusion. Models 1 and 2, excluded versions and human entry retain their full historical receipt paths.

For a fresh eligible ordinary reservation only, after all preceding guards and before effects, reject a missing required submission, oversize input, disallowed inline fields, failure against a successfully compiled submission schema, malformed RETURN field shape or malformed context envelope (non-object) by explicitly rolling back the transaction before returning its existing client error. Roll back only the current transaction, including its tentative reservation, any transactional attempt audit, business facts, custody, acceptance and outbox. Keep independent ingress and rejection evidence, including the protected refusal evidence required by CTR-PGS04-002 and CTR-STS-003. A rollback error is a storage failure. Decide by validation site and typed cause, never by HTTP class, message matching or releasing an existing key.

### CTR-TIA-002 — Preserve established decisions

An existing key wins before input checks. Keep exact replay, conflict and PROCESSING semantics, request hashing, principal scope and CAS. Keep existing outcomes for authorization, version, policy, budget, cross-instance references, authoritative data, invalid schema compilation, context eligibility, independent evidence, delivery and assignee admission failures. Preserve all human confirmation bindings. A generic 4xx, timeout or absence of a receipt does not prove that an effect was never executed. No automatic retry or inference of delivery.

## 10. Acceptance

ACC-TIA-001 covers both contracts. Use isolated PostgreSQL with production migrations and real execution calls. Assert no surviving receipt or runtime delta after malformed input. Then accept the corrected payload with exactly the same principal and key once. Replay it, change it and race competing calls. Require one effect, unchanged prior results and no suppression of conflicts. Cover pre-existing completed and pending keys, semantic failures and the unchanged human route. On both legacy models and on bound model 3 versions exercise the same invalid-then-corrected sequence and require the original deterministic failure and a conflict rather than a fresh execution. For eligible model 3 include a final acceptance edge and verify only an independent, valid submission can produce an acceptance. Run the affected negative suites and bind results to the reviewed tree. A second transition, a freed existing key or a synthetic success fails acceptance.

## 11. Alternatives

ALT-001. Reject blanket release of 4xx responses and post-commit receipt deletion. They would confuse malformed input with an authoritative refusal or an unresolved outcome.

## 12. Rollout and rollback

No data conversion. Deploy only after independent review and tests. Reverting to the preceding verified executable restores the earlier admission behavior for new requests. Quiesce submissions during rollback and resolve uncertain responses by exact replay or readback. Never repair historical receipts by mutation.

## 13. Open questions

None in this scope.
