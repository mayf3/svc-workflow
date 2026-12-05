---
spec_id: SVC_WORKFLOW_EXECUTION_CONTROL_V4
title: Directed admission of a committed Agent Visit
status: proposed
spec_kind: implementation
authority_level: governing_spec
implementation_authority: contracts
production_apply_authority: none
repo: mayf3/svc-workflow
revision: proposal-1
candidate_base: ad24b568503c03266abdca9383be2a81b4661281
scope:
  - svc-owned-execution-control
governed_by:
  - SVC_WORKFLOW_PRODUCT_BOUNDARY_V13
external_authorities:
  - repository: mayf3/dsh-agent-core
    authority_id: AGENT_CORE_WORKFLOW_EXECUTION_CONTROL_V5
    revision: 372d5896d130812ec265e7097b62c63f55d4c536
    relation: constrained_by
supersedes:
  - SVC_WORKFLOW_EXECUTION_CONTROL_V3
superseded_by: null
owners:
  - mayf3
---

# SVC_WORKFLOW_EXECUTION_CONTROL_V4 — Directed admission of a committed Agent Visit

**Proposed for independent review.** Svc owns the committed Visit, its Dispatch Intent, its readiness projection and its obligation to hand it over. Core owns admission, attempt identity, runtime delivery and execution. An ACK on this channel records exactly when Core has durably assumed responsibility for the original Visit's first attempt. This proposal carries the whole V3 authority in Appendix A. The deltas below apply only to explicitly enrolled activations.

## 1. Goal

After A commits a valid transition into an agent-assigned B, the transaction's actual B reaches the correct executor through its own Dispatch Intent. A current, eligible B can be admitted with global discovery and all HR jobs off. Crashes, delayed packets, temporary ineligibility and retained old kicks have an auditable outcome under the original identity.

## 2. Scope and non-goals

Scope covers fresh ordinary model-3 BUSINESS Agent activations from create, ADVANCE or RETURN, their local transport responsibility and a bounded point read for the designated recipient. Classification follows canonical Principal type and execution class. It covers the first attempt only. Contracts for a subsequent authorized attempt, an assistance case, a human decision, cancellation, administrative override and business completion belong to their existing owners. Model 1/2 migration, reassigning a Visit, replaying historical cases, revising Definition graphs, Personal workbench behavior and credentials provisioning are outside this change. Composite commands that call the same ordinary create path preserve their own Event and receipt cardinalities. The separately authorized recovery writer in `admin_recovery_repository/override_transaction.rs` remains outside enrollment.

## 3. Authority and dependencies

The selected route is whole-authority SUPERSEDE, docs first, EXEC_PLAN and CONTROLLED assurance. The proposed direct predecessor is V3. V1 and V2 retain their existing historical successors. Product V13 §§8–8A gives Svc activation ownership and bounds Scheduler visibility. Architecture V0.4.7 §§5.2, 5.7–5.8 bounds the projection, trust and eligibility semantics. Storage V0.3 governs business-command receipts and Events. Visit Activation Impl V3, Prerequisite Orchestration V4 (`CTR-SWPO-004/005`), Owner Obligation Workflows V3, Work Eligibility Projection V2 and Dispatch Intent Keyset Continuation V1 continue to govern their respective subjects.

V3, the local authority map and operative source were compared at `ad24b568503c03266abdca9383be2a81b4661281`. The Product V13 and Architecture V0.4.7 files named by that map are missing from that tree. Their complete texts were read at `17c47b544b976f05be051224370c60816e25cf9b`, which is a separate restoration candidate. Before acceptance, establish the actual main-branch parent closure and review the precise information boundary in §13. Architecture and Storage IDs with historical dotted-version spellings are identified here by exact file, outside the strict governing-Spec ID array: `docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_7.md` and `docs/contracts/POSTGRES_STORAGE_CONTRACT_V0_3.md`.

Core's existing authority is pinned in frontmatter for compatibility. The matching proposed successor is `mayf3/dsh-agent-core#AGENT_CORE_WORKFLOW_EXECUTION_CONTROL_V6`, authoring base `372d5896d130812ec265e7097b62c63f55d4c536`. Pair exact independently reviewed semantic revisions in the acceptance record. No change here accepts the peer, grants it writes or authorizes either deployment. V4 source work requires effective accepted local Contracts in the actual implementation base and resolution of the paired protocol. Production activation, DDL execution, configuration, rollout and backlog disposition each remain operations under their own mandate.

## 4. Current state

`STATE-DHA-001` — As observed 2026-12-02 in local Git, the normal Svc producer emits a kick containing the exact new target. The Core consumer at the cited base wakes a coalesced global pass. Existing code and the prior isolated test cover that path. The proposed directed endpoints and receipt are absent from these source coordinates. Basis: `OBS-DHA-001..003`, `CLM-DHA-001`.

## 5. Observations

| ID | Source inspected in local Git on 2026-12-02 | Result |
|---|---|---|
| OBS-DHA-001 | Svc base above, `src/store/postgres/workflow_instance_repository/{create_transaction/facts.rs,transition_transaction.rs}`, `src/store/postgres/outbox.rs`, migrations 0023, 0027, 0028, 0032 | Ordinary model-3 Agent entry writes the activation in the Visit transaction. The kick payload contains the three UUIDs. The outbox key is unique by kind and event key. The current outbox schema constrains kinds. |
| OBS-DHA-002 | Same base, `src/http/handlers/dispatch_intents.rs`, `query_ready_intents.rs`, `query_dispatch_intents.rs`, `query_visibility.rs` and `owner_obligation/guards.rs` under `src/store/postgres/workflow_instance_repository/` for the repository modules | READY combines scope, direct token, enabled Principal and scheduler binding, active BUSINESS intent, active Domain, due time, case exclusion, managed-node gate and prerequisite projection within the database read snapshot. |
| OBS-DHA-003 | Core base above, `packages/product-api/src/workflow-execution-routes.js`, `packages/production-runtime/src/workflow/capability-runtime.js`, `packages/workflow-execution/src/engine.js` | Kick validates three UUIDs, then coalesces a poll. Existing poll admits eligible items from the READY feed. |

## 6. Claims and assumptions

`CLM-DHA-001` (SUPPORTED) — A successful V3 kick alone cannot distinguish admission of B from a poll that admits another Visit or none. Source observations establish this at the pinned revisions. They provide no count of effects in production.

## 7. Evidence relations

`EVD-DHA-001` relates `OBS-DHA-001..003` to `STATE-DHA-001` and `CLM-DHA-001` (SUPPORTS). Provenance, method, date and scope are in §§4–5. The stage investigation [Successor dispatch and personal workbench](../investigations/SUCCESSOR_DISPATCH_AND_PERSONAL_WORKBENCH_20261202.md) records a real, isolated legacy recovery with missed kicks. Neither it nor the abstract handoff models close the implementation or paired interoperability acceptances below.

## 8. Decisions

`DEC-DHA-001` (proposed, owner mayf3) — Give a freshly enrolled Dispatch Intent a transport obligation addressed solely to its original Visit and recipient. Preserve V3's coalescing kick and periodic compatibility path for legacy work. A pointer, poll wake, returned HTTP status or fresh workflow transition cannot substitute for Core's first-attempt receipt.

`DEC-DHA-002` (proposed, owner mayf3) — Resolve readiness from authoritative Svc facts and resolve admission from the original Core ledger. Use one durable responsibility per original triple. Repair redelivers that triple. A periodic sweep may service already recorded obligations. Neither an HR persona nor a scan of workflow instances discovers ordinary directed work.

| Inherited clause | V4 disposition |
|---|---|
| V3 V2-body §3 / CTR-SWEC-002 and V3 Deltas 1–5, ACC-P0B-001..010 | The three V3 channels keep their flags, claim, retry, dead-letter, ordering and settlement contracts. Add a separately selected directed kind with §9 settlement and retention. The V3 kick's cap and generic 2xx rule remain exclusive to its compatibility semantics. |
| V3 carried §7 / CTR-SWEC-006, §8 / CTR-SWEC-007; carried test obligations | Keep the due filter, ordering, minimum record and legacy kick contract. For enrolled work only, replace the kick producer and its global-poll correctness fallback by the directed obligation; add a recipient-bound exact read using the same READY evaluator. |
| CTR-SWEC-001, 003–005, 008–010, Owner-obligation delta and all remaining carried Decisions, Contracts and Acceptances | Carry in full, including canonical forum binding, Owner assistance and execution-evidence privacy. The original acceptance checks remain required for their V3 cases. |

## 9. Contracts

### CTR-DHA-001 — Enrollment and atomic production

