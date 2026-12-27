# REVIEW mode

## Goal

Independently evaluate an exact candidate, affected implementation surface, controlled operation, or final accepted Head without creating Product Authority or expanding into open-ended research.

## Coordinates

```text
REPOSITORY
REVIEW_KIND = SPEC | AFFECTED_CONTRACT | CONTROLLED_OPERATION | FINAL_HEAD
REVIEW_TARGET_HEAD
BASE_HEAD
CURRENT_BASE_HEAD
REVIEWER_ID
AUTHOR_ID
ASSURANCE_LEVEL
```

Do not rely on unrecorded chat or inaccessible author-only material.

## Review scope

Use `review.scope = DELTA` for receipt-only Head changes, bounded semantic repairs, or bounded relevant Base changes; still independently recheck the final Head and all invalidated dependencies. Record `scope_reason` and `impact_evidence`. Use `FULL` only for `INITIAL_REVIEW`, an identified `ACCEPTED_FULL_GATE`, or demonstrated `UNBOUNDED_IMPACT`; a new SHA alone never requires it. The complete applicable production matrix stays mandatory, but unchanged mechanisms are not rerun without invalidation. Freeze scope/gates, not the ability to identify real risks.

Follow the grammar's bounded delivery cycle. Review repairs and reachable regressions; do not restart full-system research under a new candidate or packet name. Historical reviews remain evidence, not new authority. Prefer persisting recheck receipts in the PR conversation, so recording the result does not change the reviewed candidate Head.

## Passes

- **Authority/route:** local ownership, exact parents/refs, one unique Authority action, explicit implementation authority, proposal boundaries, no partial supersession, mandate scope.
- **Primitives/Evidence:** Observation versus interpretation, State coordinates, Claim support, load-bearing Evidence relations, reviewability, Secret-safe receipts.
- **Scope/stop:** Goal/Gap, non-goals, allowed/forbidden effects, Done When, Expansion Trigger, optional infrastructure not masquerading as progress.
- **Contracts/Acceptance:** relevant semantic paths; each Acceptance can produce Required Evidence and reject a concrete wrong implementation.
- **Base impact:** unrelated Base movement gets bounded conflict/authority/behavior/Evidence checking; candidate/relevant authority/behavior/conflict changes invalidate affected review.

### Repository quality when affected

Check the newly exposed history, content, metadata and attachments for
personal private information, including private destinations. Record only
non-identifying evidence. Recheck the corrected material before transfer.

Follow the [quality guide](../../../protocol/REPOSITORY_QUALITY_V1.md) from
the actual reader entrypoint. Test the documented outcome and the relevant
failure, check ownership and changed references, and state what remains
unknown. Check the whole exposed scope on first publication or external
release. Verify containment follow-up separately from a permanent change.

### Convergence exit (conditional)

Applies only when the change claims convergence, retirement, or migration completion; otherwise `NOT_APPLICABLE`. Before final convergence may pass, verify with bound evidence:

```text
NEW_PATH_USABLE                    the current path satisfies applicable business
                                   and safety Contracts, with executed evidence
OLD_EXECUTION_PATH_RETIRED         the retired executable path cannot re-enter new
                                   work through affected normal or fallback paths
RECOVERY_DOES_NOT_REVIVE_OLD_PATH  applicable restart, recovery, retry, replay, and
                                   migration reruns do not recreate the retired
                                   model or transfer authority improperly
```

Bind each proof to scope, revision, environment, and observation time. Validate the Change Brief's RETAIN / RETIRE / MIGRATE / TEMPORARY_BRIDGE dispositions and, for any remaining bridge, its real consumer and exit condition. Retiring an executable path is not deleting history: audits, receipts, migration records, and necessary tombstones stay readable without granting present eligibility. A stable supported public facade may remain permanently and never blocks convergence; only a temporary migration bridge owes a real consumer and an objectively verifiable exit condition. Unknown or unexecuted coverage stays unknown — it must not become zero, PASS, or fabricated execution. A remaining bridge means a bounded stage, not final retirement. Review uses the parent's existing blocker classes and legal sources; already authorized contract-preserving cleanup needs no new approval merely because it is refactoring.

