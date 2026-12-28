---
spec_id: SVC_WORKFLOW_MODEL3_DELIVERY_BINDING_V1
status: accepted
accepted_by: "Root under explicit delegation by mayf3"
accepted_date: 2026-12-28
accepted_at: "2026-12-28T10:49:22Z"
accepted_reviewed_head: e4cdb8751e553da38376a5b6e6e26077c4514274
accepted_proposal_spec_sha256: 2f87e8d187346012a661899d9c035c74ca91b52c86df68feef69c4719d8c482d
independent_review_result: ACCEPT
independent_review_blockers: NONE
acceptance_delta_class: lifecycle_provenance_only
semantic_delta_from_reviewed_head: none
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
authority_action: NEW
repository: mayf3/svc-workflow
candidate_base: 14479502fcf39396d33383370fb1a0e531ca4351
scope: [model3-opt-in-original-reference-and-submission-binding]
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V18
  - SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V2
  - SVC_WORKFLOW_DEFINITION_GRAPH_DIAGNOSTICS_V1
  - SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
  - SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V4
architecture_authority: SVC_WORKFLOW_ARCHITECTURE_V0_4_12
storage_authority: POSTGRES_STORAGE_CONTRACT_V0_4
external_authorities: []
supersedes: []
superseded_by: null
owners: [mayf3]
---

# Model 3 original reference and delivery binding

## 1. Goal

One original commission entered through a participating Definition can have many materials, iterations and recipients. Check its declared identity once across participating Create writers in the Domain. Retain every material observation. Bind the normal final ADVANCE to all required outputs, receipt submissions from their actual assigned recipients, and a separate review of this exact package. A canceled or archived original must not become a fresh commission by changing the request key, caller or Definition Version.

## 2. Scope and non-goals

Optional constraints on existing Model 3 Context and Submission references. No new node, lifecycle, role, API, command, execution mode, storage relation or mutable business record. No messaging, remote read, artifact fetching, automatic retry, host deployment, automatic enrollment or historical reinterpretation. No change to existing RETURN, absence of annotations, receipt replay, exceptional termination, ordinary actor resolution, Legacy traffic or existing administrative authority.

The upper layer supplies the original's complete canonical reference set, substantive criteria, source or family relationships, materials and exact agreed external operations. It retains responsibility for issuer authenticity, actual retrieval, access, semantic equivalence, contrary evidence, judgment, delivery and reconciliation. Scope is a single Domain's participating versions, not a claim about indistinguishable natural-language tasks or other writers outside this boundary. Binding cannot identify an omitted obligation, an undisclosed alias or a false attestation. A service-level success never implies independent evidence of unattended completion.

## 3. Authority and dependencies

All local references are pinned at the candidate base. Product V18 §§5.1–5.6, CTR-V6-002..007, Architecture v0.4.12 CTR-ARCH-004..010,033..040 and Storage v0.4 §§5–8 govern. ACB V2 CTR-ACB-001..007 remains the exact catalog and PASS rule. Definition Graph Diagnostics V1, Visit Activation Impl V3, Execution Control V3, Prerequisite Orchestration V4 (including CTR-SWPO-009) and accepted invalid RETURN reference semantics remain authoritative for their respective checks. Preserve existing Definition digest and publication authority, create/transition authorization and denial order, transaction locking, receipt failure/replay and query visibility. Original identity remains external. The typed constraints concern references to existing immutable workflow facts only.

Obligation Continuity V1 CTR-OC-001,004,006..008 supplies comparison cases and independent host requirements. Its local recovery component remains separately gated. It does not call these commands or issue receipts. No activation of that component, managed intake, M5 repair or new cross-repository use is authorized. This independent reference rule uses the same layer as ACB without changing ACB. A different authority, external writer, product concept or host privilege requires re-preflight. Implementation requires accepted contracts in its base. Deployment requires separate controlled authorization.

## 4. Current State

STATE-ODB-001. At the candidate base command identity and stored references have different scopes. A successful execution command is a workflow fact. It does not by itself meet the commission.