Define `K=(workflowInstanceId,nodeVisitId,dispatchIntentId)` using the three UUIDs of the actual committed successor, with `dispatchIntentId=workflow_activations.activation_id`. Sender configuration MUST select a defined producer cohort and a paired recipient. Default is enrollment off. For a newly enrolled ordinary model-3 BUSINESS `DISPATCH_INTENT`, the actual command transaction MUST atomically persist the target Visit, activation, original receipt/Event under their current cardinalities, and exactly one independent transport obligation `DIRECTED_ADMISSION` for K. Its peer and mode are immutable. A RETURN that revisits a node gets a fresh Visit and activation. An initial Agent Visit follows the same rule. Transaction rollback leaves zero committed new obligations; same-command replay adds zero. A second producer trying to bind the same intent to a different Visit, Instance or peer MUST fail closed and surface an integrity error. There is no additional business Event, command receipt, state-version increment or HTTP send inside A's command transaction.

For one enrolled K the normal producer MUST write only the directed obligation. For pre-existing or non-enrolled work preserve the established V3 channel and applicable scope. HUMAN, TERMINAL, NON_BUSINESS_TEST and model 1/2 MUST create zero V4 obligations. No backfill or old kick reinterpretation is enabled by this Spec.

### CTR-DHA-002 — Bounded custody and identity of the point read

The only new Svc read is `GET /internal/v1/dispatch-intents/{dispatchIntentId}/ready?workflowInstanceId=<uuid>&nodeVisitId=<uuid>`. Require exactly one of each query name and all three well-formed UUIDs. Malformed path yields 400 and malformed/missing/duplicate or extra query fields yield 422, with no existence detail. Whole-request authentication and scope precede data access.

Require verified direct access token for Svc, `workflow.read`, enabled Principal, enabled `GLOBAL_SCHEDULER_READ` in the consistent read snapshot **and** the specific configured Core reader to whom Svc addressed this durable K. Svc MUST establish that the K is enrolled and has been offered for dispatch to that same recipient through its own durable sender record before admitting a point read. Record the offer durably before network send, without acknowledging delivery. The reader is an authenticated machine identity bound by the configured pair; possession of UUIDs grants no right. Ordinary schedulers, other authorized readers and admins gain no new visibility. Fail closed on role or recipient configuration change. Reject invalid authentication with 401 and authenticated denied scope/directness, disabled Principal or missing scheduler role with the existing nondisclosing authorization denial. After these gates, any missing, unenrolled, never-offered, misbound or wrong-recipient triple yields the same opaque 404. Return no partial match, lists, neighbors or alternate target.

### CTR-DHA-003 — Exact current READY predicate and response

Svc MUST look up the one original triple directly, using indexed equality before any pagination; the read MUST NOT walk the READY feed or substitute the first record. In one consistent authorized snapshot, prove the exact activation, Visit, Instance, BUSINESS execution class and task's Agent identity. Establish that this is the current Visit with an open `DISPATCH_INTENT`; require non-cancelled, unarchived Instance, enabled Domain, no `OWNER_PENDING` or `HUMAN_REQUIRED` for that Visit, and effective `nextEligibleAt <= now()` using the latest eligibility Event (tie-break by Event ID) or server-authored initial time. Apply the same managed-node and root prerequisite evaluators as `list_ready`: each applicable projection must be READY. Reuse its existing canonical Principal and time fields. Inconsistent joins, identity mismatches or unreadable evidence MUST fail closed. A transport retry clock cannot affect business eligibility.

| Svc GET response | Meaning for that recipient and original K |
|---|---|
| 200 `{"status":"READY","item":{…}}` | `item` has precisely the existing READY row fields `workflowInstanceId,nodeVisitId,dispatchIntentId,ownerPrincipalId,nextEligibleAt,createdAt,updatedAt,readinessStatus` with `readinessStatus="READY"`. Compare every UUID before use. |
| 200 `{"status":"WAIT","workflowInstanceId":…,"nodeVisitId":…,"dispatchIntentId":…}` | The recipient already has this K. Current evidence does not permit admission. This includes future eligibility, disabled Domain, retained/archived work without irreversible retirement proof, open assistance, and non-READY prerequisite or managed-node projection. No blocker details. |
| 200 `{"status":"RETIRED","workflowInstanceId":…,"nodeVisitId":…,"dispatchIntentId":…}` | Svc has an immutable closure for the exact activation, a proved permanent cancellation, or committed history proving this exact Visit has been permanently left. A later RETURN has another Visit ID. Absence from a page, archive alone, an error or a mismatched triple provides no retirement proof. |

A read/snapshot failure is a nondisclosing 5xx. Inconsistent lineage is an unknown, fail-closed outcome. An existing evaluator that returns a *defined non-READY projection* can produce WAIT. Neither WAIT nor RETIRED reveals owner, timing, Domain, evidence, assistance, context or business payload. The existing raw and READY list routes, grants, pagination and bytes MUST retain their prior behavior. The exact read is observational. Current-at-read READY alone cannot atomically authorize a cross-store side effect: Core still applies its existing Visit/attempt and execution side-effect fences. Svc command validation remains authoritative at later writes.

### CTR-DHA-004 — Transfer and durable admission receipt

Svc MUST address the configured paired Core route `POST /workflow-execution/directed-admissions`. The closed JSON body contains the three UUID fields of K only. Reject aliases, duplicates/ambiguities, foreign fields and any caller-selected actor, assignee or attempt. Each retry sends exactly the same K to the same peer. Use authenticated service transport for the fixed receiver and a specifically authorized sender. Reuse existing authorized identity mechanisms for Core `workflow.execute`; do not reuse a forum, user, Owner wake or V3 kick credential by implication. Scope alone is insufficient. Require a trusted origin, verified TLS outside isolated loopback, no redirects or credential logging. The body supplies neither a destination URL nor credentials.

The proposed paired interface is:

| Core POST response, only over authenticated transport | Svc interpretation |
|---|---|
| 200 `{"status":"ADMITTED","workflowInstanceId":…,"nodeVisitId":…,"dispatchIntentId":…,"receiptId":"…"}` | Only a persisted, subject-matching receipt with a nonempty string equal to the original first Core `attemptId` acknowledges transfer. Every same-K replay, including legacy-first admission, returns the canonical original ID. |
| 200 `{"status":"WAIT","workflowInstanceId":…,"nodeVisitId":…,"dispatchIntentId":…}` | No confirmed transfer. Keep pending and retry the same K under backpressure. |
| 200 `{"status":"RETIRED","workflowInstanceId":…,"nodeVisitId":…,"dispatchIntentId":…}` | Candidate for stale closure only under CTR-DHA-005. No receiptId and no execution authority. |

Accept only the exact field set and K for each variant. The peer contract must first look up existing durable same-K admission before relying on current READY, then serialize all competing initial-admission paths under the Visit fence. If an attempt exists return its receipt, including after B progressed. If fresh, the peer may admit only the original READY K for its actual owner. Committed admission must survive restart with the original attempt identity and durable responsibility to deliver/recover it. A coalesced kick, 202 response, receipt for another K, busy/in-flight marker, or acceptance into volatile memory is never ACK. Local Svc stores receiptId for handoff audit only; attempt/session policy and external effects remain Core's.

### CTR-DHA-005 — Settlement, race and acknowledgement loss

An obligation is `PENDING` until it either becomes `ACKED(K,receiptId)` or `STALE(K,localProof)`. Persist a verified ADMITTED result atomically with settlement, comparing kind, K, expected current status and existing receipt. Concurrent duplicate ACKs for the same K/receiptId converge; incompatible receipts or conflicting completed dispositions MUST surface as integrity incidents and must never overwrite evidence. Successful ACK records no Agent start, business completion, assistance resolution or new work.

To settle STALE, first obtain an authenticated exact RETIRED reply under the pair contract: Core must have checked and ruled out prior committed same-K admission under its admission fence and sealed that determination against in-flight or later fresh initial claims. If durable exclusion cannot be established, Core can return WAIT or an unknown failure. Then in the Svc settlement transaction independently recheck the permanent original-K fact listed in CTR-DHA-003 and retain the local fact reference. A local closure alone after a possibly successful POST, a remote 404 or an unverified remote RETIRED must leave the transfer unresolved. Lost response after Core commit, Svc crash before ACK settlement and replay after Visit departure all require the original POST and canonical receipt. No new attempt identity or activation may be minted to learn the outcome.

### CTR-DHA-006 — Bounded autonomous recovery without operating-persona polling

Workers MUST only drain durable selected directed responsibilities, with bounded batches, concurrency-safe claim/release, finite transport timeouts and fair, capped-backoff re-offer. Separate HTTP work from the authorized read transaction; do not hold an activation/command lock across a network call. A crash must release or expire a worker claim. A single-connection Svc pool must be able to serve the exact callback while a worker awaits Core; do not occupy that sole connection across the POST. Per-K backpressure prohibits overlapping unbounded sends, new activation or peer substitution. Delay and attempt diagnostics remain separate from workflow eligibility. Keep bounded sanitized counters, last classification and next retry time for maintenance. The audit must expose K, peer, pending age, receiptId or local stale basis to authorized operators without workflow bodies, bearer material or raw peer errors.