## Findings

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

Every Blocker states `SOURCE`, `COUNTEREXAMPLE`, `IMPACT`, `MINIMAL_CLOSURE`. Legal sources are accepted Product Authority, accepted local governance/invariant authority, a pre-existing active machine gate, or a valid Execution Mandate.

Use `SPEC_GAP`, `FOLLOW_UP`, or `TOOLING_DEBT` for non-Blockers. A load-bearing gap still makes dependent readiness false, but must carry the protocol's concrete `spec_gap_detail` diagnosis. Reviewer preference or an unproven dependency cannot silently create a new product requirement. An unresolved safety uncertainty remains a narrow pause for fact-finding, not permission to execute. An open Blocker's named `affected_readiness` boundaries must include an explicit `NO` and no `YES`; do not stop unrelated authorized work. Inaccessible required Evidence is `REQUIRED_GATE_FAILURE`; use `FALSE_EVIDENCE` only for fabrication, material distortion, or false execution claim.

## Output

```text
SPEC_GOVERNANCE_MODE = REVIEW
REVIEW_KIND = SPEC | AFFECTED_CONTRACT | CONTROLLED_OPERATION | FINAL_HEAD
SPEC_REVIEW = ACCEPT | REVISE | NOT_APPLICABLE
REVIEW_TARGET_HEAD = <sha>
BASE_HEAD = <sha>
CURRENT_BASE_HEAD = <sha>
REVIEWER_ID = <identity>
AUTHOR_INDEPENDENCE = PASS | FAIL | NOT_REQUIRED
AUTHORITY_REVIEW = PASS | FAIL
PRIMITIVE_BOUNDARY_REVIEW = PASS | FAIL | NOT_APPLICABLE
CONTRACT_REVIEW = PASS | FAIL | NOT_APPLICABLE
ACCEPTANCE_COVERAGE_REVIEW = PASS | FAIL | NOT_APPLICABLE
MANDATE_SCOPE_REVIEW = PASS | FAIL | NOT_APPLICABLE
EVIDENCE_REVIEWABILITY = PASS | FAIL | NOT_APPLICABLE
BASE_IMPACT = NONE | BOUNDED | RELEVANT
REVIEW_SCOPE = NONE | DELTA | FULL
SCOPE_REASON = <when review or recheck is required>
IMPACT_EVIDENCE = <bound diff and dependent evidence checks>
FULL_REVIEW_BASIS = INITIAL_REVIEW | ACCEPTED_FULL_GATE | UNBOUNDED_IMPACT
                   # only for FULL
BLOCKERS = <n>
SPEC_GAPS = <n>
FOLLOW_UPS = <n>
TOOLING_DEBT = <n>
IMPLEMENTATION_ALLOWED = YES | NO | NOT_APPLICABLE
MERGE_READY = YES | NO | NOT_APPLICABLE
OPERATION_ALLOWED = YES | NO | NOT_APPLICABLE
NEXT_ACTION = CONTINUE | STOP | RE_PREFLIGHT | OWNER_DECISION
```

For a claimed rule improvement, challenge the frozen criterion and observation
mapping. Reproduce one loss that the [comparison](../../../protocol/MODEL_CODE_CONFORMANCE_V1.md#15-comparing-revisions-of-a-decision-rule)
should catch, then check the remaining positive obligations and effects.

Review is not acceptance.

Final accepted-Head recheck binds `FINAL_ACCEPTED_HEAD`, `ACCEPTANCE_ACTOR`, `ACCEPTED_AT`, `SEMANTIC_DELTA_AFTER_REVIEW`, and `FINAL_HEAD_RECHECK`. Any normative semantic delta requires a new independent review.