## 5. Observations

- OBS-ODB-001. Static local Git inspection at the candidate base on 2026-12-28. `command_receipt.rs` scopes replay to a Principal and key. Migration 0036 uses an external reference index with a predicate on cancellation and archive. Ordinary and internal creation share `create_transaction/facts.rs`. Legacy import has another insert in `legacy_import_repository/transaction.rs`.
- OBS-ODB-002. Same coordinates. `transition_helpers.rs` records immutable source Visit, Context, actual author and payload. `acceptance_binding.rs` validates ID coverage and literal PASS. No predicate there binds successive output revisions, consumer readbacks and independent opinions.

## 6. Claims and assumptions

CLM-ODB-001 (SUPPORTED by EVD-ODB-001). Per-request replay and the active index cannot by themselves exclude cross-key recreation. CLM-ODB-002 (SUPPORTED by EVD-ODB-002). Complete criteria can coexist with evidence from another package. Neither claim asserts a live incident. A host maintaining a complete, stable equivalence class and truthful review is an explicit environmental premise.

## 7. Evidence relations

EVD-ODB-001 links OBS-ODB-001 to CLM-ODB-001. Two issuers using distinct keys and references on the same original need not collide in either predicate. EVD-ODB-002 links OBS-ODB-002 to CLM-ODB-002. Two reports with identical accepted IDs and different evidence references are indistinguishable to the binding-only PASS test. Both are source-level counterexamples at the candidate base. Neither establishes deployment state.

## 8. Decisions

DEC-ODB-001. Add a closed opt-in binding on existing schemas. Enforce original-set disjointness in the committing database transaction, and replay the same-Instance evidence chain under its lock. Keep the upper-layer evidence obligation separate. Reject ALT-ODB-001.

## 9. Contracts

All field names are exact, all specified objects closed unless stated otherwise. A UUID is a non-nil canonical lowercase hyphenated string. A digest is 64 lowercase hexadecimal characters encoding SHA-256. Arrays representing sets contain distinct keys. Absent required members, null, wrong type, unknown field, duplicate identity, integer overflow or invalid bound MUST NOT be silently normalized. These rules apply to decoded values under the existing JSON and storage contracts. Ordinary top-level business fields outside the reserved payload members remain governed by their existing schemas.

### CTR-ODB-001 — Closed opt-in

Only the root of a Model 3 Context schema may declare `x-workflow-delivery-binding-v1`. Its value is exactly `{"issuerPrincipalIds":[...]}` with 1–16 distinct UUIDs. This binds an original to its ordinary creating actor, granting no permission. A participating graph has exactly one `x-workflow-delivery-stage-v1` string at the root of every primary ADVANCE submission schema. Along the real primary path, stages must be zero or more `MATERIAL`, exactly one `PACKAGE`, one to eight `RECEIVE` and exactly one `VERIFY` entering a TERMINAL. No extra ADVANCE, bypass, alternate successful path, off-path TASK, nested marker, orphan, misplaced or malformed marker. All other Transition effects have neither marker. RETURN targets must be at or before PACKAGE. TERMINATE and cancellation cannot constitute acceptance. No managed Owner-role Definition can opt in. Only VERIFY carries the existing ACB annotation. All participating TASKs use FIXED_PRINCIPAL except that MATERIAL and PACKAGE may also use WORKFLOW_CREATOR, interpreted at publication as the entire declared issuer set and at execution as the authenticated creator. RECEIVE and VERIFY Principals are pairwise distinct and distinct from all MATERIAL and PACKAGE Principals. VERIFY must also differ from every issuer. A recipient may be the original requester. Distinct UUIDs do not establish distinct human control.

Reject violations at authoritative graph validation and every path to publication before writes, preserving preexisting authority checks and using the existing INVALID_CONTEXT_SCHEMA or INVALID_SUBMISSION_SCHEMA family. Recheck malformed stored bindings at use. Unmarked schemas and their payloads keep existing meaning. Existing schemas still apply conjunctively. Presence of a binding cannot certify satisfiability of arbitrary business JSON Schema. Activation requires a positive end-to-end witness for each adopted template.

