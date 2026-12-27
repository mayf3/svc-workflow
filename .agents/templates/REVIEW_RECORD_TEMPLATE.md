# Review Record

Current structured decisions use route schema v2; legacy inspection is not a readiness result.

Here `REVIEW_SCOPE` maps to the route's `review.scope` for this Head.
A receipt-only change can use `DELTA` with a final Head recheck.
Record which Contracts were covered in the [Conformance Record](CONFORMANCE_RECORD_TEMPLATE.md),
where `AFFECTED` is a matrix choice.

## Coordinates

```text
REPOSITORY =
REVIEW_KIND = SPEC | AFFECTED_CONTRACT | CONTROLLED_OPERATION | FINAL_HEAD
REVIEW_TARGET_HEAD =
BASE_HEAD =
CURRENT_BASE_HEAD =
REVIEWER_ID =
AUTHOR_ID =
ASSURANCE_LEVEL =
REVIEWED_AT =
```

## Result

```text
SPEC_REVIEW = ACCEPT | REVISE | NOT_APPLICABLE
AUTHOR_INDEPENDENCE = PASS | FAIL | NOT_REQUIRED
AUTHORITY_REVIEW = PASS | FAIL
PRIMITIVE_BOUNDARY_REVIEW = PASS | FAIL | NOT_APPLICABLE
CONTRACT_REVIEW = PASS | FAIL | NOT_APPLICABLE
ACCEPTANCE_COVERAGE_REVIEW = PASS | FAIL | NOT_APPLICABLE
MANDATE_SCOPE_REVIEW = PASS | FAIL | NOT_APPLICABLE
EVIDENCE_REVIEWABILITY = PASS | FAIL | NOT_APPLICABLE
BASE_IMPACT = NONE | BOUNDED | RELEVANT
REVIEW_SCOPE = NONE | DELTA | FULL
SCOPE_REASON = <when scope is DELTA or FULL>
IMPACT_EVIDENCE = <bound diff / authority / dependency check references>
FULL_REVIEW_BASIS = INITIAL_REVIEW | ACCEPTED_FULL_GATE | UNBOUNDED_IMPACT
                   # only for FULL; Head movement alone is insufficient
BLOCKERS =
SPEC_GAPS =
FOLLOW_UPS =
TOOLING_DEBT =
IMPLEMENTATION_ALLOWED = YES | NO | NOT_APPLICABLE
MERGE_READY = YES | NO | NOT_APPLICABLE
OPERATION_ALLOWED = YES | NO | NOT_APPLICABLE
NEXT_ACTION = CONTINUE | STOP | RE_PREFLIGHT | OWNER_DECISION
```

## Repository quality when affected

Summarize privacy review scope, uncovered materials and corrections without
recording private values or identifying paths.

Record the [reader task](../protocol/REPOSITORY_QUALITY_V1.md), structural
and documentation impact, expected and observed result in the stated
environment, public scope and remaining limits. Link existing evidence.
Explain conditional exclusions briefly. No separate checklist is required.

## Blocking finding

```text
BLOCKER_CLASS = CONTRACT_VIOLATION | REPOSITORY_INVARIANT_VIOLATION |
                CONCRETE_REGRESSION | SECURITY_OR_DATA_LOSS |
                FALSE_EVIDENCE | SCOPE_ESCALATION | REQUIRED_GATE_FAILURE
SOURCE_TYPE = ACCEPTED_PRODUCT_AUTHORITY | ACCEPTED_LOCAL_GOVERNANCE |
              MACHINE_GATE | EXECUTION_MANDATE
SOURCE =
COUNTEREXAMPLE =
IMPACT =
MINIMAL_CLOSURE =
AFFECTED_READINESS = <dependent implementation_allowed / merge_ready / operation_allowed>
```

Non-Blocker kinds are `SPEC_GAP`, `FOLLOW_UP`, and `TOOLING_DEBT`. A load-bearing gap sets dependent readiness to `NOT_READY` but does not let Reviewer write a Contract.

## Stopping Spec gap (only when LOAD_BEARING)

Keep this diagnosis in the same record; no separate proposal is needed merely to explain a stop. Structured keys live under `spec_gap_detail`:

```text
affected_action =
missing_decision =
authority_search = <active authorities examined and the uncovered decision>
counterexample = <reachable failure if that decision remains unresolved>
impact =
minimal_closure =
avoidance_analysis = <can scope reduction or an existing authorized path avoid the dependency?>
```

