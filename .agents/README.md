# Development Grammar V1

```text
GRAMMAR_VERSION = 2.0.0-rc.12
GOVERNING_AUTHORITY = AGENT_DEVELOPMENT_GOVERNANCE_V1
STATUS = accepted
ENFORCEMENT_LEVEL = manual_policy_plus_deterministic_integrity
```

This is the shared operating grammar for repositories developed across many Agent sessions. Product Direction, Architecture, governing Specs, investigations, implementation records, and runtime evidence remain in their owning repository.

After this file, read `.agents/local/README.md` when present.

## Context budget

For an ordinary task, load only:

1. this grammar;
2. repository-local governance;
3. directly relevant accepted authorities;
4. the Spec-governance router and one selected mode.

Do not preload every protocol, template, rationale, prior review, or example. Resume from the existing current task/release record and its directly referenced active authorities and Evidence. Read historical records only to resolve a specific provenance or dependency question; their age or filename does not determine authority. Keep historical evidence readable without loading it as the control plane.

## Minimum loop

Keep these eight fields in the current delivery record or its daily view.

```text
GOAL = desired result
CURRENT_GAP = verified gap and any routing-relevant working guess
AUTHORITY = applicable accepted authority and actual task authorization
SCOPE = target repository, exact Head and Base, allowed and forbidden effects
RISK = failure consequences and applicable blockers or gates
REQUIRED_EVIDENCE = observations needed to execute and verify the result
DONE_WHEN = observable hand-off or completion condition
NEXT_ACTION = next authorized action, failed prerequisite, or STOP
```