### CTR-ODB-002 — Original set at Create

In addition to formal `acceptanceCriteria`, participating Context requires `originalWork` containing exactly `originalId` (UUID), `aliases` (0–15 distinct additional UUIDs, excluding originalId), and `operationIds` (0–32 distinct UUIDs for external operations promised, possibly empty). The catalog freezes the work items. Execution references, request hashes, predecessor, drafts, visits, labels and versions cannot renew them. The externally confirmed complete identity set is originalId plus aliases. No semantic merging is inferred from names, links or matching content. Unresolved identity, an old possible effect or incomplete external coverage requires upstream hold and original-key reconciliation.

Every participating fresh Create path MUST, after normal eligibility and schema checks and before a workflow-fact write, bind the existing authenticated Principal to the issuer set and check the complete identity set against all committed participating originals in the same Domain. No filtering by creator, assignee, version, active state, visibility projection, cancellation, archive, terminal state, or reference. A single overlapping member suffices to reject. Only ordinary Create may enter a marked Version. Retain its native PostgreSQL SERIALIZABLE transaction, including receipt, prerequisite admission, publication barriers, identity checks and commit deadline. In that same transaction require SERIALIZABLE and perform a complete predicate read of the participating originals including the empty case, using the immutable creation Context (revision 1) linked to each Instance and Version, followed on success by insertion of that same claim as ordinary Instance and Context facts. No read from a replica, preflight, cache or externally supplied absence. An earlier snapshot remains an earlier snapshot even after a lock wait. Rely on serializable commit of the entire read and insert, never on the freshness of an advisory lock or of an absence within a pending transaction. In any serial order of successful commits, the later overlapping candidate would have read the earlier immutable member and failed. This argument requires every writer to obey the same predicate or reject. On a definite serialization abort retain only the existing bounded whole-transaction retry with new snapshot and all predicates re-evaluated. Exhaustion is failure, ambiguous commit is never a definite abort, and no outcome-unknown retry is introduced. A collision or invalid binding uses a static existing context-validation denial without identifying the original. A storage failure rolls back and never certifies absence. No new cross-Instance data response. The existing exact successful replay precedes this new check and returns the same issued result. A changed request on the same receipt key remains a conflict. After ambiguous completion, the host may reconcile only the original request.

After native ownership of a fresh command, Legacy import MUST reject a marked target under its own existing validation error before inserting. Combined Legacy revision cannot run on Model 3. Ordinary prerequisite-bearing Create remains supported with its existing semantics. GCR create-and-bind, Owner-managed and native-repair internal creation paths MUST reject a marked target through existing validation before business writes, preserving original command replay and atomic rollback, including the source side. Unmarked GCR and its Event pair remain unchanged. Eligible writers cannot reserve only one alias, issue a separate preflight ticket, or release an original on cancellation or archive. Nonparticipants do not acquire any claim. Exclusivity across the authorized source's complete writer set is an adoption prerequisite, never inferred from a name or a local empty result.

### CTR-ODB-003 — Append observations, preserve provenance

Participating primary ADVANCE carries `delivery` in the submitted object. Every such envelope includes `contextRevisionId` equal to the current formal Context. For MATERIAL it additionally contains only `materials` (1–128 records). PACKAGE carries `materials` (0–128) and `outputs` as below. The cumulative inventory across the entire Instance is the union by observation ID over all earlier successful MATERIAL and PACKAGE submissions plus the current additions. Preserve previous visits through RETURN. Each batch has unique IDs. An exact repeat in another batch contributes once. Changing any field under an existing ID is a conflict. Bound the union to 512 distinct observations. No truncation or eviction. Exceeding a bound blocks the step, retaining prior records for human or authorized resolution under existing mechanisms.

Every material contains exactly the following common fields. EFFECT additionally requires exactly one operationId (UUID in originalWork.operationIds). No other kind may carry operationId.

