# Repository-local governance for svc-workflow

This file is owned by `mayf3/svc-workflow`. It is not part of the vendored distribution and MUST NOT be overwritten by a governance update.

## Repository identity

```text
REPOSITORY = mayf3/svc-workflow
AUTHORITY_BRANCH = main
GOVERNANCE_LOCK = .agents/governance.lock.json
GOVERNANCE_ADOPTION_EFFECTIVE = only when adoption.status=accepted and that exact snapshot is merged into main
```

A proposed or accepted-looking lock on an unmerged branch is not active repository authority.

## Authority precedence

The repository uses the following precedence for the domain each authority actually owns (active accepted authorities first, followed by superseded history in descending order):

```text
# === Active Top-Level Product Direction & Architecture ===

SVC_WORKFLOW_PRODUCT_BOUNDARY_V19
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V19.md
  kind: product_direction
  status: accepted (effective on main only)
  accepted_proposal_head: d2f21c8cacafaeb4d2211b9eb2ce64e1f314a143
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V18

SVC_WORKFLOW_ARCHITECTURE_V0_4_13
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_13.md
  kind: architecture
  status: accepted (effective on main only)
  accepted_proposal_head: d2f21c8cacafaeb4d2211b9eb2ce64e1f314a143
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_12

# === Active Governing Implementation & Refinement Authorities ===

SVC_WORKFLOW_TRANSITION_INPUT_ADMISSION_V1
  path: docs/specs/SVC_WORKFLOW_TRANSITION_INPUT_ADMISSION_V1.md
  kind: implementation_spec
  status: accepted (effective on main only)
  implementation_authority: contracts
  production_apply_authority: none
  accepted_proposal_head: c1348c747b897996a1275556aaab6c6ac3566a11

SVC_WORKFLOW_SEALED_WAKE_V1
  path: docs/specs/SVC_WORKFLOW_SEALED_WAKE_V1.md
  kind: implementation_spec
  status: accepted (effective on main only)
  implementation_authority: contracts
  production_apply_authority: none
  accepted_proposal_head: d2f21c8cacafaeb4d2211b9eb2ce64e1f314a143

SVC_WORKFLOW_CUSTODY_DELIVERY_V1
  path: docs/specs/SVC_WORKFLOW_CUSTODY_DELIVERY_V1.md
  kind: implementation_spec
  status: accepted (effective on main only)
  implementation_authority: contracts
  production_apply_authority: none
  accepted_proposal_head: 14591b68f648d003e711ec86a093ca72f9dff4b3

SVC_WORKFLOW_HUMAN_WORK_ITEM_GRANT_V1
  path: docs/specs/SVC_WORKFLOW_HUMAN_WORK_ITEM_GRANT_V1.md
  kind: implementation_spec
  status: accepted (effective on main only)
  implementation_authority: contracts
  production_apply_authority: none
  accepted_proposal_head: 81645f04722daf0be82014d50a1e262e5ec528a1

SVC_WORKFLOW_HUMAN_WORK_ITEM_RECEIPTS_V1
  path: docs/specs/SVC_WORKFLOW_HUMAN_WORK_ITEM_RECEIPTS_V1.md
  kind: implementation_spec
  status: accepted (effective on main only)
  implementation_authority: contracts
  production_apply_authority: none
  accepted_proposal_head: 0496f8e540883ffc4e7761da81ae6d825aa172a3

SVC_WORKFLOW_HUMAN_INBOX_ADMISSION_V1
  path: docs/specs/SVC_WORKFLOW_HUMAN_INBOX_ADMISSION_V1.md
  kind: implementation_spec
  status: accepted (effective on main only)
  implementation_authority: contracts
  production_apply_authority: none
  accepted_proposal_head: 4d8d47233b11935544c21e50d6557a9fda94c317

SVC_WORKFLOW_TRACE_SOURCE_V1
  path: docs/specs/SVC_WORKFLOW_TRACE_SOURCE_V1.md
  kind: implementation_spec
  status: accepted (effective on main only)
  implementation_authority: contracts
  production_apply_authority: none
  accepted_proposal_head: 124e901d239d5fc4abf52e5136fdbb964d731d0c

SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1
  path: docs/specs/SVC_WORKFLOW_AUTONOMOUS_DEVELOPMENT_V1.md
  kind: implementation_spec
  status: accepted (merged via PR #164, Root under limited development mandate)
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/164

SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1
  path: docs/specs/SVC_WORKFLOW_OBLIGATION_CONTINUITY_V1.md
  kind: implementation_spec
  status: accepted (merged via PR #160, Root under limited continuity mandate)
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/160

SVC_WORKFLOW_ANCHORED_SUCCESSION_AND_DELIVERY_V1
  path: docs/specs/SVC_WORKFLOW_ANCHORED_SUCCESSION_AND_DELIVERY_V1.md
  kind: implementation_spec
  status: accepted (merged via PR #155, Root under delegated M5 authority)
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/155

SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1
  path: docs/specs/SVC_WORKFLOW_DELEGATION_AND_ESCALATION_AUTHORITY_V1.md
  kind: implementation_spec
  status: accepted (merged via PR #153, Root under delegated M5 authority)
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/153

POSTGRES_STORAGE_CONTRACT_V0_4
  path: docs/contracts/POSTGRES_STORAGE_CONTRACT_V0_4.md
  kind: storage_contract
  status: accepted (effective on main only)
  accepted_proposal_head: 124e901d239d5fc4abf52e5136fdbb964d731d0c
  supersedes: POSTGRES_STORAGE_CONTRACT_V0_3

SVC_WORKFLOW_EXECUTION_CONTROL_V3
  path: docs/specs/SVC_WORKFLOW_EXECUTION_CONTROL_V3.md
  kind: implementation_spec
  status: accepted under Owner decision #125; implementation_authority: contracts; production_apply_authority: none
  paired_authority: AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V1
  supersedes: SVC_WORKFLOW_EXECUTION_CONTROL_V2 and SVC_WORKFLOW_EXECUTION_CONTROL_V1
  acceptance_record: https://github.com/mayf3/svc-workflow/issues/125#issuecomment-6600869500
  historical_retirement_path: V1 -> V2 -> V3 (existing V1 -> V2 backlink retained)

SVC_WORKFLOW_GOVERNANCE_CHILD_RETURN_V2 / PREREQUISITE_ORCHESTRATION_V4
  path: docs/specs/ (exact filenames above)
  kind: implementation_spec
  status: accepted; implementation_authority: contracts; production_apply_authority: none
  paired_authority: AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V1
  supersedes: corresponding direct predecessor; reciprocal lifecycle links recorded

SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V2
  path: docs/specs/SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V2.md
  kind: implementation_spec
  status: accepted; implementation_authority: contracts; production_apply_authority: none
  paired_authority: AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2
  supersedes: SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V1

SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3
  path: docs/specs/SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3.md
  kind: implementation_spec
  status: accepted; implementation_authority: contracts; production_apply_authority: none
  paired_authority: AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2 (unchanged canonical runtime consumer)
  supersedes: SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2
  acceptance_record: ART/node-reference-authoring-spec-20261029/ROOT_OWNER_ACCEPTANCE.json
  accepted_semantic_head: c02916db775fb7e7d1e74cb77dd3df7079a7e54c

SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3
  path: docs/specs/SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3.md
  kind: implementation_spec
  status: accepted; implementation_authority: contracts; production_apply_authority: none
  paired_authority: AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2 (unchanged canonical runtime consumer)
  supersedes: SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V2
  acceptance_record: ART/node-reference-authoring-spec-20261029/ROOT_OWNER_ACCEPTANCE.json
  accepted_semantic_head: c02916db775fb7e7d1e74cb77dd3df7079a7e54c

SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V2
  path: docs/specs/SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V2.md
  kind: implementation_spec
  status: accepted
  supersedes: SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V1

# === Superseded History (Descending Order) ===

SVC_WORKFLOW_PRODUCT_BOUNDARY_V18
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V18.md
  kind: product_direction
  status: superseded
  accepted_proposal_head: 124e901d239d5fc4abf52e5136fdbb964d731d0c
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V19

SVC_WORKFLOW_PRODUCT_BOUNDARY_V17
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V17.md
  kind: product_direction
  status: superseded
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/164
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V16
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V18

SVC_WORKFLOW_PRODUCT_BOUNDARY_V16
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V16.md
  kind: product_direction
  status: superseded
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/160
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V15
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V17

SVC_WORKFLOW_PRODUCT_BOUNDARY_V15
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V15.md
  kind: product_direction
  status: superseded
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/155
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V14
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V16

SVC_WORKFLOW_PRODUCT_BOUNDARY_V14
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V14.md
  kind: product_direction
  status: superseded
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V15
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/153
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V13

SVC_WORKFLOW_PRODUCT_BOUNDARY_V13
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V13.md
  kind: product_direction
  status: superseded
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V12
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V14

SVC_WORKFLOW_PRODUCT_BOUNDARY_V12
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V12.md
  kind: product_direction
  status: superseded
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V11
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V13

SVC_WORKFLOW_PRODUCT_BOUNDARY_V11
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V11.md
  kind: product_direction
  status: superseded
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V10
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V12

SVC_WORKFLOW_PRODUCT_BOUNDARY_V10
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V10.md
  kind: product_direction
  status: superseded
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V9
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V11

SVC_WORKFLOW_PRODUCT_BOUNDARY_V9
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V9.md
  kind: product_direction
  status: superseded
  supersedes: SVC_WORKFLOW_PRODUCT_BOUNDARY_V8
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V10

SVC_WORKFLOW_PRODUCT_BOUNDARY_V8
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V8.md
  kind: product_direction
  status: superseded
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V9

SVC_WORKFLOW_PRODUCT_BOUNDARY_V7
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V7.md
  kind: product_direction
  status: superseded
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V8

SVC_WORKFLOW_PRODUCT_BOUNDARY_V6
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V6.md
  kind: product_direction
  status: superseded
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V7

SVC_WORKFLOW_PRODUCT_BOUNDARY_V5
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V5.md
  kind: product_direction
  status: superseded
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V6

SVC_WORKFLOW_PRODUCT_BOUNDARY_V4
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V4.md
  kind: product_direction
  status: superseded
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V5

SVC_WORKFLOW_PRODUCT_BOUNDARY_V3
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V3.md
  kind: product_direction
  status: superseded
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V4

SVC_WORKFLOW_PRODUCT_BOUNDARY_V2
  path: docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V2.md
  kind: product_direction
  status: superseded
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V3

SVC_WORKFLOW_PRODUCT_BOUNDARY_V1
  path: PRODUCT-BOUNDARY.md
  kind: product_direction
  status: superseded
  superseded_by: SVC_WORKFLOW_PRODUCT_BOUNDARY_V2

SVC_WORKFLOW_ARCHITECTURE_V0_4_12
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_12.md
  kind: architecture
  status: superseded
  accepted_proposal_head: 124e901d239d5fc4abf52e5136fdbb964d731d0c
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_11
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_13

SVC_WORKFLOW_ARCHITECTURE_V0_4_11
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_11.md
  kind: architecture
  status: superseded
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/164
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_10
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_12

SVC_WORKFLOW_ARCHITECTURE_V0_4_10
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_10.md
  kind: architecture
  status: superseded
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/160
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_9
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_11

SVC_WORKFLOW_ARCHITECTURE_V0_4_9
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_9.md
  kind: architecture
  status: superseded
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/155
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_8
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_10

SVC_WORKFLOW_ARCHITECTURE_V0_4_8
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_8.md
  kind: architecture
  status: superseded
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_9
  acceptance_record: https://github.com/mayf3/svc-workflow/pull/153
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_7

SVC_WORKFLOW_ARCHITECTURE_V0_4_7
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_7.md
  kind: architecture
  status: superseded
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_6
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_8

SVC_WORKFLOW_ARCHITECTURE_V0_4_6
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_6.md
  kind: architecture
  status: superseded
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_5
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_7

SVC_WORKFLOW_ARCHITECTURE_V0_4_5
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_5.md
  kind: architecture
  status: superseded
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_4
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_6

SVC_WORKFLOW_ARCHITECTURE_V0_4_4
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_4.md
  kind: architecture
  status: superseded
  supersedes: SVC_WORKFLOW_ARCHITECTURE_V0_4_3
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_5

SVC_WORKFLOW_ARCHITECTURE_V0_4_3
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_3.md
  kind: architecture
  status: superseded
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_4

SVC_WORKFLOW_ARCHITECTURE_V0_4_1
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_1.md
  kind: architecture
  status: superseded
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_3

SVC_WORKFLOW_ARCHITECTURE_V0_4_0
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_0.md
  kind: architecture
  status: superseded
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_1

> SVC_WORKFLOW_ARCHITECTURE_V0_3_1
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_3_1.md
  kind: architecture
  status: superseded
  superseded_by: SVC_WORKFLOW_ARCHITECTURE_V0_4_0

> SVC_WORKFLOW_CANCEL_ARCHIVE_GOVERNANCE_V0_3_2
  path: docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_3_2.md
  kind: architecture refinement for Cancel / Archive only

POSTGRES_STORAGE_CONTRACT_V0_3
  path: docs/contracts/POSTGRES_STORAGE_CONTRACT_V0_3.md
  kind: storage_contract
  status: superseded
  supersedes: POSTGRES_STORAGE_CONTRACT_V0_2
  superseded_by: POSTGRES_STORAGE_CONTRACT_V0_4

POSTGRES_STORAGE_CONTRACT_V0_2
  path: docs/contracts/POSTGRES_STORAGE_CONTRACT_V0_2.md
  kind: storage_contract
  status: superseded
  supersedes: POSTGRES_STORAGE_CONTRACT_V0_1
  superseded_by: POSTGRES_STORAGE_CONTRACT_V0_3

SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V1
  path: docs/specs/SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V1.md
  kind: implementation_spec
  status: superseded
  superseded_by: SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V2

SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V3
  path: docs/specs/SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V3.md
  kind: implementation_spec
  status: superseded
  supersedes: SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V2
  paired_authority: AGENT_CORE_WORKFLOW_PREREQUISITE_ORCHESTRATION_V3
  superseded_by: SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V4

SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V2
  path: docs/specs/SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V2.md
  kind: implementation_spec
  status: superseded
  supersedes: SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V1
  paired_authority: AGENT_CORE_WORKFLOW_PREREQUISITE_ORCHESTRATION_V2
  superseded_by: SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V3

SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V1
  path: docs/specs/SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V1.md
  kind: implementation_spec
  status: superseded
  paired_authority: AGENT_CORE_WORKFLOW_PREREQUISITE_ORCHESTRATION_V1
  effective_after: both accepted authority branches merge
  superseded_by: SVC_WORKFLOW_PREREQUISITE_ORCHESTRATION_V2

SVC_WORKFLOW_EXECUTION_CONTROL_V2
  path: docs/specs/SVC_WORKFLOW_EXECUTION_CONTROL_V2.md
  kind: implementation_spec
  status: superseded; historical acceptance retained
  supersedes: SVC_WORKFLOW_EXECUTION_CONTROL_V1
  superseded_by: SVC_WORKFLOW_EXECUTION_CONTROL_V3

SVC_WORKFLOW_EXECUTION_CONTROL_V1
  path: docs/specs/SVC_WORKFLOW_EXECUTION_CONTROL_V1.md
  kind: implementation_spec
  status: superseded; historical acceptance retained
  superseded_by: SVC_WORKFLOW_EXECUTION_CONTROL_V2

SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V1
  path: docs/specs/SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V1.md
  kind: implementation_spec
  status: superseded
  superseded_by: SVC_WORKFLOW_ACCEPTANCE_CONTEXT_BINDING_V2

SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V2
  path: docs/specs/SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V2.md
  kind: implementation_spec
  status: superseded; historical acceptance retained
  supersedes: SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V1
  superseded_by: SVC_WORKFLOW_VISIT_ACTIVATION_IMPL_V3

SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2
  path: docs/specs/SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2.md
  kind: implementation_spec
  status: superseded; historical acceptance retained
  paired_authority: AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2
  supersedes: SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V1
  superseded_by: SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V3

SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V1
  path: docs/specs/SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V1.md
  kind: implementation_spec
  status: superseded
  paired_authority: AGENT_CORE_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V1
  superseded_by: SVC_WORKFLOW_OWNER_OBLIGATION_WORKFLOWS_V2

> other explicitly accepted, frozen, or effective local Architecture and long-lived invariant authorities in their declared scopes

> accepted governing Specs under docs/specs/ that explicitly name their parent authorities

> code, tests, migrations, schemas, configuration, deployment state, runtime observations, and operational records
```