WAIT, 401/403, timeout, transport uncertainty, 3xx, 4xx, 5xx, malformed or mismatched ACK never settle. Configuration or structural failures must raise operational diagnostics, retain responsibility and permit automatic re-offer after repair with the same K. The V3 12-attempt terminal dead-letter policy does not apply to the new kind. Fair resumption after process restart and an eventually available/authorized pair are explicit liveness assumptions. With those assumptions a persistently READY K eventually yields its receipt, and a temporarily WAIT K can progress when its real gate reopens. Backpressure on one K or peer must not starve another eligible K, Forum events or Owner wakes. Repair is a bounded scan of *outstanding obligations*, including stuck leases, on startup or a retry schedule; it never uses HR cron, business-node names, global Instance lists, or the ordinary feed as its source of directed targets.

### CTR-DHA-007 — Coexistence, rollback and retirement

Enrollment and draining are independent controls, initially off, with no implicit inheritance from the V3 Forum/kick switches. Persist mode/peer per K. Enroll only new matching BUSINESS activations on an explicitly scoped, compatible pair. Enabling new births requires the receiver, read identity and bounded recovery to be available. Old rows, V3 raw/list/kick and already accepted Core attempts retain their contracts. No history rewrite, synthesized outbox from all current rows, or bulk dead-letter requeue. A compatibility discovery path that already owns the original first attempt must participate in the same Visit fence and replay the same receipt. During steady directed operation, ordinary first admission of enrolled work is driven by its own K. If old and new consumers cannot distinguish cohorts or share the fence, keep enrollment off. Existing public feeds need no schema change to stop an old broad consumer in an isolated enrollment cohort.

Rollback first stops **new enrollment**. Keep a V4-capable receiver, point-read and drainer serving existing directed responsibilities. If transport must be paused, retain visible pending/unknown rows and later resume the same K. No conversion into kicks or blind delivery to another executor. A binary downgrade that cannot preserve/serve remaining responsibilities must wait for a verified drain or retain a compatible recovery worker. Retire the V3 kick/periodic normal path only in an explicitly migrated cohort after measuring remaining legacy obligations, unknowns, in-flight requests, receipt retention, recovery and rollback feasibility. Global removal, historical conversion, production changes, and removal of other reconcilers require separate authority.

## 10. Acceptance

These definitions require synthetic BUSINESS fixtures, disposable PostgreSQL and service entry points. For each execution record exact revisions, flags, schema, commands, original K, attempt identity, effect counts and restart boundaries. A controlled peer test double can close Svc failure branches. Paired positive and race cases require the real peer's persistent ledger.

| ID | Contracts | Method and environment | Required evidence | Expected result | Failure condition |
|---|---|---|---|---|---|
| ACC-DHA-001 | CTR-DHA-001 | Create, A→B, RETURN to the same node, concurrent replay, reject and inject rollback after the directed write in real Svc+PG. Exercise HUMAN, TERMINAL, model 1/2, NON_BUSINESS_TEST and emergency override. | Command receipt, Event count/version, Visit, activation and outbox rows for each request. | One new eligible obligation per fresh K, original receipt and Event cardinality; re-entry gets fresh IDs; zero in negative cases. | Partial commit, duplicated channel, fabricated K, enrollment of excluded case or precommit network send. |
| ACC-DHA-002 | CTR-DHA-002, CTR-DHA-003 | Authenticated point reads with two Domains and two recipient identities. Vary expired/wrong-audience token, delegation, scope, Principal/role, other enabled scheduler, non-offered and wrong/malformed keys, duplicate parameters. | Response status and allowlisted envelope, role/offer binding, populated-database query plan, business fact counts. | Only the addressed authorized reader can access an offered K; missing/misbound/non-offered look identical; direct indexed read without global pagination. | Existence/blocker leak, grant by UUID, unexpected fields, global scan or business mutation. |
| ACC-DHA-003 | CTR-DHA-003, CTR-DHA-005 | Compare point and complete READY list at equivalent source snapshots. Vary eligibility time, assistance, managed-node and root gates independently, disabled/re-enabled Domain, archive, cancellation and RETURN; inject a database read error. | GET and list bodies, initial/latest eligibility and closure identities, original/current Visit and database times. | For consistent current K, READY iff K belongs to the full READY result; WAIT can become READY; RETIRED needs permanent evidence. Existing raw and READY list regressions pass. | Readiness based on a raw page, cached supplier state or timer alone; retirement on lookup failure or archive alone. |
| ACC-DHA-004 | CTR-DHA-001, CTR-DHA-003, CTR-DHA-004, CTR-DHA-006 | Real Svc+PG and Core+ledger/runner. Disable ordinary global discovery, periodic poll and HR jobs. Commit A→B with enough earlier unrelated READY Visits C to occupy a page. | Original POST, exact GET, B's committed first attempt and receipt, commit/admission times, executor start if observed, trigger and route-call counts. | B receives the original attempt, zero global reads/ticks or C admissions attributable to the signal. Report actual start and business result separately. | Hint/2xx counted alone, scan dependency, wrong owner or substituted Visit. |
| ACC-DHA-005 | CTR-DHA-004, CTR-DHA-005, CTR-DHA-007 | Race POST with a duplicate, compatibility claim, restart, cancellation/RETURN and an in-flight stale READY. Drop ACK after Core commits; crash Svc before local settlement, progress B and replay. Inject legacy 2xx, malformed and cross-K ACKs. | Durable ledger and retirement serialization, original attemptIds, Svc states before/after commit, response body and actual effect counts. | Already admitted K always returns its first attemptId. For never-admitted K, sealed absence plus irreversible Svc proof gives STALE. Ambiguous cases retain responsibility. | Second first attempt, late admission after sealing, remote-only retirement, overwritten/missing receipt or blind new effect. |
| ACC-DHA-006 | CTR-DHA-005, CTR-DHA-006 | Crash during claim, POST and settlement; simulate auth, throttling, 404, 503, false 2xx and WAIT past twelve deliveries. Repair peer with another K, Forum and Owner wakes pending. Use single-connection Svc pool. | Bounded sends, retained state, retry deadlines, sanitized classifications, independent progress and real final receipt after restart; HR/list calls counted. | Pending survives each uncertain outcome; same K recovers, other work progresses, zero HR/global discovery, callback can acquire the only Svc connection. | Silent drop, storm, starvation, self-deadlock, secret leakage or retry treated as permission to start. |
| ACC-DHA-007 | CTR-DHA-001, CTR-DHA-004, CTR-DHA-007 | Mixed-version isolated upgrade/rollback. Seed historic V3 rows in each disposition and a new V4 admitted/WAIT pair. Attempt enable without a compatible pair. Stop enrollment before draining old V4 work. | Schema, unique-key conflict negative, per-mode obligations, before/after historic rows; V3 suite and old-reader/new-writer results. | Defaults retain V3; scoped crossover converges on one original receipt. Every V4 pending/unknown retains a capable custodian through downgrade. | Old row conversion, new kind settled by old worker, missing custody, duplicated first attempt or silent downgrade. |

For every committed directed K the local responsibility is exactly one of pending, ACKED with an original receipt, or STALE with its local proof. Core's restart-stable first-attempt identity is a partial single-valued function of K. ACKED implies that function equals the recorded ID. STALE requires sealed absence and irreversible Svc evidence. These are safety properties even during outages. Eventual ACK requires renewable readiness, eventual peer and storage availability, and fair retry. Connect the abstract transitions to actual commit points and execute the two-store race tests before claiming implementation conformance.

## 11. Alternatives and disposition

- `ALT-DHA-001` — Treat a successful kick as B's admission. A coalesced poll may never return B and has no same-attempt receipt.
- `ALT-DHA-002` — Have HR find and dispatch outstanding tasks. This introduces another discovery source and loses A's precise committed destination.
- `ALT-DHA-003` — Introduce a distributed transaction or Svc execution ledger. Each service can commit its own facts and exact-key readback can resolve the uncertain interval.
- `ALT-DHA-004` — Retire on 404, local departure or exhausted retries. A successfully admitted attempt may already have progressed after its ACK was lost.

## 12. Migration, compatibility and rollback

