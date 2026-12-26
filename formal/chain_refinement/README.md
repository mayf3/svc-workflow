# Svc command and event trace refinement

[SvcRefinement.lean](SvcRefinement.lean) checks the Svc projection of one
completed lane in the isolated two-instance experiment. Its input is a parsed
JSON value. It emits a verdict only and never sends requests or mutates
workflow state. A caller can import the module and apply `Chain.Svc.check`
directly to a lane. Use the same parser and module for capture and replay.

## Decision and scope

The existing [decision handoff](../../docs/specs/SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1.md)
(CTR-ADH-001 through 005 and 007) and
[execution control](../../docs/specs/SVC_WORKFLOW_EXECUTION_CONTROL_V3.md)
(CTR-SWEC-010) contracts govern the facts. The
[chain program](../../docs/specs/SVC_WORKFLOW_ASSISTANCE_CHAIN_CONFORMANCE_V1.md)
supplies acceptance criteria, specifically CTR-SVC-001, 004, 006 and 007.
This work reuses those decisions. The experiment makes no changes to the
product contract, public API, Rust service, storage or authorization.

The profile fixes a fresh `personal_content_v1` instance, ordinary assignee
ingress, a managed question at revision one, a verified choice, explicit
resolution and four forward submissions. The assignee is the current domain
Owner. A different author creates the instance and performs the approval.
The profile excludes revision changes, policy ingress, cancellations, declines,
return edges and additional visits. Failure means that this particular witness
is insufficient. Other histories can be valid under their own contracts.

## Evidence to supply

Use a trusted, lossless export with unique JSON object keys. The lane includes
`instance`, `local`, `question`, `auth`, `humanReader`, `sessionHuman`, `winner`,
`verified`, `link`, `resolutionRow`, `m5`, `fences`, `wec`, `events` and
`submissions`. [cases.py](cases.py) constructs self-contained synthetic inputs.
The fields are internal observations. No additions to the closed partner
messages are required.

Order the full SQL event stream by instance-local sequence. Join each event to
the completed receipt on its original command and actor, and to the instance
on its ID. Preserve domain, instance, creator, both principal columns, source
and target visits, submission, event ID and type, command ID and type,
previous version, new version (as `version`), sequence, receipt status and
HTTP status. Preserve SQL nulls. Missing fields and invalid identifier types
fail the decoder. The verification receipt records the content hashes of the
model, verifier, synthetic controls, relevant migration and writer sources.

Capture three independent columns from each event `e` with this SQL projection.

```sql
e.transition_effect::text AS transition_effect,
e.event_data->>'transition_key' AS transition_key,
e.event_data->>'transition_effect' AS reported_effect
```

The creation, request, escalation and resolution have SQL NULL in all three
positions. Every submission must have `ADVANCE` in both effect positions
and the exact committed key of that step. The last edge into the success
terminal is also an advance under the
[current architecture](../../docs/architecture/SVC_WORKFLOW_ARCHITECTURE_V0_4_12.md).
Returning for edits and terminating on escalation are distinct paths.
Original exports lacking these columns can only be replayed with their
original checker. Do not reconstruct missing values from submission labels.

## What is proved

The abstract trace starts at version zero. Each frame specifies the transition,
role, visit and required source anchors. The third frame uses the original
escalation ID. The fourth uses the linked resolution command and event.
The typed `Eligible` relation joins the original answer, confirmation, winner,
verified answer, receipt, resolution and two authority observations. The
executable cursor consumes one matching event per frame and remembers both
sets of used IDs.

- `simulate` proves that every successful prefix, even from an arbitrary
  replay cursor, matches an abstract trace prefix. It advances the version by
  its exact length. Event and command IDs are distinct and disjoint from the
  incoming history. `replayAppend` and `failedPrefix` cover splitting a trace
  and absorbing a failed prefix.
- `Trace.contiguous` and `Trace.ordered` give a domain and instance invariant,
  contiguous versions and strict causal order. `binding`, `escalationAnchor`
  and `resolutionAnchor` recover the original winning answer and linked
  coordinates. `sameEpoch` requires monotone reads from one authoritative
  database, with revocations reflected in its epoch.
- `Trace.edges` proves equality of the observed edge sequence and the
  edge projection of all reference frames. `forwardOnly` specializes this
  to the exact sequence of four absent edges followed by `outline_ready`,
  `candidate_ready`, `approved_for_publish` and `content_completed`, each
  advancing in both the SQL column and the event body.
- `check_sound` gives `Certified lane` for each accepted input. The converse
  `check_complete` uses `realize` to replay any decoded complete witness.
  This equivalence is relative to the declared input projection.

The trusted boundary includes the original SQL read and its completeness,
database transaction isolation, absence of rollback, authentication, proof
verification, canonical answer digest computation and timestamp validity.
The decoder compares the reported UTC fractions to nanosecond precision and
joins supplied identities. It does not authenticate the producer. A trace
whose entire export has been consistently falsified cannot be ruled out by
replaying that export. Proving the trace checker leaves the Rust producer,
PostgreSQL execution and physical side effects as separate obligations.
No implication about business acceptance or eventual human response follows
from this component alone.

## Reproduce

Run from the Svc root with Python 3.10 or later and Lean 4.19.0 on PATH.

```sh
python3 -IB formal/chain_refinement/verify.py --lean lean
```

Use `--out <private-directory>` to retain a JSON receipt. The script imports
the existing compiled-environment audit helpers in
[owner_followup/verify.py](../owner_followup/verify.py), builds a fresh module,
checks the exact 21 named theorems and transitive axiom dependencies, then
executes the same compiled entry point on two generated positives and 452
negative controls. These include omitted and reordered events, foreign lanes,
reused IDs, incompatible commands, mismatched actors, early receipts,
inconsistent resolution links, eligibility changes, disagreeing effects,
and internally consistent return or termination edges. The Lean module also
supports 4.36.0 for the combined experiment. CI retains its pinned 4.19.0
toolchain and original proof steps.
