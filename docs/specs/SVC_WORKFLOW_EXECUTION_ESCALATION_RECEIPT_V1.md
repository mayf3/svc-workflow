---
spec_id: SVC_WORKFLOW_EXECUTION_ESCALATION_RECEIPT_V1
status: accepted
accepted_by: Root under the repository owner's delegated read-only recovery authority
accepted_date: 2026-12-28
accepted_at: "2026-12-28T08:52:44Z"
accepted_reviewed_head: 767410c264f0bae99b76e4d6bf17e1a0c3b8b233
accepted_proposal_spec_sha256: eea61c4650918c4fd1dbec7c7623dc978787fb3e44e66f9dd56ceeca4792ffe4
independent_review_result: ACCEPT
independent_review_blockers: NONE
acceptance_delta_class: lifecycle_provenance_only
semantic_delta_from_reviewed_head: none
acceptance_authority_basis: >-
  Delegated engineering scope for cross-restart execution recovery.
  Original authority is limited to an existing caller's exact self-read.
  The service checks both commands internally. Only the current Owner's
  separate detail can supply protected fields. No new grants or production
  action. A non-author reviewed the corrected twelve-field contract.
  The earlier thirteen-field proposal was rejected. The acceptance
  transaction is effective only on main after independent final review.
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repository: mayf3/svc-workflow
authoring_base: a143f3ad6579faeac088062db326adee6ba0f2bb
scope: [own-execution-escalation-receipt-read]
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V18
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
  - SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  - SVC_WORKFLOW_OWNER_FOLLOWUP_V1
external_authorities:
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_EXECUTION_CONTROL_V5
    revision: a5529058c43c1142e7a3013410090d43fd1537c2
    relation: interoperates_with
supersedes: []
superseded_by: null
owners: [mayf3]
---

# Exact execution escalation receipt

## 1. Goal

Let the original machine verify an already committed exhaustion request after losing its response or process, without executing the command.

## 2. Scope and non-goals

One read of the caller's own receipt. No global Assistance discovery, new grant, repair, historical Owner substitution, business retry, wake, resolution, migration or change to existing APIs.

## 3. Authority and dependencies

Product Boundary V18 §§12–14 and Architecture V0.4.12 §5.2 control identity, isolation, audit and publication. PostgreSQL Storage Contract V0.4 controls persistence. Execution Control V3 `CTR-SWEC-004` retains sole ownership of the command. Owner Followup V1 `CTR-OF-001` restricts the inner command and cohort to current-Owner detail. All current activation, Owner and independent outbox duties continue. This separate NEW / BRIEF / CONTROLLED proposal has no effect before independent review, authorized acceptance and merge into main. Implementation requires accepted Contracts in its base. The companion `AGENT_CORE_WORKFLOW_EXECUTION_ESCALATION_RECEIPT_V1` is a separate proposal. Cross-repository use requires both accepted shapes and verified compatibility. No deployment authority.

## 4. Current State

`STATE-SWER-001` — At the authoring base above, offline source inspection on 2026-12-28 at 08:26 UTC found no keyed read of an open policy command. Basis is `OBS-SWER-001`.

## 5. Observations

`OBS-SWER-001` — At those coordinates, inspecting routes in `src/http/mod.rs` and the PostgreSQL instance repository's `execution_escalation.rs` and `assistance_transaction/query.rs` showed a command that can allocate a receipt and case projections that omit its outer key.

## 6. Claims and assumptions

`CLM-SWER-001` — SUPPORTED by `EVD-SWER-001`. Two histories can share the visible case fields yet differ in the original key. No contrary evidence known. The conclusion covers the inspected API only.

## 7. Evidence relations

`EVD-SWER-001` — `OBS-SWER-001` SUPPORTS `CLM-SWER-001` at the same revision, time and environment. The receipt uniqueness pair and projection fields suffice for this distinction. No runtime claim.

## 8. Decisions

`DEC-SWER-001` — The repository owner selects an exact self-read. The caller's own command anchors disclosure. The existing scheduler check is an additional restriction and conveys no general case visibility.

## 9. Contracts

### CTR-SWER-001 — Closed lookup

Svc MUST implement only this wire contract for this read.

`GET /internal/v1/workflow-instances/{workflowInstanceId}/execution-escalation-receipt` carries exactly four query fields once each, `nodeVisitId`, `dispatchIntentId`, `attemptCount`, `lastAttemptId`, and exactly one original `Idempotency-Key` header. No body, caller selector or key in the URL. The reason is fixed to `ATTEMPTS_EXHAUSTED`. IDs are canonical lowercase hyphenated UUIDs except the opaque `lastAttemptId` (`wfeat-` plus 24 lowercase hexadecimal digits) and `idempotencyKey` (64 lowercase hexadecimal digits). Counts are positive safe integers, canonical decimal on input. Versions and sequences are positive safe integers. All numeric result fields are JSON integers. Identity comes from the authenticated direct machine Principal. The caller needs `workflow.execute` and an enabled `GLOBAL_SCHEDULER_READ` binding.

HTTP 200 has exactly one member `evidence`. Its value is null or one closed object with **all** fields below. The first six equal the exact request coordinates and header. The remaining fields come from the committed issuance and its linked request.