A missing decision need not cite a nonexistent Contract. An incomplete diagnosis is not execution permission; safely pause the affected work to obtain the missing fact. Existing Blocker sources, exact authorization, and required Evidence remain binding.

## Model convergence exit (conditional)

```text
MODEL_CONVERGENCE_APPLICABLE = YES | NO

# Remaining fields are required only when MODEL_CONVERGENCE_APPLICABLE = YES,
# i.e. the change claims convergence, retirement, or migration completion;
# when NO, skip them.
NEW_PATH_USABLE = PROVEN | NOT_PROVEN | NOT_APPLICABLE
OLD_EXECUTION_PATH_RETIRED = PROVEN | NOT_PROVEN | NOT_APPLICABLE
RECOVERY_DOES_NOT_REVIVE_OLD_PATH = PROVEN | NOT_PROVEN | NOT_APPLICABLE
NEW_PATH_EVIDENCE =
OLD_PATH_EXIT_EVIDENCE =
NON_REVIVAL_EVIDENCE =
```

Each proof binds scope, revision, environment, and observation time. Historical evidence, audits, receipts, and migration records remain valid retention and are not convergence debts; a stable supported public facade is not required to retire. A remaining temporary bridge needs a real consumer and an exit condition, and marks the result a bounded stage, not final convergence.

## Model-guided review (affected behavior only)

For behavior changes, review the modeling assessment proportionally; skip empty
forms for editorial/cosmetic work. Reference existing records where sufficient:

- affected behavior, model/property revision and critical-mechanism coverage;
- for an affected [decision](../protocol/MODEL_CODE_CONFORMANCE_V1.md#reasoning-about-a-decision),
  challenge a premise independently when required. Check the intended integrated
  version, recovery, who was interrupted and the scope of any authorization;
- assumptions, reachable normal/failure cases, actual atomicity and external
  effects; no target guarantee hidden as an unverified premise;
- verification choice and actual scope; deferred proof retains its reason,
  gap, controls, owner and completion/reassessment trigger, and cannot waive an
  already required proof;
- concrete implementation mapping and supporting premises, with tests/traces
  distinguished from a complete refinement proof;
- separate model, implementation, and original acceptance evidence; missing,
  conditional and unexecuted claims remain visible;
- counterexample repair preserves the original outcome and links affected
  shared knowledge/consumers; a model-only fix does not close product acceptance.

Use existing Blocker classes, legal sources, and affected-readiness rules.
Unrelated proofs, optional generality, or a preferred tool are not new gates.
An authorized repair independent of a disputed assumption keeps its normal route.

## Final accepted-Head binding

```text
REVIEWED_SPEC_COMMIT =
FINAL_ACCEPTED_HEAD =
ACCEPTANCE_ACTOR =
ACCEPTED_AT =
SEMANTIC_DELTA_AFTER_REVIEW = NONE | DETECTED
FINAL_HEAD_RECHECK = PASS | FAIL
```


## Refinement and assumption-probe review (conditional)

For affected critical stateful behavior, check:

- concrete/abstract relation, initial correspondence, step simulation and
  observation mapping; verify the claim does not exceed its proof/test scope;
- structured traces bind exact code/model revisions, transition IDs and causal
  relations; incomplete collection cannot produce PASS;
- model-driven tests retain seeds and replayable counterexamples; runtime
  invariant failures have explicit product behavior;
- every load-bearing environment assumption has a named owner, proposition,
  probe, timing, validity, failure behavior, evidence and blind spots;
- positive probe results are snapshot-scoped; stale, unavailable and UNKNOWN
  results do not satisfy a premise;
- declared subject, actual probe input/endpoint and object used are bound;
  source commits or self-reported context alone do not identify the final
  artifact or prove execution against it;
- use-time coordinates include relevant runtime generation and known
  revocation; TTL does not prove continuous truth, and A-tested/B-used or
  revoked-within-TTL cases exercise the affected evidence boundary;
- missing evidence keeps its reason visible without treating the premise as
  disproven, and blocks only actions dependent on the required premise;
- verifier/oracle/probe changes include positive and negative controls;
- changed model/code/verifier/environment coordinates invalidate affected
  evidence, while reused evidence has an explicit bounded impact rationale.

Do not require a full refinement proof where a bounded test is the declared
assurance method. Do not call a bounded trace/property test a general proof.