For a non-trivial route, keep the existing PREFLIGHT fields and independent
Authority, Plan, and Assurance decisions under [Goal and stop controls](#goal-and-stop-controls).
Complex tasks reference their existing plan, gates, and accepted Contracts from
this view. Assess affected models for behavior changes and review the affected
surface with executed Evidence.

## Semantic primitives

Epistemic entities:

- **Observation** — direct recorded result with source, revision, environment, time, method, result, and provenance.
- **Claim** — interpretation with `SUPPORTED`, `INFERRED`, or `OPEN_ASSUMPTION` support state.
- **State** — a time- and coordinate-bound projection from Observations and necessary Claims.

Normative entities:

- **Goal** — desired outcome; it does not authorize mutation.
- **Decision** — selected direction made by an owning authority.
- **Contract** — stable testable obligation created by an accepted Decision.

**Evidence** is a qualified relation from Observation(s) to a named Claim, State assertion, or Contract at exact coordinates.

```text
Test Definition != Observation
Executed Result with coordinates = Observation
Qualified Observation-to-target relation = Evidence
Activity != Knowledge
Activity != Progress
```

Load-bearing Evidence in a governing Spec or Conformance Record uses stable `EVD-*` identity and records source, target, relation, coordinates, sufficiency, limitations, and provenance. A Routine Change Brief does not require a complete research graph unless a load-bearing interpretation depends on it.

## Product Authority and Execution Mandate

Only active accepted Product Direction, Architecture/invariant authority, or governing Spec in the owning repository may create or change long-lived Product Contracts.

These do not create Product Authority:

```text
Investigation
Task or prompt
Change Brief
ExecPlan
Execution Mandate
Controlled Runbook
test definition
runtime state
Review comment
```

A valid **Execution Mandate** authorizes and constrains one task or operation. It binds an attributable issuer, target, scope, allowed/forbidden effects, and `DONE_WHEN`. A controlled mutation additionally binds actor/role, environment, exact operation or operation class, abort conditions, Secret handling, receipt requirements, and validity/attempt bounds. It cannot create or weaken Product Contracts. An Agent-authored Brief cannot self-authorize.

Every mutation—including code, documentation, configuration, schema, behavior-defining tests, generated files, and operational state—MUST have attributable authorization before it begins. The authorization may be carried by a Task, Issue, PR, Brief, or dedicated mandate; it need not become a separate large document, but it MUST remain persistent and reviewable. All write work MUST use an isolated worktree or equivalent isolated write surface bound to an exact parent, isolated ref, and single intended tree without mutating another active checkout.

## Three independent PREFLIGHT axes

### Authority action

```text
REUSE | AMEND | SUPERSEDE | NEW
```

- `REUSE`: active accepted Product Authority already decides the behavior and no Contract meaning changes.
- `AMEND`: a named proposed authority changes inside its declared scope, ownership, and bounded Decision identity; or accepted authority gets strictly additive new IDs under unchanged Goal, scope, ownership, and accepted Decisions.
- `SUPERSEDE`: accepted meaning is deleted, narrowed, expanded, reversed, replaced, or receives different failure semantics. Use a whole-authority successor and atomic backlinks.
- `NEW`: no active accepted authority owns the bounded independent decision, or a targeted proposal's scope, ownership, or bounded Decision identity changes.

`AMEND_OR_NEW_PENDING_OWNERSHIP` is investigation-only and must resolve before any readiness boundary.

An accepted authority permits implementation only when it declares `implementation_authority: contracts` and the request is inside those Contracts. An accepted Program or `implementation_authority: none` does not authorize child implementation.

### Plan level

```text
NONE | BRIEF | EXEC_PLAN
```

- `NONE`: trivial bounded work with machine-supported semantic identity.
- `BRIEF`: bounded non-trivial work.
- `EXEC_PLAN`: multi-phase, cross-component, dependency-sensitive, migratory, or otherwise complex execution.

Risk alone does not create an ExecPlan.

### Assurance level

```text
ROUTINE | DURABLE | CONTROLLED
```

- `ROUTINE`: readily reversible and low consequence.
- `DURABLE`: persisted/public/package/lifecycle/migration surface requiring independent affected-Contract review.
- `CONTROLLED`: identity, auth, permission, Secret, Grant, destructive migration, deletion, production activation, cross-repository public protocol, irreversible operation, or comparable high consequence.

A Controlled Runbook is an Assurance artifact, not a Plan level. A one-shot operation may be `BRIEF + CONTROLLED`.

## Default routes

| Authority | Assurance | Default route |
|---|---|---|
| `REUSE` | `ROUTINE` | Brief as needed + implementation + focused Evidence |
| `REUSE` | `DURABLE` | Brief/ExecPlan + implementation + independent affected-Contract review |
| `REUSE` | `CONTROLLED` | valid mandate + exact runbook + receipt + independent post-state verification; no new Spec solely for risk |
| `AMEND/NEW` | `ROUTINE/DURABLE` | Spec delta and implementation may share one atomic PR when local authority permits |
| `AMEND/NEW` | `CONTROLLED` | docs-first Product Authority, then controlled execution |
| `SUPERSEDE` | any | docs-first whole-authority successor |

### Route stage and docs-first gate

Every structured route records:

```text
ROUTE_STAGE = AUTHORITY_AUTHORING | IMPLEMENTATION | OPERATION
AUTHORITY_ACCEPTED_IN_BASE = YES | NO | NOT_APPLICABLE
```

`AMEND/NEW + CONTROLLED` remains in `AUTHORITY_AUTHORING` with implementation and operation forbidden until the new authority is accepted in the relevant base. Every `SUPERSEDE` route is docs-first and cannot share a same-stage implementation or operation. After the authority is accepted, the actual implementation or operation is a new task routed as `REUSE`.

`AMEND/NEW + ROUTINE/DURABLE` MAY combine Spec delta and implementation only when local authority explicitly permits that atomic route. This exception never applies to `CONTROLLED` or `SUPERSEDE`.

Implementation detail does not become a Contract because an Investigation, PR body, test, or Reviewer repeats it. A public interface, permission, security, durable-data, lifecycle, or compatibility obligation cannot be demoted by calling it an implementation detail.

## One legal effect per artifact

- Standing Spec / Spec delta — Product Authority.
- Change Brief — one change's goal, gap, route, scope, Evidence, and stop boundary.
- ExecPlan — phases, dependencies, checkpoints, rollback, and re-PREFLIGHT triggers.
- Execution Mandate — one operation's authorization and limits.
- Controlled Runbook — dangerous operation steps, aborts, receipts, and verification.
- Receipt / Conformance Record — what happened and what it verifies.
- Investigation — durable non-authoritative findings and alternatives.

## Load-bearing gaps and Evidence

A Reviewer may identify a missing long-lived decision but cannot write it in Review. When implementation, merge, or operation depends on it:

```text
SPEC_GAP_DEPENDENCY = LOAD_BEARING
AUTHORITY_ACTION = AMEND | SUPERSEDE | NEW
at least one applicable readiness boundary = NO
all readiness boundaries = NOT_APPLICABLE  # forbidden
NEXT_ACTION = RE_PREFLIGHT
```

`REUSE` and `AMEND_OR_NEW_PENDING_OWNERSHIP` cannot cross this readiness boundary. `OWNER_DECISION_REQUIRED = YES` may record that the re-PREFLIGHT needs an Owner decision, but `OWNER_DECISION` cannot replace the required `RE_PREFLIGHT` route result.

A stopping gap needs a concrete diagnosis in the existing record: the affected action, missing long-lived decision, authority inventory searched, reachable counterexample, impact, minimum closure, and whether removing the dependency or using an already-authorized bounded path avoids it. A missing decision cannot cite its own nonexistent Contract; it must demonstrate the dependency instead. An invalid or incomplete diagnosis does not grant execution permission: retain a safe pause on genuinely uncertain affected work, request only the missing fact, and do not launch speculative redesign.

Required Evidence must be accessible to the designated independent Reviewer, reproducible in an authorized environment, or represented by a sanitized coordinate-bound receipt from a legally independent actor.

```text
inaccessible / unverifiable / unknown provenance -> REQUIRED_GATE_FAILURE
fabricated / materially distorted / falsely claimed execution -> FALSE_EVIDENCE
```

Secret values are not exposed to prove reviewability.

## Repository quality

Keep personal private information out of public and private changes,
including examples, commits, transferred history, generated files and review
evidence. Use synthetic inputs. Withhold uncertain material, correct it and
recheck before transfer. A clean tip cannot clear the history. Follow
`AGENT_REPOSITORY_PRIVACY_V1` in the guide below.

After local adoption, apply `AGENT_REPOSITORY_QUALITY_V1` to the affected
surface. For changes to entrypoints, documents, ownership, structure or
publication, use the [repository quality guide](protocol/REPOSITORY_QUALITY_V1.md).
Try the reader's task from a clean copy and check the source of each changed
instruction. Review the actual exposed scope for first publication or external
release. Keep urgent authorized containment immediate and record its follow-up.
A count, a prepared lock or a passing build cannot grant release authority.
Unrelated backlog does not expand a bounded change.

For consolidation, separate source ownership, supported entrypoints and state
writers. The [handoff examples](protocol/REPOSITORY_QUALITY_V1.md#合仓前先试一条业务路径)
cover retries, recovery and reused branch names. An ancestry check alone cannot
establish adoption or authorize archival.

## Model-guided development

When a decision changes, use the [decision examples](protocol/MODEL_CODE_CONFORMANCE_V1.md#reasoning-about-a-decision)
to distinguish Agent observations, human preferences and joint authority.
Check the smallest pair of cases that needs different actions, then recovery.

For guarantees about a delivered artifact, follow the [build and launch
guidance](protocol/MODEL_CODE_CONFORMANCE_V1.md#when-a-claim-depends-on-a-delivered-artifact).
Keep build provenance, preservation of behavior and actual execution distinct.

Actively build, reuse, and improve mathematical models to guide development.
This practice implements `AGENT_MODEL_GUIDED_DEVELOPMENT_V1` within the existing
authority, review, and stop rules. It adds no PREFLIGHT axis, approval stage,
required proof tool, mathematical-primitive taxonomy, or universal state machine.

**Assess each behavior change.** In the existing task, Brief, or PR, identify
the affected behavior and whether assumptions, states, transitions, invariants,
or verification obligations change. Consider failure consequence and interaction
complexity, not diff size. One sentence may suffice. Unchanged behavior may reuse
its model after checking the relevant assumptions and mapping. Editorial and
cosmetic work needs no empty modeling form, new theorem, or additional approval.

**Model critical mechanisms before dependent implementation.** Changes to
identity/version attribution, authority or permissions, durable state,
concurrency/ownership, retry/cancellation and external effects, recovery/handoff,
or evidence/completion and action-determining state projections require an
explicit reviewable model. Reuse or repair the existing model; otherwise create
the minimum needed in the existing design/change record. This need not be a new
Spec or separate PR. Identify entities/identities, state space, initial and
reachable conditions, transitions, safety properties, environment assumptions,
and observations. Include relevant failures/interleavings and progress conditions
when eventual completion is claimed. Make load-bearing time, atomicity,
persistence, scheduler fairness, and external-service assumptions explicit.

**Reuse knowledge and preserve ownership.** Inspect applicable project models
and the selected `mayf3/primitives` revision before independently redefining the
same mechanism. Record exact model/property versions, applicability, and
assumption mismatches; matching names do not establish equivalence. An unavailable
shared source stays unavailable, not empty: an adequate local model can proceed,
but unread models/proofs cannot be claimed as reused. Propose reusable findings
and counterexamples through a linked change or owned follow-up; upstream closure
is not automatically a product gate. Project requirements, code, mappings, and
sensitive/real evidence stay with their owning project. Upstream changes require
explicit consumer-local impact assessment and adoption.

**Actively strengthen valuable properties.** For a new or materially changed
critical model, identify stable properties whose failure matters and select a
bounded verification approach. Prioritize machine-checked proof or model checking
for high-value stable properties when feasible. Record the property, method,
scope, actual result, and limitations. Deferral retains the reason, assurance gap,
current controls, responsible owner, and a completion or reassessment trigger;
"prove later" alone is insufficient. An already accepted proof requirement still
binds. Lean and other proof assistants, bounded model checking, executable models,
property tests, and simulation provide different evidence; preserve those limits.

**Challenge assumptions and connect code.** Keep admissible normal executions
for claimed success and relevant reachable failure traces. Check omitted
transitions, boundary cases, and counterexamples that distinguish an incorrect
model. An empty/inconsistent model or a theorem assuming its desired guarantee
does not independently establish useful behavior. Machine-proof claims name the
model/property revision, theorem, toolchain, trusted assumptions/axioms, and
unfinished or excluded obligations. Show how concrete states, events, operations,
and observations map to the model, including real persistence, atomicity,
restart, and external-effect boundaries. Tests/traces may support this mapping;
they are not a complete refinement proof unless they establish one. Recheck
changed properties and necessary dependencies; rebind unaffected evidence only
through an explicit bounded impact check.

**Report three distinct evidence layers.** State what holds in the model under
which premises, what supports the implementation mapping, and what verifies the
original required outcome in its environment. Bind model, implementation, inputs,
scope, and results to their actual coordinates. Missing, conditional, deferred,
and unexecuted evidence stays visible. A proof, compile, status flag, or component
PASS alone does not establish deployment or original task acceptance. These
layers do not create three approval stages or invent new product gates; subjective
quality still needs its applicable real evaluation.

**Use counterexamples to close the original outcome.** Preserve the original
task, failure description, model/implementation revisions, property or assumption,
and affected scope in the existing issue/change workflow. Distinguish model or
requirement error, unmet assumptions, mapping/implementation defects, and
insufficient evidence; keep an unresolved cause unknown. Repair the responsible
layer, link affected consumers, and repeat original acceptance. Requirement
changes use the existing authority route. A model-only repair does not close an
unverified product outcome.

**Keep the work bounded.** Missing required models/proofs, concrete contradictions,
or unjustified load-bearing assumptions use existing blocker/gap rules for only
the dependent work. Unrelated proofs, optional generality, preferred tools, and
shared-library redesign are not new blockers. An authorized repair or containment
path independent of the disputed premise may proceed when its own contracts
hold, without claiming the unproved guarantee or waiving acceptance, permissions,
or an accepted proof gate. Done When and Expansion Trigger continue to control
closure; formalization follow-up does not silently reopen a completed task.

The [pinned shared method guide](https://github.com/mayf3/primitives/blob/c7161dc013214ed0d6efba48089465f8e41fdc31/MODEL_GUIDED_DEVELOPMENT.md)
provides examples and model/implementation guidance. It is a supplemental
reference, not a live dependency, permission source, or automatic consumer update;
the rules above remain usable without opening it.


## Model-code conformance and assumption probes

For a rule improvement claim, use the optional [fixed comparison](protocol/MODEL_CODE_CONFORMANCE_V1.md#15-comparing-revisions-of-a-decision-rule) to distinguish gains, inherited failures, effects and acceptance.

For critical stateful behavior, apply the supplemental [Model-Code Conformance V1](protocol/MODEL_CODE_CONFORMANCE_V1.md) guidance within existing authority and assurance rules. Establish a concrete-to-abstract relation, initial-state correspondence, step simulation and observation mapping; state I/O/runtime boundaries. For async/concurrent systems, use structured traces with exact model/code revisions and causal IDs. Combine trace replay with reproducible stateful property tests and runtime invariants when risk warrants it; finite traces/tests are not full refinement proofs.

Register each load-bearing environmental assumption with its proposition, owner, probe, timing, validity, failure behavior, evidence and blind spots. A positive probe supports only its observed environment snapshot when probe soundness is justified; stale, unavailable, timed-out or unknown results are not PASS. Recheck mutable premises at use/recovery boundaries. Bind the declared subject to the actual probe inputs or endpoint and to the object used: a final artifact digest, or the relevant environment and runtime instance. Metadata naming A cannot make a probe of B evidence about A. TTL bounds reuse; known revocation or a changed subject/instance invalidates affected evidence earlier. See the conformance protocol's subject-binding guidance for measurement limits and targeted controls. Required premise evidence that is UNKNOWN cannot satisfy its dependent action; unrelated authorized actions retain their existing route.

Keep model proof, implementation conformance, environment evidence and original product acceptance independent. Changes to model, code, verifier, input schema or environment trigger an affected-scope evidence impact check. Validator/oracle changes require positive and negative controls. An Agent must not silently weaken both implementation and oracle to manufacture PASS. These practices are proportional and add no new approval stage or universal tool requirement.

For practical tool selection, use the supplemental [Model Engineering Toolchain guide](https://github.com/mayf3/primitives/blob/63d9854bf35aa14522461f1725cdc357973d73a5/MODEL_ENGINEERING_TOOLCHAIN.md) when a critical stateful behavior needs a concrete implementation plan. It compares Quint/TLA+/Alloy/Apalache/Lean, language-specific property-testing options, Quint Connect, JSONL correctness traces, OpenTelemetry correlation, and a generated Evidence Graph. The guide is reference engineering material: pin the exact source revision in the consumer record, select tools proportionally, and do not treat a tool name or finite test result as a new mandatory gate.

For practical tool selection and a first executable pilot, follow the supplemental [Model Engineering Toolchain reference](https://github.com/mayf3/primitives/blob/1456f5b39fe6f39d106d90504a75adab5422b45e/MODEL_ENGINEERING_TOOLCHAIN.md). It compares Quint/TLA+/Alloy, TLC/Apalache, Lean, language-specific property-testing libraries, OpenTelemetry correlation and the small custom connectors still needed. It is a reference, not a mandate: consumers must pin the exact adopted source revision and record actual tool versions, commands, bounds and limitations. The consumer remains authoritative for its own Spec, business model, code and acceptance.


## Model convergence and retirement

When the current task actually touches historical alternatives — historical IDs, duplicate models, old fields or configuration keys, old API/CLI entrypoints, legacy state stores, fallback paths, compatibility adapters, replacement dependencies, or old runtimes/recovery paths — inspect whether the same business responsibility is served by multiple independently maintained executable models. Different identifiers alone are not duplication: preserve genuinely distinct entities such as multi-credential, multi-tenant, per-service eligibility, and supported-protocol differences, and never merge on name similarity, prefixes, or unverified historical mapping.

Prefer migrating real consumers and retiring the replaced executable path over adding a permanent mapping, fallback, or compatibility layer. Record each affected fact as one disposition:

```text
RETAIN           distinct responsibility or still-supported surface; no merge
RETIRE           obsolete executable path exits execution
MIGRATE          consumers move to the current model, then the old path exits
TEMPORARY_BRIDGE bounded compatibility with a real consumer and an exit condition
```

A stable supported public facade may remain permanently; it is not an obsolete path merely because it is old. Only a temporary migration bridge owes a real consumer and an objectively verifiable exit condition.

Declaring final convergence requires evidence that the new path is usable, the retired executable path is excluded from affected normal, fallback, and restart/recovery routes, and recovery does not revive it. Retirement removes execution, never historical evidence: audits, receipts, migration records, and necessary tombstones stay readable without granting present eligibility. Unknown or unexecuted coverage stays unknown; it must not become zero or PASS.

Convergence questions apply only to affected work. An unrelated small fix keeps its normal short route: no global census, no empty matrix, no new approval. Parallel or multi-Agent work remains optional; every actual write still needs its own attributable authorization and isolated write surface. Practical refactoring technique beyond this rule is optional method guidance, never a new MUST.

## Live state ahead of authority

```text
LIVE_STATE = Observation, not authority
EXPANSION = FROZEN
AUTO_DELETE = NO
PERMANENT_GRANDFATHER = NO
```

An authorized Owner/risk actor issues temporary scope-bound containment with an expiry or closure condition. Close the long-lived gap docs-first, perform minimum reconcile after acceptance, independently verify conformance, end containment, and stop.

## Emergency containment

A pre-Spec emergency action is limited to rollback, disablement or shutdown, revocation, isolation, or equivalent containment. It MUST have attributable Owner authorization and an incident reference, MUST NOT introduce durable new behavior, and MUST require permanent repair to return through normal PREFLIGHT and Product Authority. Emergency containment may authorize the minimum operation needed to reduce harm; it does not authorize feature implementation, merge, or permanent semantics.

## Review coordinates and Blockers

```text
REVIEW_TARGET_HEAD = exact candidate under review
BASE_HEAD = integration snapshot used for review
CURRENT_BASE_HEAD = current branch tip at impact recheck
```

Unrelated Base movement is not candidate-Head drift. Re-review affected semantics only when candidate semantics, relevant authority, affected behavior/Evidence, or a real conflict changes. A receipt-only or lifecycle-only Head change still gets independent final-Head delta recheck, not automatic full review. A bounded semantic repair gets independent delta review of that repair and invalidated dependencies. Full review needs an initial review, an identified accepted full-review gate, or demonstrated unbounded impact; a new SHA is not a sufficient reason.

A Blocker uses one class:

```text
CONTRACT_VIOLATION
REPOSITORY_INVARIANT_VIOLATION
CONCRETE_REGRESSION
SECURITY_OR_DATA_LOSS
FALSE_EVIDENCE
SCOPE_ESCALATION
REQUIRED_GATE_FAILURE
```

Every Blocker states `SOURCE`, `COUNTEREXAMPLE`, `IMPACT`, and `MINIMAL_CLOSURE`. Name the affected readiness boundaries; an open Blocker requires at least one of them to be `NO` and none to be `YES`. Unrelated authorized work may continue. A load-bearing `SPEC_GAP` is a separate finding type but not an exemption from justifying a stop. Legal sources are active accepted Product Authority, accepted local governance/invariant authority, a pre-existing active machine gate, or a valid Execution Mandate. Investigation, proposed tests, task product prose, Reviewer preference, and Review comments are not Product-Contract sources.

Current or resumed decisions use route `schema_version: 2` and every open Blocker names `affected_readiness`. The default validator rejects schema-v1 input. Historical schema-v1 findings may be viewed with the explicit `--legacy-inspection` mode, which preserves their structural semantics without inventing a global stop and never certifies current readiness. History is not rewritten; a current decision is a new v2 record with its real scope and applicable authority.

Other findings are `SPEC_GAP`, `FOLLOW_UP`, or `TOOLING_DEBT`. Tooling debt blocks a product only when it causes false pass, harms non-test data, hides a concrete security/data-loss failure, or is itself an accepted deliverable.

## Goal and stop controls

Every non-trivial route records:

```text
GOAL_OR_TARGET
CURRENT_GAP
AUTHORITY_ACTION
PRIMARY_AUTHORITY
PLAN_LEVEL
ASSURANCE_LEVEL
EVIDENCE_NEEDED
DONE_WHEN
```

`DONE_WHEN` states the observable outcome and the evidence needed to close this
delivery. Durable, controlled, or expansion-prone work also records a concrete
`EXPANSION_TRIGGER`. Record `NEXT_REAL_ACTION` when governance or infrastructure
drift is plausible.

```text
DONE_WHEN met + EXPANSION_TRIGGER not fired -> STOP
```

Optional platform work, extra fault research, Agent availability, sunk effort, and non-load-bearing harness imperfection are not expansion triggers.

## Proportional conformance

A Conformance Record binds exact Product Authority revision, implementation revision, environment, evaluation time, implementation state, verification state, `conformance_result`, executed Observations, and Evidence relations.

Standard review covers affected Contracts and directly dependent accepted invariants. Controlled operations, releases, explicit full audits, and unbounded surfaces use the complete applicable matrix. The complete applicable matrix is complete for the bounded release/operation, not every Contract in every reachable repository. Identify its scope before execution. A prior mechanism is not rerun unless the new change invalidates it. Rebind unaffected evidence through an explicit impact check; never copy an old `VERIFIED` claim onto changed coordinates. Fresh runtime/authority/pre-state checks remain fresh where the applicable gate requires them.

`VERIFIED` applies only to the exact bound tuple and is never a permanent property of a Spec.

## Bounded delivery loop

Use one current Brief, task, PR, or release record, not a new control-plane document. It references the accepted scope, applicable gates, actual authorization, valid blockers, last real action, and next executable action; a status field never creates authority.

Freeze the acceptance scope and applicable gates for that delivery. Reviewers may expose violations and genuinely missing dependencies, not silently add product requirements. Newly discovered concrete security/data-loss risks, missing authority, false Evidence, required-gate failures, and business/runtime canary failures still stop affected work. Optional hardening remains follow-up debt. Changing the accepted scope or gates needs the owning authority's explicit disposition, not a review preference.

Retain review and repair history against the original delivery goal across
candidate renames. A usual pattern is one review, a consolidated repair pass,
and a review of the affected delta. When repeated work produces no new evidence, return
to the current record and identify the unresolved prerequisite and its owner.
Use a simpler authorized path or split optional work when that advances the
goal. Any task-specific budget comes from its applicable authorization. The
recorded blockers, `DONE_WHEN`, and `EXPANSION_TRIGGER` govern continuation.

When the next action is within current authorization and its required gates pass, perform it rather than producing another unchanged ready packet. If it is blocked, report that action, the failed prerequisite, its owner, and the minimum fix. Do not try a known unsafe or unauthorized action merely to obtain an error. No new observation means no new recursive review or authority-reconciliation cycle. Report real waiting states as waiting; a child review task's completion is not delivery of the business outcome.

During an incident, prefer an existing accepted recovery path with a valid mandate, abort/rollback controls, and receipts. Separate optional generalized recovery hardening. Incident status never authorizes blind retry, fence removal, privilege bypass, or a second Run while external effects remain unknown.

## Adoption and history

This source repository is not automatically authoritative in a consumer. A consumer vendors an exact commit, reviews it locally, records preparation separately from acceptance, and activates it only after merge into its authority branch.

Do not bulk-rewrite history. Apply V1 from the next applicable change forward.

`.agents/protocol/SPEC_GOVERNANCE_V0.md` is historical compatibility material. The active workflow is `.agents/protocol/SPEC_GOVERNANCE_V1.md`.