The governance adoption Spec is a top-level authority only for repository development process. It does not outrank, replace, or redefine Product Direction or product Architecture.

Rules:

- scope is discovery metadata, not an implicit precedence algorithm;
- a newer file does not automatically win;
- a more specific file does not silently override a parent authority;
- code, tests, runtime, and operational records are descriptive and may conform or drift;
- conflicting accepted authorities block implementation until reconciled explicitly;
- external repositories may be referenced at exact revisions but cannot be governed or superseded here.

## Existing-authority bridge

This adoption is forward-only.

```text
NO_BULK_HISTORY_REWRITE = YES
NO_AUTOMATIC_RECLASSIFICATION_OF_LEGACY_DOCS = YES
```

Existing files under `docs/architecture/`, `docs/contracts/`, `contracts/`, and related historical locations retain only the authority and status already established by their own text and review history at adoption base `8cda3d05e1c22814b7aeaace97d317380df83836`.

The adoption does not make every legacy document accepted, does not demote a previously frozen/effective authority, and does not treat directory location alone as authority. When future work depends on a legacy document, PREFLIGHT MUST identify its exact path, revision, declared status, owning scope, and relationship to the new governing Spec.

New governing Specs use `docs/specs/<SPEC_ID>.md` and the vendored Spec format.

## Acceptance and exception actors