| Field | Meaning |
|---|---|
| `materialId`, `sourceId`, `revisionId` | UUIDs for the observation, declared provenance group, and immutable source revision |
| `criterionId` | Exact member of the original ACB catalog |
| `kind` | One of EVIDENCE, COUNTER, OPEN, OUTPUT, EFFECT |
| `locatorSha256`, `contentSha256` | Digests of the authorized upstream locator including fragment, and exact material bytes |
| `mediaType`, `byteLength` | 1–96 visible ASCII characters (0x21..0x7e), integer 0..9007199254740991 |

A stronger account at an old locator, a changed version, a mirror, or an opposing claim is a new observation with a fresh materialId. Never deduplicate by locator, title, sourceId or content digest alone. Exact same-group rows cannot automatically credit multiple independent sources. No minimum number of sources or domain-specific quality is inferred. Raw bytes and private locators stay with their authorized source.

A package's outputs cover exactly the catalog once. Each entry contains exactly `id` and `materialId`. The material must be an OUTPUT of the same criterion in the cumulative inventory. A new package may refer to earlier material, but creates a fresh package Submission requiring fresh downstream receipts. This is a fold over native facts, not an editable registry.

### CTR-ODB-004 — Consumer and independent final verification

Replay native events in committed sequence starting with the creation Event, entry Visit and immutable Context. Track the qualified primary prefix, initially empty. Each normal ADVANCE requires a qualified source at the next stage and the actual stage author as specified in CTR-ODB-001. Extend the prefix only for a committed normal transition of this exact Version with matching source and target Visits, Context, native actor, Submission and edge. The candidate is validated before it can count. Thus no required MATERIAL may be skipped. A normal RETURN from a qualified path keeps only the prefix strictly before the target, discards the effective package and all receipts, and preserves the cumulative inventory. Administrative MOVE_TO_NODE retains its existing authority and never earns a stage, even when recorded with effect ADVANCE. It voids the entire qualifying prefix, package and receipts. After such a break eligibility starts afresh only on reaching the entry TASK by that move, another authorized move or a legal normal RETURN. Until then normal ADVANCE is denied, including a repackaging attempt at a non-entry TASK. RETURN and administrative operations retain their ordinary eligibility. No event that leaves the Visit and Context unchanged earns a stage or by itself voids a valid prefix. A missing, inconsistent or unrecognized change of Visit or Context cannot qualify. Retain all earlier material across these breaks. Require the actual fixed or creator Principal at each stage even after reassignment.

RECEIVE has exactly the common contextRevisionId, `packageSubmissionId` (UUID of the latest effective package) and `observations`. Observations cover the package outputs exactly once each, every entry containing exactly `id`, `materialId`, `contentSha256`, `byteLength` and `mediaType` equal to the packaged record. A consumer must obtain and check the real authorized bytes before attesting. Svc compares the submitted observation against the bound reference, and derives actual authorship from the authenticated native Submission. No signer identity from a payload is authoritative.

VERIFY has exactly the common contextRevisionId, `packageSubmissionId`, `receiptSubmissionIds`, `dispositions`, and `operations`. It also requires the ordinary ACB `acceptanceReport` as a sibling of delivery. Its results must additionally reference the matching `materialId` for every criterion. Check all of the following:

