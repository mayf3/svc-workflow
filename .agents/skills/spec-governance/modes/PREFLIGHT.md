# PREFLIGHT mode

## Goal

Select the shortest authorized route by classifying Product Authority, execution complexity, failure consequence, and readiness independently.

## Procedure

Resume an existing valid record for the same authorized request; do not recreate a full census merely because the session or packet name changed. Read only active relevant authorities and the evidence needed for the next action. A current summary is an index, not authorization. For expanding delivery, use the grammar's Bounded delivery loop and the existing Brief's conditional delivery fields.

1. Bind target repository, `REVIEW_TARGET_HEAD`, `BASE_HEAD`, `CURRENT_BASE_HEAD`, Goal/target, and Current Gap.
2. Read local precedence, exact adoption lock, Product Direction, Architecture/invariants, overlapping accepted Specs, named proposed target, and exact external authorities.
3. Record qualified Observations; separate a Working Guess when interpretation changes routing.
4. Choose one Authority action:

```text
REUSE | AMEND | SUPERSEDE | NEW
```

Named proposal:

```text
scope/ownership/bounded Decision identity unchanged -> AMEND
any changed -> NEW
```

Accepted authority:

```text
already decides behavior, no meaning change -> REUSE
strictly additive new IDs under unchanged accepted Decisions -> AMEND
accepted meaning changes -> SUPERSEDE
no owner for independent decision -> NEW
```

5. Choose Plan from complexity: `NONE | BRIEF | EXEC_PLAN`.
6. Choose Assurance from consequence: `ROUTINE | DURABLE | CONTROLLED`.
7. Check route stage, authority accepted in base, implementation authority, attributable mutation authorization, target/scope/effects/Done When, isolated write surface, Controlled Runbook, load-bearing gap, Evidence reviewability, live authority gap, emergency containment, Base impact, Done When, and Expansion Trigger.
8. Use the route table in `.agents/README.md`.

## Repository quality when affected

Before committing or transferring anything, identify the actual recipients,
new history and artifacts. Exclude personal private information even for
private targets. Keep necessary public attribution. If unsure, hold the
affected material for review.

Identify which reader task, module boundary, maintained document or public
surface changes. Use the [quality guide](../../../protocol/REPOSITORY_QUALITY_V1.md)
for affected checks. Distinguish a local fix from first publication or an
external release. Check local adoption separately from permission to act.
Directory signals prompt inspection only. Do not delay authorized containment.

## Affected-work convergence probe

Only when the task actually touches historical IDs, duplicate models, old fields or configuration keys, old API/CLI entrypoints, legacy state stores, fallback paths, compatibility adapters, replacement dependencies, or old runtimes/recovery paths, ask:

```text
1. Under the current business responsibility, which current and legacy
   alternatives exist?
2. Who owns each affected fact?
3. Which alternatives still have real consumers?
4. Can the duplication be migrated, deleted, or refactored away instead of
   adding a permanent mapping or fallback?
5. If a bridge is unavoidable: who is the real consumer, and what is the
   exit condition?
6. What are this task's planned RETAIN / RETIRE / MIGRATE /
   TEMPORARY_BRIDGE dispositions?
```

Two identifiers are not duplication by themselves. Converge only the same business responsibility served by multiple independently maintained executable models, and preserve genuinely distinct entities. Record applicable answers in the Change Brief's Model convergence fields.

An unrelated task skips this probe entirely: no global census, no empty convergence matrix, no new approval.

## Output

```text
SPEC_GOVERNANCE_MODE = PREFLIGHT
TARGET_REPOSITORY = <owner/repository>
REVIEW_TARGET_HEAD = <sha | NOT_APPLICABLE>
BASE_HEAD = <sha | NOT_APPLICABLE>
CURRENT_BASE_HEAD = <sha | NOT_APPLICABLE>
ROUTE_STAGE = AUTHORITY_AUTHORING | IMPLEMENTATION | OPERATION
AUTHORITY_ACCEPTED_IN_BASE = YES | NO | NOT_APPLICABLE
GOAL_OR_TARGET = <outcome>
CURRENT_GAP = <gap>
OBSERVATIONS = <qualified items>
WORKING_GUESS = <item | NOT_APPLICABLE>
AUTHORITY_ACTION = REUSE | AMEND | SUPERSEDE | NEW |
                   AMEND_OR_NEW_PENDING_OWNERSHIP
PRIMARY_AUTHORITY = <ID@revision | NONE>
RELATED_AUTHORITIES = <IDs@revisions | NONE>
IMPLEMENTATION_AUTHORITY = contracts | none | unknown | not_applicable
ATOMIC_SPEC_IMPLEMENTATION_PERMITTED = YES | NO
PLAN_LEVEL = NONE | BRIEF | EXEC_PLAN
ASSURANCE_LEVEL = ROUTINE | DURABLE | CONTROLLED
EXECUTION_MANDATE = VALID | INVALID | NOT_APPLICABLE
MUTATION_AUTHORIZATION = VALID | INVALID | NOT_APPLICABLE
ISOLATED_WRITE_SURFACE = YES | NO | NOT_APPLICABLE
CONTROLLED_RUNBOOK_REQUIRED = YES | NO
SPEC_GAP_DEPENDENCY = NONE | NON_LOAD_BEARING | LOAD_BEARING
EVIDENCE_REVIEWABILITY = PASS | FAIL | NOT_APPLICABLE
LIVE_AUTHORITY_GAP = NONE | DETECTED
OWNER_DECISION_REQUIRED = YES | NO
EMERGENCY_STATE = NONE | ACTIVE
EMERGENCY_ACTION = NONE | ROLLBACK | DISABLEMENT | SHUTDOWN |
                   REVOCATION | ISOLATION | CONTAINMENT
INCIDENT_REFERENCE = <reference | NOT_APPLICABLE>
BASE_IMPACT = NONE | BOUNDED | RELEVANT
IMPLEMENTATION_ALLOWED = YES | NO | NOT_APPLICABLE
MERGE_READY = YES | NO | NOT_APPLICABLE
OPERATION_ALLOWED = YES | NO | NOT_APPLICABLE
EVIDENCE_NEEDED = <items>
DONE_WHEN = <observable result>
EXPANSION_TRIGGER = <condition | NOT_APPLICABLE>
NEXT_REAL_ACTION = <product-facing action | NOT_APPLICABLE>
NEXT_ACTION = CONTINUE | STOP | RE_PREFLIGHT | OWNER_DECISION
```

Do not start semantic implementation or mutation when the relevant readiness flag is `NO`. A `LOAD_BEARING` label needs the protocol's `spec_gap_detail` dependency diagnosis. Missing diagnosis is not permission to continue and not a reason to invent a larger product design. Scope the pause to the actual dependency and request its minimum missing fact. Once the next action's gates and authorization are satisfied, execute it rather than re-running unchanged PREFLIGHT.

Hard routing effects:

```text
AMEND/NEW + CONTROLLED before authority acceptance -> docs-first; no implementation/operation
SUPERSEDE -> docs-first whole-authority successor; no same-stage implementation/operation
accepted authority, later work -> new REUSE task

any allowed mutation -> attributable authorization + isolated write surface
controlled allowed mutation -> target + actor/environment + exact operation
                               + abort/Secret/receipt/attempt bounds + runbook

LOAD_BEARING SPEC_GAP -> no REUSE; no unresolved pending action;
                         at least one applicable readiness = NO;
                         NEXT_ACTION = RE_PREFLIGHT

emergency -> Owner + incident + containment-only + no durable new behavior
             + later normal authority reconciliation
```