```text
SPEC_ACCEPTANCE_ACTORS = repository owner mayf3, or an explicitly authorized svc-workflow maintainer
GOVERNANCE_ADOPTION_ACCEPTANCE_ACTOR = repository owner mayf3
MECHANICAL_EXEMPTION_REVIEWERS = a reviewer independent from the change author, with final acceptance by an authorized maintainer
EMERGENCY_AUTHORIZATION_ACTORS = repository owner mayf3, or an explicitly designated incident commander / maintainer
```

Authoring, independent semantic review, and acceptance are distinct acts. A review recommendation does not perform acceptance. The exact final accepted head requires an independent final-head recheck.

## Governing and persistence locations

```text
PRODUCT_DIRECTION = docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V19.md
PRIMARY_ARCHITECTURE = docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_13.md
ACCEPTED_PRODUCT_SUCCESSOR = docs/product/SVC_WORKFLOW_PRODUCT_BOUNDARY_V19.md
ACCEPTED_ARCHITECTURE_SUCCESSOR = docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_13.md
ARCHITECTURE_REFINEMENTS = docs/architecture/
LEGACY_IMPLEMENTATION_CONTRACTS = docs/contracts/
EXTERNAL_HTTP_CONTRACT_BUNDLE = contracts/workflow-http/
GOVERNING_SPECS = docs/specs/
INVESTIGATIONS = GitHub Issues; use docs/investigations/ when a repository file is required
CONFORMANCE_REPORTS = implementation PR records; use docs/reports/ when evidence spans environments, migrations, restarts, canaries, or external services
REVIEW_RECORDS = persistent PR review or a repository report linked from the PR
```