- Exactly the required set of current native receipt Submission UUIDs with distinct authorized actual authors in the current uninterrupted PACKAGE → RECEIVE(s) sequence. Verify the same Instance, immutable Context, actual transition and source Visit, committed order, effective package and observed outputs. A prior package, different Instance, forged ID or missing consumer fails. A RETURN breaks the sequence. No historical observation is erased. On any correction, including identical bytes, fresh packaging and all subsequent attestations are required.
- Exactly one disposition per cumulative material, including prior revisions, counterevidence and previously open items. Each contains `materialId`, `result` and `reasonSha256` (digest of independent review grounds). Current outputs must be USED, previous unselected outputs SUPERSEDED. COUNTER requires ADDRESSED. OPEN requires RESOLVED plus exactly one extra field `resolutionId` naming a later introduced EVIDENCE record of the same criterion. Later means a different, later native Submission. EVIDENCE and EFFECT require USED or SUPERSEDED, subject to the selection rule below. A resolution or operation proof must be USED. Every other shape fails.
- Exactly one operation per originally contracted operationId. Each contains exactly `operationId`, `result` equal to CONFIRMED, and `materialId` referencing a distinct USED EFFECT bearing that same operationId. An unselected EFFECT must be SUPERSEDED. Crossed operation references fail even for equal bytes. The host verifies the exact original operation readback before accepting. Unsettled or uncertain outcomes cannot be claimed as confirmed. If no operations were promised the array is empty. A declared assertion cannot prove external effect, authority or delivery by itself.
- Actor independence as in CTR-ODB-001, checked against the authenticated current actor and effective native authors. All ordinary authorization and ACB rules still apply. Only the successful VERIFY primary ADVANCE may be identified as the complete structural binding. No new accepted flag, generic terminal proxy, automatic effect, caller-provided clearance or claim of autonomous completion.

### CTR-ODB-005 — Transaction, privacy, compatibility and rollout

This is a conjunctive validation under the existing Instance lock after native admission and ordinary schema / ACB checks, before workflow-fact writes. Use only same-Instance stored facts, exact Definition Version and immutable Context, with a closed bounded material inventory. Missing or inconsistent facts, unavailable storage or unsupported paths cannot count as empty or complete. Unmarked versions must not scan material history or original claims. No extra permission, role assignment, disclosure, fallback or command. No extra data in query responses, audit or external logs. Never echo observation data or identifiers in new diagnostics.

Missing required submissions retain submission_required. Malformed participating submissions fail through the existing 422 submission validation path. Existing failure receipts, audit and CAS rules are preserved. Any rejected step commits zero business facts. A successful exact replay returns the original result, cannot add a duplicate or be relabeled as a new attestation. Failures and rejections keep original precedence where existing contracts specify it. Business facts stay atomic on rollback. Mixed writers and unexplained preexisting marker occurrences prohibit activation. No unverified downgrade or writer may serve participating versions. Preserve all prior receipts, consumption evidence and material history at rollback. No live workflow changes by installation.

## 10. Acceptance

### ACC-ODB-001 — Authoring and publication

- Contracts: CTR-ODB-001, CTR-ODB-005
- Method: validate and publish a genuine multi-stage graph, then remove, reorder, nest or mistype markers, merge actors, omit final ACB, add a bypass, introduce a managed role or return directly to a receipt.
- Environment: local validator plus isolated service and migrated PostgreSQL.
- Required evidence: reviewed commit, graph verdicts, representative successful and rejected publication readback and earlier authorization controls.
- Expected result: correct explicit opt-in accepted, all invalid bindings denied, historical path unchanged.
- Failure condition: any bypass, implicit opt-in or publication fact on rejection.

### ACC-ODB-002 — Concurrent original references

- Contracts: CTR-ODB-002, CTR-ODB-005
- Method: accept an ordinary first Create and a prerequisite-bearing control. Race different authorized callers and versions with intersecting aliases, including two established snapshots before either insert. Verify an abort or denial, a complete fresh re-evaluation after definite abort, and no ambiguous retry. Test exact replay after lost response, changed request, different Domain, unauthorized issuer, archived or canceled original, marked internal and import exclusion, unmarked GCR and ordinary controls.
- Environment: separate transactions on isolated migrated PostgreSQL. No production instances.
- Required evidence: outcome and exact native instance, Context, Visit, activation and Event differences. Identify all insertion paths in source.
- Expected result: at most one committed original per Domain intersection, prior result recoverable, disjoint originals can proceed.
- Failure condition: second claim, partial workflow state, cross-Domain coupling or stale snapshot acceptance.

### ACC-ODB-003 — Incremental material history