Use additive operational storage for the directed kind, immutable recipient binding, sender offer, claims, settlement fields and durable proof references. Existing `workflow_outbox` has a closed kind check and `UNIQUE(outbox_kind,event_key)`. Use a deterministic local event key per directed activation and database-enforced uniqueness of its K binding. Verify that collisions preserve the stored triple and peer. An unconditional `ON CONFLICT DO NOTHING` cannot conceal inconsistent bindings. Bound exact lookup and due-pending batches with indexes. Preserve terminal handoff evidence and cross-version replay. Migration must retain all old rows, IDs and existing command receipt/Event behavior. Dropping data to permit downgrade is forbidden.

Before enrollment, verify both directions of service identity, exact-read availability, the receiver's real durable fence, monitoring, and rollback that stops only new births. Before retiring the compatibility consumer in its cohort, inventory remaining legacy work, in-flight and unknown handoffs, pending age, duplicate receipts, source of first admission and rollback coverage. Show that every outstanding directed K continues to have a capable custodian. A legitimate WAIT can remain outstanding. An empty READY page cannot establish completion of the inventory.

## 13. Open questions and acceptance blockers

1. Bind the restored effective main-branch parent revisions at acceptance review. A restoration candidate gives an inspectable text but cannot activate missing parents on the named base.
2. Product V13 §8, Architecture §5.2 and `CTR-SWPO-005` limit ordinary global reads to minimal active due/READY information. The proposed negative answers apply only to a paired recipient's already offered K and give only transport control status. Obtain an explicit higher-authority compatibility determination at the reviewed coordinates. If the parent reserves or prohibits even this recipient-specific disclosure, obtain the required higher-authority successor **before accepting** this Spec. This proposal cannot extend a grant or the ordinary global feed.
3. The raw V1-V3 frontmatter at the authority base leaves V1 accepted, V2 superseded and V3 naming both V1 and V2. The repository lifecycle validator reports five existing errors on that unmodified family, including competing V1 successors. Adding proposed V4 yields the same five diagnostics. Before acceptance, resolve that pre-existing authority conflict through its own historical-closure review. This proposal does not edit predecessor metadata.
4. Independently review the peer successor's exact semantic revision and how it proves first-attempt identity, cross-path serialization and sealed absence. Each repository's owner controls its own acceptance. A mock peer cannot establish cross-repository conformance.

The proposed wire choices are fixed for review. Acceptance and implementation authorization remain open. A later docs-only acceptance transaction must update the V3 direct backlink and authority map atomically with V4 status. This draft leaves those accepted records untouched.

## Appendix A. Entire V3 authority and historical files

The only V4 lifecycle record is the frontmatter at the beginning of this file. Below the marker is the complete V3 body with its nested inherited material, byte for byte. Historical headings, status statements and branch references apply to the predecessor. The disposition in §8 defines V4's bounded changes. Full originals, including their original frontmatter, are recoverable from Svc `ad24b568503c03266abdca9383be2a81b4661281`.

| File under `docs/specs/` | Git blob | SHA-256 of whole historical file |
|---|---|---|
| SVC_WORKFLOW_EXECUTION_CONTROL_V1.md | `001f77c13e3475ebc953a785ba2d1991d099649d` | `599adb3b424785d80ce4229027d4c280626c543c2c29ba899aea86aa07cdcac2` |
| SVC_WORKFLOW_EXECUTION_CONTROL_V2.md | `e528b2f10733f48187ef88a99e696f9df0c5bed3` | `ddf49847f9416af3f06ee80d73d575314844c7d44c21959dcc6e3013dc4c8016` |
| SVC_WORKFLOW_EXECUTION_CONTROL_V3.md | `7c6c5d1de1d1f6e1a580521f01fce90f1c2de2b2` | `7c605ac8658c09b72e792f268ff163f2d4c2cf69162bf4e5870c3fdf00700201` |

Hash `git show ad24b568503c03266abdca9383be2a81b4661281:docs/specs/<file>` to verify each original. For V3 exclude its first YAML block through the closing delimiter and newline, then compare the remaining bytes with everything following the marker line below.

<!-- BEGIN EXACT V3 BODY -->

# SVC_WORKFLOW_EXECUTION_CONTROL_V3 — proposed whole-authority successor

Whole-authority successor to `SVC_WORKFLOW_EXECUTION_CONTROL_V2` (accepted).
DOCS-FIRST: this document is authored and accepted independently of any
implementation PR; the existing implementation (branch
`feat/outbox-three-channel-kick-v1`, reviewed PASS by independent architecture
review R3 and independent QA at head `83bfd61`) is routed as REUSE after this
Spec is accepted, per SPEC_GOVERNANCE_V1. Production apply, migration
execution on production, deployment, and activation remain unauthorized.

The V2 predecessor body is carried forward verbatim below; where a carried
clause conflicts with the V3 bounded delta in the next section, the delta
governs. The complete amended-clause citation map is stated per clause.

## Bounded contract delta over V2

### Delta 1 — per-channel reconciler enablement

REPLACES: V2 §4 enablement sentence ("Config env (all required to enable;
otherwise the reconciler sleeps and logs honestly)") in its entirety, and
AMENDS V2 §3's reconciler-start premise.

The outbox reconciler's three channels are configured independently:

- `FORUM_EVENT` — unchanged env contract (`WORKFLOW_FORUM_SYNC_ENABLED` +
  `WORKFLOW_FORUM_AUTH_BASE_URL` + `WORKFLOW_FORUM_CLIENT_ID` +
  `WORKFLOW_FORUM_CLIENT_SECRET`; `WORKFLOW_FORUM_ORIGIN` default
  `http://127.0.0.1:3460`; audience `svc-forum`). Absent master switch leaves
  the forum channel dormant.
- `EXECUTION_KICK` — new explicit flag `WORKFLOW_EXECUTION_KICK_ENABLED`
  (`1|true|TRUE` = on; any other non-empty value = off; absent = legacy
  nesting: the forum master switch enables the channel when
  `WORKFLOW_EXECUTION_KICK_URL` + `WORKFLOW_EXECUTION_KICK_TOKEN` are
  present).
- `OWNER_ASSISTANCE_WAKE` — new explicit flag
  `WORKFLOW_OWNER_ASSISTANCE_WAKE_ENABLED` with the same precedence rules;
  V2's wake env semantics otherwise unchanged (partial wake configuration is
  retained as a sanitized fail-closed error — the channel stays active and
  every attempt fails closed with the sanitized message, never silently
  dark).

Explicit flags win over legacy nesting in both directions (an explicit
disable suppresses a channel even when the legacy nesting would enable it).
The loop starts when ANY channel is active and stays fully dormant with an
honest startup line when none is. A disabled channel never reads, claims,
retries, or settles its rows.

Compatibility statement (supersedes any "byte-compatible" claim): when the
forum master switch is absent/off, behavior is identical to V2 (fully
dormant unless explicit flags enable channels). When the master switch is on
and the forum credential trio is complete, behavior is identical to V2. In
the single remaining corner — master switch ON, forum credential trio
INCOMPLETE, kick URL/token present, no explicit flag — V2 kept the entire
reconciler dormant (kicks undelivered), while V3 enables only the kick
channel. That corner is the intended production F1 remediation (2026-11:
1277 pending rows with attempt_count = 0), is test-backed
(`kick_only_env_starts_the_reconciler_without_any_forum_dependency`), and is
a deliberate, ratified-by-this-Section departure — not an undocumented
compatibility claim.

### Delta 2 — kick failure classification