```text
idempotencyKey workflowInstanceId nodeVisitId dispatchIntentId attemptCount lastAttemptId
reason assistanceCaseId ownerPrincipalId requestedByPrincipalId
workflowStateVersion eventSequence
```

The original request actor is `requestedByPrincipalId`. Under `SVC_WORKFLOW_OWNER_FOLLOWUP_V1#CTR-OF-001`, this twelve-field projection MUST omit both `requestCommandId` and `decisionCohort` for every caller. Only separately authorized current-Owner case detail can attest them. The issuance Owner is `ownerPrincipalId`. The two numeric coordinates describe the single opening event, with `eventSequence = workflowStateVersion`. No additional, repeated, missing or nullable members. No other response confers evidence. Responses MUST be non-cacheable (`Cache-Control: no-store` on 200).

### CTR-SWER-002 — Publication barrier

Svc MUST verify the original command's direct-token admission class, enabled Principal, scope and binding before any disclosure, and fence authorization, current Owner and workflow state through the publication decision. Credentials, audit visibility and Domain permissions stay unchanged. Successful reads including null and authenticated denials MUST satisfy V18 §13 durable redacted audit and retention. Commit audit before releasing data. Existing unauthenticated denial rules apply. No secret, raw command body, payload or receipt body in audit. No workflow, command, event, timer, queue, activation or binding writes, no receipt acquisition and no outbox consumption. Preserve existing 401/403 semantics, reject malformed inputs with 4xx, and fail closed with 5xx on unavailable authority, audit or storage.

### CTR-SWER-003 — Exact provenance and live case

In one authorization-consistent snapshot Svc MUST require all of the following before returning evidence.

1. Exactly one `SYSTEM_EXECUTION_ESCALATION` receipt for the authenticated Principal and original key. Recompute the existing JCS SHA-256 request hash over `{commandType,workflowInstanceId,nodeVisitId,reason,attemptCount,lastAttemptId,dispatchIntentId}`. Require matching hash, COMPLETED/200, intact response digest, `escalated=true` and the original recorded case, Owner, version and sequence. Never fill missing historical fields from current bindings.
2. Internally bind the unique case request command UUID to a completed successful `REQUEST_WORKFLOW_ASSISTANCE` receipt under the same actor with key `policy-req:<outer command UUID>`. Require that actor as requester and opening event actor. Verify the original case payload and digest, `source=execution_policy`, exact reason, count, last attempt, intent, instance and Visit. The unique matching `ASSISTANCE_REQUESTED` event under this inner command opened that case as `OWNER_PENDING` on that Visit, advanced its version by one and agrees with both original numeric coordinates. Keep this inner command ID internal to the check. Never expose it or cohort on this route, lists, non-Owner requester views, global-coordinator projections, external notifications or wakes.
3. The same active dispatch intent belongs to the same current Visit and live BUSINESS instance at that opening version. Require the sole open case there to be that unchanged OWNER_PENDING case without an escalation, resolution or void. Require the original Owner still uniquely enabled in the enabled Domain with enabled Principal.

Authorized absent, processing, conflicting, negative, stale, foreign or otherwise unproven matches MUST give the same null result without disclosing existence. An unreadable or inconsistent authoritative store MUST fail closed. Null proves neither non-issuance nor a right to submit. Repeated reads rerun these checks.

## 10. Acceptance

### ACC-SWER-001 — Genuine command and identity

- Contracts: `CTR-SWER-001`, `CTR-SWER-002`, `CTR-SWER-003`
- Method: commit a real escalation, lose its response, reopen connections and query twice. Vary actor, key and each coordinate independently. Include an existing case returned as escalated false, missing original Owner, wrong inner receipt and changed Owner at unchanged version.
- Environment: pinned isolated Axum, PostgreSQL and synthetic direct identities.
- Required evidence: revisions, redacted HTTP shapes, joined receipt/event assertions and before/after workflow and outbox counts.
- Expected result: only the genuine live match yields exactly twelve fields without either Owner-only field. Other authorized misses are null. The command and outbox remain unchanged.
- Failure condition: any incorrect positive, extra field, false negative on intact facts or business write.

### ACC-SWER-002 — Negative publication paths

- Contracts: `CTR-SWER-001`, `CTR-SWER-002`, `CTR-SWER-003`
- Method: test absent/repeated/extra inputs, delegated or unauthorized identity, revocation at publication, closed or replaced Visit, audit failure and unavailable store.
- Environment: same isolated stack with controlled fault barriers.
- Required evidence: response classes, committed audit assertions and zero-effect comparisons bound to tested heads.
- Expected result: rejection, null or failure according to the Contracts. No unauthorized evidence. Required audit precedes disclosure.
- Failure condition: a leaked fact, cacheable success, missing required audit on success or authority bypass.

## 11. Alternatives and disposition

`ALT-SWER-001` — Reject POST replay because an absent slot can execute. Reject broadening shared case projections because the outer command belongs to one Principal.

## 12. Migration, compatibility, and rollback

Additive endpoint only. Old callers and all outbox channels continue unchanged. Older records with insufficient evidence stay unverified. Withdrawal makes the read unavailable without touching existing receipts, retention or outstanding duties.

## 13. Open questions

No unresolved normative choices. Accepted on the reviewed scope above. Implementation requires both accepted main revisions.