Durable rejected, no-change, reuse, or deferred findings MUST NOT exist only in chat. Persist them as an Investigation Record, issue, or investigation PR.

## svc-workflow change classification

The following are non-mechanical by default and require PREFLIGHT:

- Rust behavior, module boundaries, domain semantics, or public/internal error behavior;
- PostgreSQL migrations, constraints, triggers, indexes, transaction or lock order;
- identity, authentication, authorization, Domain isolation, token, scope, or trust semantics;
- workflow Definition, Instance, Visit, Submission, Event, Assistance, cancellation, archive, recovery, replay, or idempotency semantics;
- OpenAPI, HTTP contract bundle, SDK behavior, wire compatibility, or generated contract artifacts;
- timeout, retry, unknown-outcome, readiness, rollout, release, rollback, or deployment behavior;
- tests whose expected results define or change system behavior;
- repository process, required verification, or CI policy.

Dependency upgrades, deletion of apparently unused behavior, and unproven “refactor-only” changes are not mechanical by default.

## Emergency boundary

Emergency action before a normal Spec cycle is limited to:

```text
rollback
shutdown or disablement
containment
credential revocation
isolation
```

It requires an incident reference, authorized approval, and `DURABLE_NEW_BEHAVIOR = NO`. Permanent repair follows the normal Spec-first process.

## Enforcement truth

For this bootstrap candidate:

```text
ENFORCEMENT_LEVEL = MANUAL_POLICY after accepted adoption is merged
DISTRIBUTION_INTEGRITY_CHECK = AVAILABLE via .agents/tools/verify_governance.py
SPEC_FRONTMATTER_SCHEMA = AVAILABLE
FULL_SPEC_SYNTAX_GATE = NOT_IMPLEMENTED
BASE_BRANCH_MERGE_GATE = NOT_IMPLEMENTED
SEMANTIC_REVIEW = independent human/Agent judgment, not CI
BRANCH_PROTECTION_REQUIRED_CHECK = NOT_CONFIGURED
PRODUCT_CONFORMANCE_AUTOMATION = NOT_IMPLEMENTED
```

Do not claim an unbypassable gate until the check, required status, and branch protection are actually active.

## Governance updates and rollback

An upstream change has no effect until a separate docs-only update PR pins a new exact source commit, updates the lock and vendored bytes, receives independent review and local acceptance, and is merged.

Rollback is a Git revert of the complete adoption or update commit. Do not hand-edit vendored files to approximate another revision.