REPLACES: V2 §3, `EXECUTION_KICK` bullet ("mark `delivered_at` on 2xx/4xx
(4xx = permanent … only 5xx/network retry)") in its entirety.

For `POST /workflow-execution/kicks` (Bearer token with `workflow.execute`;
the Agent Core contract returns 200 `{ok:true, kicked|coalesced}`):

- 2xx — delivered.
- 401/403 — authentication/authorization failure: retryable with the V2
  backoff, NEVER marked delivered. A token misconfiguration must never be
  settled as a successful delivery; the due-poll loop remains the
  correctness path.
- 408/409/429/5xx — retryable with the V2 backoff. The kicks contract has no
  409 semantics; a 409 is an unexpected condition, retryable and bounded by
  the Delta 3 cap.
- Transport failure or timeout — the delivery outcome is UNKNOWN; retryable.
  Replay is safe by the V2 kicks contract (a kick triggers one coalesced
  poll; kicks never stack; the one-attempt fence makes double triggers
  harmless). Redirects are never followed (redirect policy disabled); any
  unexpected 3xx is classified by the catch-all below.
- Any other non-2xx status — including unexpected 3xx — is treated as the
  receiver deterministically rejecting the request: permanent.

Every kick request carries the stable `Idempotency-Key` header (the outbox
`event_key`) for audit/replay correlation.

### Delta 3 — bounded dead-letter for the latency-only channel only

NARROWS: V2 §3, FORUM_EVENT bullet sentence "Rows are NEVER deleted or
dead-lettered (no silent loss)" — that sentence now scopes to
`FORUM_EVENT` and `OWNER_ASSISTANCE_WAKE` only — and NARROWS the wake-scoped
closing statement of ACC-SWEC-009-004 ("Rows are not dead-lettered") is
retained unchanged for wakes. Storage: `workflow_outbox` gains one additive
nullable column `dead_lettered_at` (migration `0032_outbox_dead_letter.sql`;
rows are still never deleted; the predecessor build selects named columns
and is unaffected by the extra column).

Only `EXECUTION_KICK` rows can be dead-lettered, in exactly two cases:

- a permanent rejection per Delta 2 (immediately), or
- a retryable failure reaching `EXECUTION_KICK_MAX_ATTEMPTS = 12`.

A dead-lettered row retains `payload`, `attempt_count` and `last_error`,
keeps `delivered_at IS NULL`, and is excluded from the due queries.

Recovery and the unattended-operation boundary (stated inline, self-contained
in this Spec): the normal path is fully autonomous reconciler delivery —
requeue is NOT part of the delivery machinery. A dead-lettered row is
requeued only by an operator, per-row, after the underlying cause is
repaired, using the documented statement from the migration header
(`dead_lettered_at = NULL, attempt_count = 0, next_attempt_at = now()`).
Historical non-dead-lettered rows are NEVER batch-requeued by any automatic
mechanism; backlog disposition belongs to a separately authorized activation
round and is out of scope for this Spec. The predecessor's at-least-once
discipline is unchanged: delivery is at-least-once; nothing is silently
lost (a dead-lettered row is durably retained with its failure reason and a
documented recovery entry).

### Delta 4 — per-kind atomic claim

AMENDS: V2 §3 first bullet ("take up to 20 rows … ordered by
`created_at, outbox_id`") — which already requires per-instance oldest-first
forum delivery — and makes that requirement hold under concurrent workers.

Candidate batches are per-kind (each drain pass handles
`EXECUTION_KICK`, then `FORUM_EVENT`, then `OWNER_ASSISTANCE_WAKE`; a
disabled channel's kind is never selected). Rows are claimed with
`FOR UPDATE SKIP LOCKED` inside the delivery/ settle transaction: concurrent
workers cannot double-deliver, and the claim lock doubles as the lease (a
crashed worker's transaction dies with its connection — recovery is
immediate, not timeout-bound). Post-claim delivery failures settle in the
same transaction; every settlement statement carries a
`delivered_at IS NULL` guard. All pool-touching preparation — governance
review-wake coordination (V2 §4 review wakes; it settles the same outbox row
on retirement) and forum thread ensure (V2 §4) — runs BEFORE the claim, in
short standalone transactions when it must record a failure, so the claim
transaction is HTTP-only plus the row settlement and a one-connection pool
can deliver every channel without waiting on itself (test-backed).

Per-instance forum ordering under any number of workers is enforced by an
anti-overtake predicate in the candidate query itself (carried from the V2
implementation): a `FORUM_EVENT` row is selectable only while NO earlier
undelivered `FORUM_EVENT` row exists for the same instance (ordering key
`(created_at, outbox_id)`; the predicate ignores `next_attempt_at`, so a
backed-off earlier event keeps holding later ones back; the predicate is
evaluated per batch snapshot, so an earlier event that is in-flight — its
delivery not yet committed — still counts as undelivered). A concurrent
worker therefore never receives a later event while an earlier one is
in-flight, backed off, or merely queued: its batch cannot contain the later
row, and the only row it can re-derive is the earliest one, whose claim it
loses to `SKIP LOCKED`. Oldest-first per instance is thereby preserved; the
cost is bounded head-of-line blocking per instance, which the
never-dead-lettered forum discipline already accepts. A lost claim (another
worker settled the row between the batch and the claim) is a delay, never a
disorder. (Test-backed: concurrent two-worker oldest-first delivery across a
delayed failing first event, and pass-by-pass backoff hold-back.)

### Delta 5 — unknown outbox kinds

AMENDS: V2 §3 implied handling of unrecognized `outbox_kind` values (the
predecessor implementation marked unknown kinds delivered to avoid an
endless loop).

The kind-scoped batches select only the three known kinds. A row of an
unknown kind (written by a newer binary, read by a downgraded one) is never
selected by the drain, is never deleted, and remains visible in SQL for
operator inspection. No current writer emits other kinds
(`workflow_outbox_outbox_kind_check` constrains the column), so this clause
defines downgrade behavior only.

## New acceptance criteria (V3 additions)

- ACC-P0B-001: kick-only env starts the reconciler and delivers a queued
  kick with no forum configuration; forum facts stay untouched.
- ACC-P0B-002: concurrent workers deliver each event exactly once.
- ACC-P0B-003: 401/403 are classified as auth failures and never delivered.
- ACC-P0B-004: the cap dead-letters at attempt 12 with payload retained; the
  documented requeue recovers the row; dead-lettered rows are invisible to
  the drain.
- ACC-P0B-005: a permanent 4xx dead-letters immediately with the original
  payload retained.
- ACC-P0B-006: a forum outage does not block the kick channel in the same
  pass.
- ACC-P0B-007: legacy env (master switch + nested URLs) enables kick and
  wake exactly as V2 did; explicit flags override.
- ACC-P0B-008: an UNKNOWN transport outcome schedules a retry with a stable
  request identity instead of being marked delivered.
- ACC-P0B-009: a one-connection pool delivers forum and kick rows (claim
  transaction is HTTP-only; no nested pool access), also under concurrent
  workers.
- ACC-P0B-010: per-instance forum events deliver strictly oldest-first
  under two concurrent workers — including when the oldest event's delivery
  is delayed and fails into backoff; later events are never posted during
  the in-flight or backoff window, and proceed in order only after the
  earlier event commits as delivered.

(Executable mappings for ACC-P0B-001..010 exist in branch
`feat/outbox-three-channel-kick-v1`: tests/48_outbox_three_channels.rs and
the forum_sync unit tests; they route as REUSE evidence after acceptance.)

## Out of scope

Production activation, credentials, `.env` changes, historical backlog
disposition, Agent Core changes. Business tables, commands, receipts, and
events are unchanged.
Accepted whole-authority successor. Root acceptance under the user-delegated authority, recorded in `ROOT_OWNER_ACCEPTANCE.json` (SHA-256 `43eef302fb86cf131106fd6d39c0e338abc0acf9f14fb0210a5e51918d91448e`), binds the independently reviewed semantic heads Svc `b115c0641e4c2b6b965a6a3cd24252734754c14f` and Core `0629858c08029ebcaed39b012b4c4a2a2a8078fb`. This lifecycle-only transaction records acceptance and reciprocal predecessor links. Accepted governing Specs with `implementation_authority: contracts` authorize later source implementation within their Contracts once present in its base; Product, Architecture, and Storage authority retain `implementation_authority: none`. Production apply, migration execution, deployment, and A75 mutation remain unauthorized. It carries forward the predecessor contracts with the explicitly stated bounded additions below; the predecessor source remains unchanged.

## Bounded contract delta

Transport 2xx and a normal ended Owner turn do not satisfy an assistance obligation. For opted-in requests the real intake Workflow is the sole initial execution path; preserve old outbox/review history but emit `OPTED_IN_WORKFLOW_ROUTED` and suppress naked-chat dual execution. Durable responsibility remains reconstructible after Core ledger loss. A terminal child persists review responsibility in its real terminal transaction before a separate one-Event review birth. Preserve explicit resolve and existing HUMAN_REQUIRED semantics. Owner replacement writes one command-keyed unsupported STOP and fences old Owner writes; no implicit handoff.

Reuse real bounded producers: Core WAE's existing ledger admits at most three attempts per NodeVisit, Svc's existing RETURN event counter admits at most three per managed RETURN edge, and publication proves managed ADVANCE is acyclic/all normal paths terminate. At actual WAE cap, reuse existing `escalateAttemptLimit` and Svc system-execution-escalation transaction to persist STOP; at RETURN limit, the same Svc transition transaction records `RETURN_LIMIT_REACHED`. Guarded deterministic failure records `OPERATION_REJECTED_ZERO_FACTS` with the failure receipt; unknown remains readback-only. No new admission-claim route, cross-RETURN attempt counter or automatic retry is added. Paired Spec §§2–9 defines exact fields and actor checks.

For a declared gated TASK, the existing transition transaction also validates the effective resulting Context and exact producer-backed supplier binding before it closes the prior visit or creates the target visit, for both ADVANCE and RETURN entry. Missing/mismatched binding rejects atomically; a real WAITING supplier may be bound and entered but remains non-dispatchable under the unchanged live READY query. Owner replacement that wins before managed intake birth stops the original unique INTAKE responsibility under the same Owner/Domain fence; it does not invent a managed workflow identity.

Paired authority reference: `SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V1 §§1–3,7–9,13–15; carries CTR-SWEC-001..010`.
The predecessor contracts are carried forward below with only the bounded successor changes stated above; the predecessor source remains unchanged. This successor is accepted in the same paired lifecycle transaction that records the reciprocal predecessor backlink. Acceptance is not implementation or conformance evidence.

Predecessor source: `docs/specs/SVC_WORKFLOW_EXECUTION_CONTROL_V1.md` at `f5e7f328ccba5f6e0d752abf74e68558ef38ca0f`; original file SHA-256 `06f6033bd56e5d598961ff847f1331a6b9a1eb527995486e39ac92bf87c8266c`.

## Complete predecessor body carried forward verbatim

# SVC_WORKFLOW_EXECUTION_CONTROL_V1

## 0. Intent

svc-workflow stays the ONLY business authority. This Spec adds: (A) a
canonical WorkflowInstance → ForumThread binding owned by svc-workflow and
materialized through a durable outbox + reconciler (forum is never a
business authority and never blocks a business transaction); (D) a
deterministic RETURN-policy projection computed from `workflow_events`
(system-counted, never agent-counted) with OWNER_PENDING assistance through
the EXISTING assistance machinery; (E/F) a system execution-escalation
ingress for the execution runtime and a push-first kick outbox — the
scheduler/due-feed poll stays the correctness path; and a due-set narrowing
that stops dispatching into any visit with an open assistance case. No separate
execution ledger is stored here; no attempt facts are mirrored.

## 1. Data model (migration `0027_execution_control_v1.sql`)

```
workflow_forum_bindings (
  workflow_instance_id UUID PK REFERENCES workflow_instances,
  forum_thread_id      TEXT,            -- NULL until reconciler resolves it
  binding_state        TEXT NOT NULL CHECK (binding_state IN ('PENDING','BOUND')),
  created_at / updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (forum_thread_id)
)

workflow_outbox (
  outbox_id      UUID PK,
  workflow_instance_id UUID NOT NULL REFERENCES workflow_instances,
  outbox_kind    TEXT NOT NULL CHECK (outbox_kind IN ('FORUM_EVENT','EXECUTION_KICK')),
  event_key      TEXT NOT NULL,         -- dedupe identity (see §3)
  payload        JSONB NOT NULL CHECK (jsonb_typeof(payload) = 'object'),
  attempt_count  INT NOT NULL DEFAULT 0,
  next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_error     TEXT,
  delivered_at   TIMESTAMPTZ,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (outbox_kind, event_key)
)
CREATE INDEX ... ON workflow_outbox (next_attempt_at) WHERE delivered_at IS NULL
```

No historical backfill: existing instances get bindings opportunistically
through the same reconciler ONLY if a FORUM_EVENT row exists for them (V1
keeps zero write-backfill; instances predating this Spec keep no binding).

## 2. CTR-SWEC-001 — binding fact at creation (BUSINESS class only)

Inside the EXISTING create transaction (`create_transaction.rs`), for
`execution_class = 'BUSINESS'` instances, the tx additionally inserts:

- `workflow_forum_bindings (PENDING)` row;
- one `FORUM_EVENT` outbox row `event_key = wf_created:<instanceId>`
  (payload: eventType `workflow_created`, title, definitionKey, createdAt);
- when the first activation is a `DISPATCH_INTENT`, one `EXECUTION_KICK`
  outbox row `event_key = kick:<activationId>` (payload: the 3 ids).

The transaction's success never depends on forum/agent-core availability —
rows are durable facts written in the same tx, drained later.

## 3. CTR-SWEC-002 — outbox reconciler (tokio background task)

- Every `WORKFLOW_OUTBOX_INTERVAL_MS` (default 5000), take up to 20 rows
  with `delivered_at IS NULL AND next_attempt_at <= now()` ordered by
  `created_at, outbox_id`.
- `FORUM_EVENT` rows: ensure the canonical thread (see §4), then post the
  event as `kind=comment` with metadata
  `{workflowInstanceId, eventKey, eventType}` to the bound thread; mark
  `delivered_at`. Order per instance is (created_at, outbox_id) — oldest
  first. On failure: `attempt_count += 1`,
  `next_attempt_at = now() + min(2^attempt_count, 600s)`, `last_error`
  recorded (sanitized). Rows are NEVER deleted or dead-lettered (no silent
  loss); delivery is at-least-once with the forum-side dedupe below.
- `EXECUTION_KICK` rows: POST to the agent-core kick endpoint (§5); mark
  `delivered_at` on 2xx/4xx (4xx = permanent, the poll loop owns
  correctness; only 5xx/network retry). Same backoff.
- The reconciler NEVER writes business tables. It only drains its own
  outbox and updates `workflow_forum_bindings`.

## 4. CTR-SWEC-003 — canonical binding protocol (idempotent)

Config env (all required to enable; otherwise the reconciler sleeps and
logs honestly): `WORKFLOW_FORUM_SYNC_ENABLED`, `WORKFLOW_FORUM_AUTH_BASE_URL`,
`WORKFLOW_FORUM_CLIENT_ID`, `WORKFLOW_FORUM_CLIENT_SECRET`,
`WORKFLOW_FORUM_ORIGIN` (default `http://127.0.0.1:3460`), audience `svc-forum`.

The forum principal is an agent-type machine principal with `forum.read` +
`forum.write` (client_credentials from auth-service; token cached until
expiry). It must NOT be listed in svc-forum's operator exclusion.

Find-or-create, per PENDING binding:

1. `GET /api/threads?contextType=workflow_instance&contextId=<id>`
2. empty ⇒ `POST /api/threads {title, type: 'discussion', contextType,
   contextId}`; a 409 (lost race — the companion forum Spec makes this a
   DB-guaranteed unique) ⇒ re-run step 1.
3. Store `forum_thread_id`, set `binding_state = 'BOUND'`.

Idempotent by construction; two reconcilers (or a retry after a timeout
that actually succeeded) converge on ONE thread (forum-side unique index).

## 5. CTR-SWEC-004 — execution-escalation ingress

`POST /internal/v1/workflow-instances/{workflowInstanceId}/execution-escalations`

Gate mirrors wake exactly: `workflow.execute` scope + direct token +
server-side `GLOBAL_SCHEDULER_READ` binding; denied attempts get the same
durable security audit.

Body: `{ nodeVisitId, reason, attemptCount, lastAttemptId?, dispatchIntentId? }`
with `reason ∈ ('ATTEMPTS_EXHAUSTED','STALE_LOOP_EXHAUSTED')`.

Transaction (one tx, mirroring assistance write discipline):

1. Acquire command receipt (`SYSTEM_EXECUTION_ESCALATION` command type).
2. Lock instance; visit must be the CURRENT visit; instance not
   cancelled/archived/terminal.
3. An open case on the visit ⇒ 200 replay `{escalated: false,
   assistanceCaseId: <existing>}` (idempotent).
4. Else insert the assistance case as OWNER_PENDING
   (`requested_by = caller`, request payload = `{message, supportingPayload:
   {reason, attemptCount, lastAttemptId, dispatchIntentId, source:
   'execution_policy'}}`) and emit `ASSISTANCE_REQUESTED` using the policy's
   synthetic request receipt. The version bump makes the engine's stale probe
   mechanically see `progressed`. The system MUST NOT auto-escalate this case;
   the Domain Owner uses the existing assistance resolve/escalate commands to
   either solve it or explicitly move it to HUMAN_REQUIRED.
5. Queue a `FORUM_EVENT` outbox row `event_key =
   assistance_requested:<caseId>` with `eventType=owner_attention_requested`
   so the owner-attention fact is visible on the canonical thread.

Response: `{escalated, assistanceCaseId, workflowStateVersion, eventSequence}`.

## 6. CTR-SWEC-005 — RETURN policy projection (Goal Scope D)

`maxReturnsPerEdge`: env `WORKFLOW_POLICY_MAX_RETURNS_PER_EDGE`, default 3,
min 1. Canonical key: `(workflow_instance_id, transition_definition_id)`.
Counter source: `workflow_events` rows with `transition_effect = 'RETURN'`
and the event's `transition_definition_id` (deterministic rebuild from
authoritative events; no counter table, nothing agent-maintained).

In `execute_workflow_transition_atomically`, for `effect == "RETURN"`, after
existing effect validation:

- `returnCount = count(prior RETURN events for this instance + transition)`
- `returnCount >= max` ⇒ deterministic failure 409
  `return_policy_exhausted` (no side effects; the escalation for the
  exhausted edge happened when the max-th RETURN committed — see below).
- `returnCount + 1 == max` ⇒ the committing tx ALSO opens an OWNER_PENDING
  assistance case on the transition's TARGET visit (the visit the instance is
  about to sit on), in the same tx, using the same owner-attention mechanics as
  §5 step 4 (caller = transitioning principal; provenance
  `source: 'return_policy'`), plus the FORUM_EVENT outbox row
  `return_policy_reached:<instanceId>:<transitionId>`.

Default disposition is REQUIRE_OWNER_ATTENTION; nothing force-advances, ever.
Only an explicit Domain Owner assistance escalation changes the case to
HUMAN_REQUIRED.

## 7. CTR-SWEC-006 — AMENDMENT A to CTR-VAI-009 (due-set narrowing)

The due-set predicate gains ONE conjunct:

```
AND NOT EXISTS (
  SELECT 1 FROM workflow_assistance_cases ac
  WHERE ac.node_visit_id = a.node_visit_id
    AND ac.status IN ('OWNER_PENDING','HUMAN_REQUIRED'))
```

A visit with an open assistance case is not offered to any scheduler —
system-enforced stop of meaningless loops (the open case also fail-closes
transitions per existing semantics). Keyset continuation, ordering, record
shape (7 fields) and role gate are byte-identical; this Spec explicitly
amends the CTR-VAI-009 due-set selection accordingly.

## 8. CTR-SWEC-007 — push-first kick outbox (Goal Scope F)

Every transition/create that inserts a `DISPATCH_INTENT` activation also
inserts the `EXECUTION_KICK` outbox row (§2/§9). Fast path = reconciler
drains it to agent-core within seconds; fallback = the existing 30s due
poll (unchanged). Both paths meet the same one-attempt fence in the
execution runtime, so push + poll can never double-execute. `HUMAN_WORK_ITEM`
activations mint no kick (humans are not kicked by the execution runtime).

## 9. CTR-SWEC-008 — transition-forum events (Goal Scope G)

The transition transaction additionally queues FORUM_EVENT outbox rows:
`transition_committed:<eventId>` (ADVANCE / RETURN #n / TERMINATE, with
node ids and effect) and `workflow_completed:<instanceId>` on TERMINAL
arrival. Cancel/archive transactions queue `workflow_cancelled` /
`workflow_archived` rows. Assistance request/escalate/resolve and the §5/§6
escalations queue their rows. All message text is a projection of
committed business facts only.

## 10. Invariants (Goal §11 restated for this slice)

- svc-workflow stays the sole business authority; the forum binding is a
  projection pointer, never a business fact.
- Forum write failures can NEVER roll back a committed business transition
  (outbox discipline).
- The agent cannot write attempt counts, return counts, escalations, or
  session facts; every counter is computed from authoritative events.
- No second execution ledger: attempt/session facts stay in dsh-agent-core.

## 11. Test obligations (Goal §12 mapping)

- Case 1: create/transition queues kick row; reconciler delivers to a mock
  core; due intent unaffected.
- Case 2: kick endpoint unreachable ⇒ row retries; poll loop still admits
  exactly one attempt (covered agent-side).
- Case 5: RETURN commits; per-edge count query returns 1; forum row queued.
- Case 6: max-th RETURN opens OWNER_PENDING on the target visit;
  further RETURN ⇒ 409 `return_policy_exhausted`.
- Case 4: escalation endpoint creates OWNER_PENDING assistance case,
  bumps state version, is idempotent on a second call; due feed excludes
  the escalated visit (§7).
- Case 8: forum sync disabled ⇒ create/transition still 2xx; enabling
  later drains the backlog in order.
- Case 10: two ensure-thread passes ⇒ exactly one thread (mock forum 409
  race); binding UNIQUE holds.
- ACC-SWEC-009-001: an owner-wake attempt with complete dedicated Auth config
  calls the Auth token endpoint once with exact `client_credentials`, audience,
  and `workflow.execute`, then POSTs the closed owner-wake payload to the exact
  product-api route; only 2xx marks the outbox row delivered. The response token type and returned scope are checked exactly, and
  `expires_in` is a positive integer no greater than 600 seconds.
- ACC-SWEC-009-002: valid cached owner-wake token is reused only before its
  bounded renewal point; after renewal point, the sender obtains a new token
  before the next owner-wake POST. Simulated short expiry against the actual
  product-api verifier proves the old bearer is rejected and a newly issued
  bearer is accepted without waiting ten minutes.
- ACC-SWEC-009-003: a delayed Auth response whose returned TTL leaves no safe
  window when measured from the monotonic instant before the Auth request starts
  MUST NOT be cached or used for a downstream POST; the owner-wake row remains
  pending under existing backoff. A short-TTL fixture with controlled Auth
  response delay verifies the boundary without waiting for real expiry.
- ACC-SWEC-009-004: Auth timeout, malformed token response, `invalid_client`,
  `invalid_scope`, product-api 401/403/5xx, or transport failure performs at
  most one Auth request and one owner-wake POST per reconciler attempt, records
  only sanitized error metadata, and leaves the durable outbox row pending
  under existing backoff (delay capped at 600 seconds). Each due-row attempt is
  bounded to one Auth request and one downstream POST; a 401 invalidates the
  cached bearer without an immediate same-pass replay. Rows are not dead-lettered.
- ACC-SWEC-009-005: missing/partial new owner-wake configuration never falls
  back to `WORKFLOW_EXECUTION_KICK_TOKEN`; that legacy token remains exclusive
  to CTR-SWEC-007 `/workflow-execution/kicks`. Forum tokens, wrong audience,
  wrong scope, or a token cache entry from another `(client, audience, scope)`
  tuple cannot authenticate an owner wake. Secret/token values never appear in
  logs, `last_error`, receipts, or test output.

## 12. CTR-SWEC-009 — durable Owner Assistance wake authentication

This Contract elaborates the existing durable outbox/reconciler decision and
Agent Core's accepted `CTR-WEC1-005` durable Domain Owner wake. It adds no new
business transition or Agent Core endpoint and does not change CTR-SWEC-001..008.

`OWNER_ASSISTANCE_WAKE` rows remain same-transaction durable facts for
`BUSINESS` workflows only, keyed by `owner-assistance:<assistanceCaseId>`; a
`NON_BUSINESS_TEST` instance MUST NOT enqueue or deliver one. The existing
reconciler sends each due row to the exact configured loopback URL
`WORKFLOW_OWNER_ASSISTANCE_WAKE_URL` using the accepted closed payload and the
existing product-api endpoint `POST /workflow-execution/owner-assistance-wakes`.
The configured URL MUST be absolute HTTP to `127.0.0.1`, with that exact path,
and MUST have no userinfo, query, or fragment.

The owner-wake auth configuration is complete only when every setting below
is non-empty and valid:

```text
WORKFLOW_OWNER_ASSISTANCE_WAKE_URL
WORKFLOW_OWNER_ASSISTANCE_WAKE_AUTH_BASE_URL
WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_ID
WORKFLOW_OWNER_ASSISTANCE_WAKE_CLIENT_SECRET
WORKFLOW_OWNER_ASSISTANCE_WAKE_AUDIENCE
```

The Auth audience MUST exactly equal the audience accepted by the product-api
`SCHEDULER_AUTH_AUDIENCE` verifier configuration. This equality is a
deployment/readiness fact that must be verified from non-secret configuration;
svc-workflow cannot infer it from the token endpoint. The Auth base URL MUST be
an absolute URL without userinfo, query, or fragment, and MUST use HTTPS or HTTP
loopback. The sender MUST reject redirects on both Auth and product-api calls.
The sender MUST request
only `grant_type=client_credentials`, that exact audience as `resource`, and
exactly `workflow.execute` as `scope`. Auth must bind the client to an active
machine principal and explicit grant for that exact audience/scope. The
production poller identity and its grant are deployment gates and are not
asserted by this Spec or by isolated synthetic evidence.

The dedicated client ID and secret MUST be injected through the existing
deployment-managed service-secret channel used for svc-workflow credentials;
this Contract creates no new secret store or provisioning route. The sender
MUST acquire access tokens from the configured Auth service at
`POST <WORKFLOW_OWNER_ASSISTANCE_WAKE_AUTH_BASE_URL>/oauth/token` using the
configured dedicated client credential. It MUST validate `token_type = Bearer`,
a non-empty access token, response scope exactly `workflow.execute`, and integer
`expires_in` in the verifier-supported range `1..=600` seconds.
Token bytes and client secrets MUST remain process-local and MUST NOT be
persisted, included in logs, `last_error`, metrics labels, receipts, or
caller-visible responses. Cache expiry MUST use a monotonic clock.
The cache MUST be keyed by the exact `(client_id, audience, scope)` tuple,
MUST be in process memory only, and MUST reacquire a token before its expiry
renewal point, where the renewal margin is exactly min(60 seconds, 10%
of expires_in). The expiry origin is the monotonic instant immediately before
the Auth request begins, so Auth response latency cannot extend local validity.
If the response arrives at or after request_started + expires_in - renewal_margin,
the token MUST NOT be cached or used for an owner-wake POST; the outbox row stays
pending under existing backoff. Otherwise, expiry MUST be calculated from that
request-start instant. Concurrent misses for the
same key MUST be serialized or coalesced; entries from Forum auth or another
resource/scope MUST never be reused.

`WORKFLOW_EXECUTION_KICK_TOKEN` MUST NOT be used for
`OWNER_ASSISTANCE_WAKE`, including when owner-wake settings are missing,
partial, invalid, or rejected. The owner-wake path MUST use exactly one mode:
the dedicated client-credentials settings above; no static owner-wake token
setting or fallback is supported. CTR-SWEC-007 execution-kick delivery
authentication remains unchanged by this Contract. Absence/partial settings
cause each owner-wake delivery attempt to fail closed with a sanitized
configuration error and the outbox row pending. Deployments separately
provision the owner-wake credential and exact grant; configuring the existing
kick token does not enable, replace, or grant owner-wake authentication.

Each reconciler attempt is bounded to at most one Auth token request and one
owner-wake POST. The Auth and product-api requests each have a 5-second timeout. Auth endpoint failure,
malformed response, authorization denial, wrong/expired bearer (401), or any
non-2xx owner-wake response fails that attempt and MUST NOT mark the row
delivered. On 401 the sender invalidates that cache entry; it MUST NOT retry
inside the same pass. The row remains durable and is eligible only at its
existing `next_attempt_at` using CTR-SWEC-002 exponential backoff (capped at
600 seconds); no row is deleted or dead-lettered. A later pass can obtain a
new token. On a 2xx owner-wake response only, the sender marks the row
`delivered_at`. No change is made to execution-kick 4xx semantics or the
correctness role of Agent Core's due poll.

This Contract does not authorize credential provisioning, Auth grant changes,
production configuration, or service restart. Those require their own
Domain Owner/deployment authority and receipts.

## 13. CTR-SWEC-010 — Owner-resolved workflow execution evidence

This read-only companion preserves CTR-VAI-009's exact seven-field due DTO.
Agent Core consumes it under CTR-WEC1-008; no Core product-api endpoint is
created by this Contract.

```text
GET /internal/v1/dispatch-intents/{dispatchIntentId}/owner-assistance-resume-evidence
query: previousAttemptId=<opaque attempt ID string>&preDeliveryWorkflowStateVersion=<integer>
scope: workflow.read + direct token + enabled GLOBAL_SCHEDULER_READ binding
200 {"evidence": null | {
  "dispatchIntentId": UUID, "workflowInstanceId": UUID, "nodeVisitId": UUID,
  "ownerPrincipalId": UUID, "activationState": "ACTIVE", "workflowStateVersion": integer,
  "assistanceCaseId": UUID, "requestEventSequence": integer,
  "resolutionEventSequence": integer, "requesterPrincipalId": UUID,
  "resolverPrincipalId": UUID, "ingress": "assignee" | "execution_policy",
  "reason": null | "ATTEMPTS_EXHAUSTED" | "STALE_LOOP_EXHAUSTED",
  "lastAttemptId": null | opaque attempt ID string
}}
```

The request and response are closed shapes. `dispatchIntentId` is the exact
path UUID; `previousAttemptId` is the non-empty opaque Core attempt ID
(currently `wfeat-*`), not a UUID. Versions and sequences are integers on the
svc workflow-state-version scale. `reason` and `lastAttemptId` are present
and null for `ingress: assignee`; for `execution_policy` both are non-null,
the reason is one of the two enumerated policy reasons, and `lastAttemptId`
is the persisted policy value, never an echo of the query parameter.

Only the enabled scheduler caller above may query one exact current active
dispatch intent. Svc derives all identities and provenance from persisted
rows in a consistent read; callers supply no requester/resolver identity.
It returns at most the earliest qualifying case by
`(resolutionEventSequence, assistanceCaseId)`, or `{"evidence":null}` when no
case qualifies. Existing authentication/validation/storage error semantics
remain errors, not permission-bearing evidence. No Assistance message,
supporting payload, credential or audit body is returned.

The activation MUST still be ACTIVE for the current nonterminal instance,
current visit and current assignee; the returned `ownerPrincipalId` is that
assignee, not the resolving Domain Owner. The case belongs to that exact
instance/visit and remains `RESOLVED`. An open OWNER_PENDING or HUMAN_REQUIRED
case still excludes the visit under CTR-SWEC-006. Changed activation, visit or
assignee cannot be authorized by an old case.

The request/resolution joins MUST use the case's persisted
`request_command_id` / `resolution_command_id`, completed successful command
receipts of types `REQUEST_WORKFLOW_ASSISTANCE` /
`RESOLVE_WORKFLOW_ASSISTANCE`, and exact workflow event types
`ASSISTANCE_REQUESTED` / `ASSISTANCE_RESOLVED`. Each event must match the
command ID, workflow instance, source/target visit and exact
`event_data.assistanceCaseId`; its actor must match both the receipt Principal
and the case's requested/resolved Principal. Request new status is
OWNER_PENDING and resolution new status is RESOLVED. Missing, conflicting or
ambiguous provenance fails closed. The successful resolution command is the
existing explicit action checked by svc against the exact Domain's Owner
authority at resolution; a timestamp or a claimed role is not a substitute.
No rule requires resolver and executor to be different Principals.

Both ingress paths use those exact joins; classify them from persisted
server-generated provenance, never solely from free supporting JSON:

- `assignee`: the ordinary request command and event attest the authenticated
  requester equals the current activation/visit assignee. `reason` and
  `lastAttemptId` MUST be null; the ordinary API persists no authoritative
  attempt binding, and neither caller payload nor the query's
  `previousAttemptId` may be echoed as one.
- `execution_policy`: the existing system ingress has a completed
  `SYSTEM_EXECUTION_ESCALATION` receipt. Its same-actor synthetic request
  receipt is linked by the exact existing
  `policy-req:<system-command-id>` idempotency key, has the server-generated
  `{"source":"execution_policy"}` receipt body, and both receipts resolve
  to the exact case (the system receipt's `assistanceCaseId` matches).
  The case's persisted `supportingPayload.source` is `execution_policy`,
  its reason is `ATTEMPTS_EXHAUSTED` or `STALE_LOOP_EXHAUSTED`, its non-null
  `lastAttemptId` exactly equals query `previousAttemptId`, and its
  `dispatchIntentId` exactly equals the path ID. Missing legacy policy
  bindings do not qualify. The system requester need not equal the assignee;
  it is not relabeled as executor. Free ordinary payload fields cannot
  manufacture this policy provenance.

Each joined event MUST satisfy
`event_sequence == new_workflow_state_version`, preserving the existing
event writer's shared monotonic scale. Both sequences are strictly after
the supplied preceding attempt baseline, with
`baseline < requestEventSequence < resolutionEventSequence <= workflowStateVersion`.
The route does not invent or verify Core's baseline: Core supplies its
durably recorded pre-delivery fact and remains responsible for the exact
preceding attempt and assignee match. Wall-clock order alone never qualifies.
After Core records the returned current version as its new pre-delivery
baseline, all already-resolved old markers are at or below that baseline;
neither replay nor selecting another old case can authorize another run.
Core's one-append single-case consumption fence remains authoritative for
generation admission; this read creates no consumption record or second
ledger.

This Contract adds no assistance write action, role grant, repair permission,
or automatic resolve. Only the existing explicit authorized Owner resolve
is the authorization fact; underlying repair scope is unchanged.

### Acceptance for CTR-SWEC-010

- ACC-SWEC-010-001: isolated service-route/store tests using actual persisted
  ordinary request/resolve transactions and system-policy request/resolve
  transactions return the exact envelope and one marker with the defined
  nullable fields. Required evidence: request/command/case/event coordinates,
  actual response and exact Core-compatible DTO; fixture-only assertions do
  not establish live production behavior.
- ACC-SWEC-010-002: wrong/missing scheduler binding or scope cannot read;
  wrong command/type/case/instance/visit/actor joins, pending/voided case,
  forged ordinary policy payload, absent or wrong policy attempt/activation
  binding, pre-baseline/reversed sequences and unequal event/version scale
  yield no permission-bearing evidence. Owner and assignee may be the same
  Principal when the existing roles authorize both actions. Tests prove
  no payload/free text leaks and the seven-field due DTO remains unchanged.
- ACC-SWEC-010-003: several eligible resolved cases select the earliest pair;
  repeating the query is read-only, and the next attempt's newer baseline
  excludes every previously resolved marker. Changed active identity rejects
  old evidence. Required evidence: actual store queries and response bodies;
  any unsupported marker, shape mismatch or state mutation fails acceptance.
