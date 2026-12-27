# Conformance Record

Here `REVIEW_SCOPE` selects the Contracts in the matrix. Record a Head
recheck separately as `review.scope` in the [Review Record](REVIEW_RECORD_TEMPLATE.md).
For example, affected Contracts use `AFFECTED` even when a receipt-only
Head change calls for `DELTA` review.

## Bound tuple

```text
REPOSITORY =
PRIMARY_AUTHORITY =
AUTHORITY_REVISION =
IMPLEMENTATION_BASE_COMMIT =
IMPLEMENTATION_COMMIT =
ENVIRONMENT =
EVALUATED_AT =
EVALUATOR_ID =
ASSURANCE_LEVEL = ROUTINE | DURABLE | CONTROLLED
REVIEW_SCOPE = AFFECTED | FULL
EXECUTION_MANDATE = <reference | NOT_APPLICABLE>
RECEIPT = <reference | NOT_APPLICABLE>
```

## Affected-surface justification

For [decisions](../protocol/MODEL_CODE_CONFORMANCE_V1.md#reasoning-about-a-decision)
map the fully qualified property and its premises to code. In the matrix point
to the counterexample and recovery, measured runtime evidence and any separate
human acceptance. Keep missing observations explicit.

- affected Contracts:
- directly dependent accepted invariants:
- omitted Contracts and why unaffected:
- reason full matrix is or is not required:

## Contract matrix

| Contract | Implementation / operation | Mechanism | Observation IDs | Evidence IDs | Result |
|---|---|---|---|---|---|
| `CTR-EXAMPLE-001` | `path:symbol` or operation | test/probe/query/manual | `OBS-...` | `EVD-...` | VERIFIED / DRIFTED / UNKNOWN / NOT_APPLICABLE |

Every `NOT_APPLICABLE` result requires a Contract-derived reason.

## Model, implementation, and original acceptance evidence (when applicable)

When an assurance claim relies on a model, reference each layer separately.
Use only the affected scope; this table adds no approval stage or product gate.
Editorial/cosmetic work does not require an empty model-evidence table.

| Layer | Bound target and evidence | Actual result, scope and limitations |
|---|---|---|
| Model | Exact model/property revision; theorem/checker/toolchain; assumptions, axioms and excluded obligations | Proven, bounded, conditional, deferred or unexecuted, with its actual evidence |
| Implementation mapping | Code/input revision; state/action/observation mapping; premise evidence and failure-boundary checks | Formal refinement or scoped tests/traces, without conflating them |
| Original acceptance | Original task/Contract, environment, input and artifact/run coordinates; applicable executed acceptance | Actual required outcome and remaining unknowns, including required human evaluation |

A model proof alone cannot promote the aggregate to product acceptance. Deferred
proof records retain reason, remaining gap, controls, owner and an explicit
completion/reassessment trigger; an accepted proof gate remains binding.
For counterexample repairs, retain the original issue and acceptance, identify
which layer changed, and record the original acceptance result after repair.
Reused evidence requires an affected-coordinate impact check.

## Aggregate

```text
IMPLEMENTATION_STATE = NOT_STARTED | IN_PROGRESS | COMPLETE
VERIFICATION_STATE = NOT_RUN | PARTIAL | SUFFICIENT
CONFORMANCE_RESULT = UNKNOWN | VERIFIED | DRIFTED
CONTRACTS_TOTAL =
CONTRACTS_VERIFIED =
CONTRACTS_DRIFTED =
CONTRACTS_UNKNOWN =
CONTRACTS_NOT_APPLICABLE =
DONE_WHEN_MET = YES | NO
EXPANSION_TRIGGERED = YES | NO
IMPLEMENTATION_READY_TO_MERGE = YES | NO
OPERATION_COMPLETE = YES | NO | NOT_APPLICABLE
NEXT_ACTION = CONTINUE | STOP | RE_PREFLIGHT | OWNER_DECISION
```

Any drift produces aggregate `DRIFTED`; all applicable Contracts verified with sufficient Evidence produces `VERIFIED`; otherwise `UNKNOWN`.

`VERIFIED` applies only to the exact authority/implementation/environment/time tuple. A changed coordinate does not inherit it.

Each load-bearing result names `EVD-*` relations with source Observations, target Contract, relation, exact coordinates, sufficiency, limitations, and provenance.


## Refinement and environment conformance (when applicable)

| Item | Bound coordinate / evidence | Result and limitation |
|---|---|---|
| Concrete/abstract relation | model revision, relation ID, code mapping | |
| Initial correspondence | concrete initial states and abstract initial states | |
| Step simulation | proof or bounded test/trace method, exact scope (state + side effects) | |
| Observation mapping | event schema, projection and persisted observations | |
| Build or packaging (when relied on) | source → build recipe, flags, dependencies → artifact digest, translation assumptions | |
| Actual launch (when relied on) | installed digest, relevant mode, loader/arguments, environment, observed effect and negative control | |
| Trace validation | raw trace hash, schema, code/model revisions, validator revision | |
| Model-based tests | oracle revision, seed, replay corpus, `samples_run` / `antecedent_hits`, fault coverage | |
| Proposition type-binding | frozen `ExpectedClaim_*`, bound `@Theorem`, `claim_relation = EXACT_MATCH`, transitive axioms (zero `sorryAx`) | |
| Runtime invariants | invariant IDs, enforcement behavior and observations | |
| Assumption probes | ASM IDs, probe revision, actual subject/input or endpoint binding, environment snapshot, time/validity | |
| Witness scope | `PARAMETRIZED_INFINITE` / `FINITE_EXHAUSTIVE` (exact bound) / `BOUNDED_PBT` | |
| Observation vs verdict separation | `tool_observation`, `fixture_expectation`, `governance_verdict` | |
| Evidence use boundary | dependent action, final artifact digest or runtime instance; current coordinate comparison, revocation and interval control | |
| Measurement limits | source/execution trust, coverage, known counterevidence and unresolved premises | |
| Probe soundness | justification that positive result implies premise for that snapshot | |
| Negative controls | illegal transition, incomplete/stale trace, UNKNOWN probe, forged coordinates | |
| Evidence invalidation | changed coordinates, affected evidence and rerun/impact rationale | |

A trace or finite property-test run is bounded evidence, not a complete
refinement proof. A probe PASS is snapshot-scoped, not a future guarantee.
Keep unexecuted, stale, partial, unavailable and UNKNOWN evidence visible.


## Toolchain and machine evidence coordinates (when applicable)

Use this section only when the assurance claim depends on these mechanisms. Reuse
existing receipts and project identifiers; do not fill an empty matrix for
routine/editorial work.

```text
SPEC_REVISION =
MODEL_REVISION =
MODEL_CHECKER_AND_VERSION = <tool/version | NOT_APPLICABLE>
MODEL_CHECK_SCOPE = <finite scope/bound/inductive claim | NOT_APPLICABLE>
WITNESS_KIND = <PARAMETRIZED_INFINITE | FINITE_EXHAUSTIVE | BOUNDED_PBT | NOT_APPLICABLE>
PROPOSITION_BINDING_RECEIPT = <Lean ExpectedClaim check + axiom audit | NOT_APPLICABLE>
LEAN_TOOLCHAIN = <exact version | NOT_APPLICABLE>
LEAN_AXIOM_AUDIT = <receipt/hash | NOT_APPLICABLE>
IMPLEMENTATION_REVISION =
MAPPING_REVISION = <adapter/map commit | NOT_APPLICABLE>
PBT_FRAMEWORK_AND_VERSION = <tool/version | NOT_APPLICABLE>
PBT_SEED_AND_REPLAY = <seed/path/corpus | NOT_APPLICABLE>
ANTECEDENT_HIT_TELEMETRY = <samples_run=..., antecedent_hits=... | NOT_APPLICABLE>
CONFORMANCE_RECEIPT_JSON = <path/hash validated by validate_conformance_record.py | NOT_APPLICABLE>
TRACE_SCHEMA_REVISION = <schema | NOT_APPLICABLE>
TRACE_VALIDATOR_REVISION = <verifier commit | NOT_APPLICABLE>
TRACE_COMPLETENESS_RECEIPT = <watermark/sequence/segment-close | NOT_APPLICABLE>
ASSUMPTION_PROBE_REVISION = <probe commit | NOT_APPLICABLE>
ENVIRONMENT_SNAPSHOT_AND_TTL = <scope hash/time/expiry | NOT_APPLICABLE>
VERIFIER_NEGATIVE_CONTROL_RECEIPT = <run/artifact | NOT_APPLICABLE>
EVIDENCE_GRAPH_HASH = <generated graph hash | NOT_APPLICABLE>
ORIGINAL_ACCEPTANCE_RECEIPT =
```

Model checking, bounded testing, Trace Validation, theorem proof and original
acceptance remain distinct claim types. A trace without completeness evidence
cannot be recorded as complete conformance. A probe PASS applies only to its
observed scope and validity period. Generated Evidence Graphs are indexes, not
authoritative Specs or manually maintained source files.

### Reusable verifier receipt (when adopted)

| Item | Coordinate or result |
|---|---|
| Primitives producer and artifact | Full commit, receipt digest, independent verifier run |
| Frozen claim | Requirement/authority revision, claim ID, exact theorem type and symbol |
| Candidate search or negative control | Evidence class, subject outcome, expected outcome, gate verdict, eligible case count |
| Reproduction | Initial state, minimized trace or infinite-run witness, replay location, bounds/fairness |
| Requested gate | Required kernel claims, axiom audit, admitted claims, remaining implementation and business evidence |

For the aggregate pilot add the independently expected model, implementation, mapping, verifier and Spec coordinates, the two trusted receipt digests, and each required positive claim ID. Record the effective scoped verdict and the original product acceptance separately.

### When claiming a rule improved

Link the authority and frozen case plan, the two run digests and the
[comparison](../protocol/MODEL_CODE_CONFORMANCE_V1.md#15-comparing-revisions-of-a-decision-rule).
Record the comparison type, gains, unserved cases, ordered effects, measured
cost and bounds. Include the retained counterexample, observation collisions,
coverage argument and residual product check. Describe any changed criterion
and the two re-runs under it.