- Contracts: CTR-ODB-003, CTR-ODB-005
- Method: feed same-locator upgrades, same-source mirrors, repeated and mutated IDs, distinct contradictory and open observations, crossed criterion and version, cover maximum and excess size and idempotent replay.
- Environment: executable model, Rust and isolated native transactions.
- Required evidence: explicit retained IDs and lineage, original Submission readback, negative cases and bounded union checks.
- Expected result: every distinct addition survives, an identical repeat receives no second credit, an inconsistent ID is refused.
- Failure condition: lost provenance, conflicting replacement, silent truncation or changing the original Context.

### ACC-ODB-004 — Receipt and independent acceptance

- Contracts: CTR-ODB-004, CTR-ODB-003, CTR-ODB-005
- Method: use two unrelated synthetic commissions, retrieve actual test artifacts, obtain native receipts and independently verify the final report. Inject wrong bytes, wrong actor, omissions, duplicate counts, stale revisions after RETURN, unresolved items, replay of old EVIDENCE as a new resolution, old or cross-instance receipts, crossed EFFECT bindings, unverifiable effects and false PASS. Repeat with two recipients. Exercise administrative skips of a required MATERIAL and a RECEIVE, denied non-entry repackaging, a same-Visit event and full requalification from entry. Check native Event types, Visit and Submission links.
- Environment: isolated PostgreSQL plus native service commands, no external effects.
- Required evidence: immutable Author, Visit, Context, Submission and Event links, accepted bindings and rejected deltas, controls for changed inputs.
- Expected result: only complete structural binding passes. A structurally correct but dishonest assertion remains outside proof of real business performance.
- Failure condition: acceptance after stale receipt, missing obligation, undeclared count substitution or a claim of verified truth based solely on a structural pass.

### ACC-ODB-005 — Delivery controls

- Contracts: CTR-ODB-001..005
- Method: exercise no-marker graph, missing submission, exact success and failure receipt replay, authorization failure, unknown outcome reconciliation, transaction rollback and concurrent stale writes. Bind a checked model of admission, union and exact cover to implementation tests. Include executable tests in existing CI without new permissions.
- Environment: isolated database, real Rust build, local checked proofs and clean-copy instructions.
- Required evidence: source and build identity, executed result and limits, status and receipt readbacks, no production data.
- Expected result: unmarked paths remain compatible. Rejection does not progress business state. Unknown or incompatible provenance holds activation.
- Failure condition: false positive, weaker authority, mixed writer enabled, unguarded downgrade or altered historical binding.

### Contract coverage

| Contract | Acceptance | Evidence class | Covered |
|---|---|---|---|
| CTR-ODB-001 | ACC-ODB-001,005 | graph and publication | YES |
| CTR-ODB-002 | ACC-ODB-002,005 | database concurrency and replay | YES |
| CTR-ODB-003 | ACC-ODB-003,004,005 | append and correction | YES |
| CTR-ODB-004 | ACC-ODB-004,005 | consumption and independent final transition | YES |
| CTR-ODB-005 | ACC-ODB-001..005 | native negative effects, replay and controls | YES |

## 11. Alternatives and disposition

ALT-ODB-001. Reject relying solely on externalReference, client-generated deduplication, locator filtering or catalog counts. See CLM-ODB-001..002. Reconsider only if an authoritative existing path demonstrates equivalent coverage, persistence, independence and original-key isolation.

## 12. Migration, compatibility, and rollback

No DDL, bulk data change, historical registration or change to unannotated schemas. Before activation inventory both marker names in stored schema positions and confirm every serving writer and restoration candidate supports this binding. Reject unexplained prior uses. Authorize new definitions and business rollout separately. Freeze new participating traffic before rollback. Only a compatible verified build may serve enrolled traffic. Without one, preserve the commits and hold the affected lane. Never drop evidence to regain availability.

## 13. Open questions

No unresolved semantic decision or partial supersession. Authoritative acceptance, independent review and merge are separate from verification, adoption and operating authority.
