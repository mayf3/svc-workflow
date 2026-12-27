# Model-Code Conformance V1

**Status: implementation guidance under the accepted model-guided development authority.**
This document defines evidence practices inside the existing PREFLIGHT, Contract,
Assurance, review, and stop rules. It adds no new approval axis, universal
mandatory tool, or automatic consumer adoption.

## 1. Purpose and claim vocabulary

A model proof establishes a property of the declared model under its premises.
It does not by itself establish that a concrete implementation follows that
model or that the premises hold in a running environment.

Keep these results separate and bind each to exact coordinates:

- `MODEL_PROVEN`: named property and model revision checked with the named toolchain,
  assumptions, axioms and excluded obligations.
- `IMPLEMENTATION_CONFORMANT`: named implementation revision conforms within
  an explicit scope and evidence method.
- `ASSUMPTIONS_VERIFIED`: required environmental premises have current,
  scope-bound evidence for the observed environment snapshot.
- `PRODUCT_ACCEPTED`: the original task/Contract passed its actual acceptance.

These are independent dimensions, not a linear status ladder. Missing,
unexecuted, partial, stale, or unavailable evidence remains `UNKNOWN`.

### Reasoning about a decision

Start with one decision that affects the promised outcome. Identify who can
observe what **before** the choice, whose interests are at stake, who keeps
authority, and which effects can be undone. Use the applicable rows together.
Skip the exercise when no decision changes.

| Question | Conditional inference | Project check |
|---|---|---|
| **Agent** — Can the tool distinguish histories requiring incompatible actions? | If every available observation agrees, a policy using them cannot always choose correctly. Additional evidence, a permitted fallback or a narrower promise may suffice. This does not establish a unique implementation. | Hold the summary fixed and flip the underlying result. After a lost response, compare no effect with one effect and a missing receipt. Count effects independently before choosing recovery. |
| **Human** — Does the record support the intended inference? | The same final answer after one or three errors cannot distinguish a two-error threshold. The distinction matters only if the next decision changes. | Name a competing explanation. State a prediction, who bears the cost and what held-out observation would disconfirm it. Measure interruptions, time and outcomes separately. Keep unobserved intent unknown. |
| **Joint** — Who owns the decision, when is it actionable, and what did they authorize? | For a pending decision reserved to a person with no prior answer, the J6 policy models a choice as ready exactly when it is their turn, materials are prepared and evidence is current. Use this equivalence only if these are jointly sufficient as well as necessary locally. Hold the item during rework. | Check ready → returned → ready again. Keep the request ID fixed while changing version, parameters, partial approval or revocation. Recheck each effect against the actual authorization at use time. |

For example, an active quiet period can block an interruption even when all
three readiness conditions hold. A project with that rule needs to represent
permission to interrupt separately. Preserve the pending decision and recheck
it when the quiet period ends.

For an **optional** clarification between two already permitted alternatives,
suppose one answer fully reveals one of two preferences. Let the nonnegative
weights sum to W > 0, G be the weighted gain over the best fixed choice before
asking, and c the cost per question in the same units. Asking strictly improves
this model's objective exactly when W × c < G. Equality gives no strict gain.
Do not use this comparison to bypass a reserved decision or infer real
preferences from synthetic weights.

**Trace one inference.** Pin the model revision, fully qualified declaration,
statement and assumptions. A short theorem name can match different modules.
Bind the actual observation and action to the implementation and environment.
Mark each load-bearing premise supported, contradicted or unknown. State why
the proposed conditions suffice within the claimed scope. Remove one at a time
and check the expected failure and recovery. A counterexample to the mapping
or to an empirical premise can leave a conditional theorem intact.

**Review the result.** When independent review applies, give the reviewer the
original decision and expected effects. Have them challenge a premise using a
different case, including one legitimate success. Check the intended combination
of changes against its actual baseline. Two isolated passes or a clean textual
application cannot establish combined behavior. Preserve the original failure,
the repaired outcome and any untested human or operational effects separately.

**Retire a mechanism only on comparable evidence.** Try with and without one
step on the same task, privileges, hard constraints and acceptance oracle.
Include tool calls, retries, missed work and user effort. Restore the step on a
violated constraint. Without a second capability level, report only the effect
of removing the step. A more capable model may eliminate a redundant lookup
when it already has the evidence. It cannot recover information absent from
every available channel.

Use an authorized local reference when available. Read its overview, reuse
guide and regression cases at one revision, then check the actual definition.
An inaccessible reference stays unverified. Keep local counterexamples with
the owning project, including the failed premise, competing explanation,
proposed narrower claim and a test that could refute it. No extra approval,
tool installation or blanket proof requirement follows from this example.

## 2. Concrete-to-abstract refinement

For critical stateful behavior, identify concrete state (C), abstract state
(A), and a relation (R(c,a)) explaining how a concrete state represents an
abstract state.

A refinement argument should state:

1. **Initial correspondence** — every in-scope concrete initial state relates
   to an allowed abstract initial state.
2. **Step simulation** — each in-scope concrete transition from (c) to (c'),
   starting with (R(c,a)), is matched by zero or more abstract transitions
   from (a) to (a'), ending with (R(c',a')).
3. **Observation mapping** — concrete events, return values and persisted
   observations map to model events and state.
4. **Boundaries** — excluded I/O, runtime, compiler, FFI, storage and external
   services are named rather than silently assumed correct.

Zero-step matching permits internal/stuttering steps; it does not prove business
progress. If the requirement needs a visible abstract action for every concrete
operation, use a stronger project-specific relation. Safety simulation does not
prove liveness, fairness, termination, or successful external effects.

Use the strongest affordable evidence and name it accurately: code-coordinate
mapping, contract tests, runtime assertions, trace comparison, stateful property
testing, bounded model checking, or a machine-checked refinement proof. Passing
a finite test suite is not a full refinement proof.

## 3. Structured traces

For asynchronous, concurrent, multi-process or recovery-sensitive mechanisms,
prefer structured JSONL events. A project schema should include at least:

```json
{
  "schema": "model-trace/v1",
  "run_id": "opaque-run-id",
  "seq": 42,
  "component": "engine-lifecycle",
  "transition_id": "T_ENGINE_DIE_STALE",
  "from": "RUNNING",
  "event": "PROCESS_DIED",
  "to": "STOPPED",
  "cause_id": "opaque-cause-id",
  "parent_seq": 41,
  "code_revision": "git-sha",
  "model_revision": "git-sha",
  "environment_id": "sanitized-profile"
}
```

Projects may add typed payloads such as guard inputs, generation IDs, request
IDs and external-effect receipts. Do not rely on wall-clock timestamps alone
for cross-thread/process causality; use sequence, parent/correlation IDs or an
explicit happens-before relation.

A trace validator should check schema, legal transitions, event identity,
version/generation attribution, causal constraints, and exact model/code
coordinates. Truncated collection, dropped events, malformed records, unknown
versions or unavailable inputs must fail or produce `UNKNOWN`, never PASS.
Retain the raw trace and a reproducible normalized projection with provenance
and hashes. A trace proves only the recorded execution path.

## 4. Model-based testing and runtime invariants

Where feasible, separate a pure transition/reducer core from I/O and UI shells.
Feed the same deterministic event sequence to the executable model oracle and
the real state core; compare observations after each step.

For risk-relevant state machines, use reproducible stateful property tests and
fault injection for normal paths, duplicate/late/reordered events, concurrency,
timeouts, cancellation, stop/restart, crash/recovery, empty/full queues,
partial persistence and unknown external-effect outcomes. Record seed, event
sequence, environment and exact code/model revisions. Minimize and preserve
failing traces as regression inputs.

Runtime invariant checks should identify the invariant, state, triggering event,
transition ID and causal context. The owning product decides whether a violation
blocks, isolates, degrades or hands off; silent success is not an acceptable
substitute for an explicit failure state.

## 5. Environmental assumptions and probes

For each load-bearing environmental assumption, record:

| Field | Required meaning |
|---|---|
| Assumption ID | Stable identifier, e.g. `ASM-NET-001` |
| Proposition | Exact condition the model relies on |
| Owner/boundary | Application, OS, network, database, external service or operator |
| Probe | Executable check, external guarantee or human observation |
| Timing | Startup, before use, periodic, during operation or recovery |
| Validity | Snapshot, version, timestamp, lease or expiry |
| Failure behavior | Block, degrade, isolate, retry or human handoff |
| Evidence | Actual result, environment, revision, time and provenance |
| Blind spots | What the probe cannot detect and its own trust boundary |

A sound positive probe has an explicit obligation:

`probe(e) = PASS -> assumption(e)`

This conclusion applies only to the observed environment snapshot (e).
Startup success does not establish that a mutable condition remains true later.
Recheck before use or during operation, or use a lease/monitor with explicit
expiry and failure semantics. Timeout, stale data, unavailable probe, version
mismatch or permission failure is not PASS.

The probe implementation, execution identity, endpoint, credentials path,
measurement coverage and collector are themselves part of the trusted boundary.
A probe result is evidence, not an axiom that reality will remain unchanged.

## 6. Agent change separation and negative controls

When a change touches a critical model/property:

- A business implementation repair must not silently weaken the model,
  invariant, test oracle or counterexample to obtain green results.
- A model or assumption change records before/after semantics, rationale,
  affected theorems, mappings, consumers and invalidated evidence; route
  requirement/Contract meaning changes through existing authority rules.
- A validator, oracle, probe or evidence-adapter change is itself a verification
  mechanism change. Add negative controls for illegal transitions, fabricated
  coordinates, truncated traces, stale snapshots and UNKNOWN probe outcomes.
- Separate authoring from independent semantic review for load-bearing claims.
  If the same Agent changes implementation and verifier, require an independent
  review or independently controlled negative/positive tests.
- Classify failures as requirement gap, model defect, unmet assumption,
  implementation drift, verifier defect or insufficient evidence. Keep an
  unresolved cause UNKNOWN.

This is proportional: it does not require multiple Agents for every low-risk
change. It requires that the party changing the object under test cannot silently
change the acceptance oracle and declare itself correct.

## 7. Evidence invalidation

Bind conformance evidence to model/property revision, theorem/toolchain/axiom
audit, implementation commit and dependencies, trace/test input and seed,
environment snapshot, verifier revision, probe time/validity, and original
acceptance coordinates.

Changes to any load-bearing coordinate trigger an affected-scope impact check.
Invalidate and rerun dependent evidence; reuse unaffected evidence only with an
explicit bounded rationale. A historical PASS never transfers automatically to
a new code, model, verifier or environment revision.

## 8. Proportional adoption

- Pure/stateless low-risk logic may use ordinary unit/contract tests.
- Critical lifecycle, authorization, concurrency, persistence, retry/recovery
  and external-effect mechanisms should use an explicit model and the strongest
  practical combination of trace, property testing, probes and proof.
- A small stable pure kernel may justify verified extraction; its host/FFI/I/O
  boundary remains explicit.
- Empirical goals such as usability, visual quality, naturalness and learning
  outcomes require their own real evaluation.

Use the existing Change Brief, Review Record and Conformance Record. Do not
create a parallel approval workflow or block unrelated authorized work with
optional formalization. The project's accepted Contracts and proof gates remain
the authority for what is mandatory.


### When a claim depends on a delivered artifact

For a guarantee about compiled, packaged or installed behavior, identify
the exact step the evidence covers. Reuse the existing conformance record.

| Question | Evidence to inspect where material |
|---|---|
| What does the theorem guarantee? | Exact proposition, admitted inputs, numeric semantics, axioms and mapping to the original Contract |
| Which source implements it? | Source and adapter revisions, observable effects, proof of refinement or the actual limits of a check or test |
| Which artifact did that build produce? | Inputs, dependency and toolchain versions, flags, build receipt and output digest. Record any trusted translation step or separate proof of semantic preservation. |
| What ran? | Actual loader or interpreter, arguments, installed artifact identity and relevant permissions, runtime snapshot, observed results and blind spots |

For each relevant connection, keep the method (proof, check, test or
assumption) separate from the outcome and its validity. Missing observations
stay UNKNOWN. A passing test cannot discharge an unverified assumption.
Re-evaluate dependent evidence when a flag, dependency, artifact, loader or
environment changes. For example, a script can retain identical bytes and
pass an interpreter test after losing direct execution permission. Exercise
the promised entrypoint and challenge the check with a mismatched artifact.
Do not infer product acceptance from any one of these links.

## 9. Reference toolchain (select by assurance need)

This protocol defines evidence obligations, not a universal mandated toolchain.
The owning repository selects tools proportional to the behavior and risk.
Pin exact tool versions, configuration, adapter revision and CI environment.

| Need | Practical reference | Scope and limitation |
|---|---|---|
| State-machine specification and simulation | Quint; existing TLA+ models may remain TLA+ | Explicit states, actions, invariants and scenarios; model quality still needs requirement review |
| Finite state exploration | TLC | Exhaustive only within the declared finite model/parameter scope |
| Symbolic/bounded exploration | Apalache | Record bound, parameters and solver; bounded results are not unbounded proofs |
| Structural satisfiability/counterexamples | Alloy 6 | Record finite scope; does not establish production code conformance |
| Mathematical theorem proof | Lean 4 | Bind theorem to exact model/property and audit transitive axioms/toolchain |
| Model-to-code replay | Quint Connect for Rust; project-owned adapters for other languages | Do not claim official Dart/Kotlin support unless an adapter is actually maintained and tested |
| Stateful property testing | Hypothesis (Python), Kotest (Kotlin), proptest (Rust), fast-check (TypeScript); Dart package:test plus a project harness, with third-party stateful libraries evaluated before adoption | Record seed, replayable command sequence and shrink result; finite testing is not a general proof |
| Runtime causal correlation | OpenTelemetry TraceId/SpanId/parent/links plus a correctness-event schema | OpenTelemetry correlates spans but sampling, drops and export gaps mean it does not prove trace completeness |
| Evidence graph | Generated JSON/JSON Schema and deterministic checker | Derived index only; never a manually maintained second source of truth |

A tool reference is not a required dependency. A project may use another tool when it supplies equivalent, reviewable evidence. In particular, Quint Connect's documented integration is Rust-oriented; other language support is a consumer-owned adapter obligation.

## 10. Recommended CI sequence and typed outcomes

For a critical stateful slice, a practical pipeline is:

1. **Freeze coordinates** — exact Spec, model, theorem, implementation, mapping, verifier, toolchain and environment revisions.
2. **Check traceability** — duplicate IDs, dangling links, required REQ→MODEL/ACC coverage and MODEL/PROP→THM/MAP coverage.
3. **Check model sanity** — non-empty initial state, satisfiable constraints, required success-path witnesses, required positive and negative scenarios.
4. **Explore the model** — TLC exhaustive finite scope or Apalache bounded/inductiveness checks; preserve bounds and counterexamples.
5. **Check Lean proofs** — clean build, theorem/property binding, toolchain pin, transitive axiom audit and approved trust base.
6. **Run implementation adapters** — model-generated commands/traces against the real state core; record PBT seeds and minimized counterexamples.
7. **Validate runtime traces** — transition legality, exact revisions, causal constraints and explicit completeness/watermark status.
8. **Check environment assumptions** — probe freshness, scope hash, failure behavior and UNKNOWN handling.
9. **Run independent negative controls** — illegal transition must be rejected; missing event must be INCOMPLETE/UNKNOWN; stale coordinates must be STALE; expired assumption must withdraw the dependent guarantee.
10. **Run original acceptance** — execute the original Spec/Contract acceptance in its target environment.

Use typed results such as:

```text
MODEL_PROVEN
MODEL_CHECKED_EXHAUSTIVE_WITHIN_SCOPE
MODEL_CHECKED_BOUNDED
PROGRAM_VERIFIED
TRACE_CONFORMANT
TRACE_INCOMPLETE
TRACE_DRIFTED
TESTED
SIMULATED
ASSUMPTIONS_VALID
UNKNOWN
STALE
ACCEPTED
```

These are claim types, not an automatic promotion ladder. For example, `TRACE_CONFORMANT` cannot be promoted to `PROGRAM_VERIFIED`, and neither implies `ACCEPTED`.

## 11. Machine-readable evidence coordinates

Where the assurance claim warrants it, the Conformance Record should bind the following coordinates (reuse existing project IDs and receipts; do not require empty fields for unrelated routine work):

```text
SPEC_REVISION = <authority/spec revision>
MODEL_REVISION = <exact model source revision>
MODEL_CHECKER_AND_VERSION = <tool/version or NOT_APPLICABLE>
MODEL_CHECK_SCOPE = <finite scope/bound/inductive claim>
LEAN_TOOLCHAIN = <exact version or NOT_APPLICABLE>
LEAN_AXIOM_AUDIT = <receipt/hash or NOT_APPLICABLE>
IMPLEMENTATION_REVISION = <commit>
MAPPING_REVISION = <adapter/map commit>
PBT_FRAMEWORK_AND_VERSION = <tool/version or NOT_APPLICABLE>
PBT_SEED_AND_REPLAY = <seed/path/corpus or NOT_APPLICABLE>
TRACE_SCHEMA_REVISION = <schema revision>
TRACE_VALIDATOR_REVISION = <verifier commit>
TRACE_COMPLETENESS_RECEIPT = <close/watermark/sequence receipt>
ASSUMPTION_PROBE_REVISION = <probe commit>
ENVIRONMENT_SNAPSHOT_AND_TTL = <scope hash/time/expiry>
VERIFIER_NEGATIVE_CONTROL_RECEIPT = <run/artifact>
EVIDENCE_GRAPH_HASH = <generated graph hash or NOT_APPLICABLE>
ORIGINAL_ACCEPTANCE_RECEIPT = <original ACC evidence>
```

A missing or inapplicable item must be stated explicitly. Do not fabricate a PASS for unavailable tools or unexecuted stages. The graph, manifest and receipts are derived evidence; the accepted Spec and project model remain their respective semantic authorities.

For a detailed tool selection and adapter implementation reference, consumers may pin an exact revision of the shared [Model Engineering Toolchain guide](https://github.com/mayf3/primitives/blob/63d9854bf35aa14522461f1725cdc357973d73a5/MODEL_ENGINEERING_TOOLCHAIN.md). The guide is supplemental engineering material, not Product Authority or a permission source.


## 12. Bind premise evidence to the tested and used subject

Use this section when an existing assurance claim depends on an artifact,
input, process or mutable environment. It makes the preceding binding and
invalidation guidance concrete; it does not create a new product gate.

### Subject identity and observation

Record the proposition, the actual object observed, and the action that intends
to rely on the observation in the existing conformance record. For an artifact,
use the final artifact digest or an equivalent immutable content identity;
a source commit alone does not identify every build produced from that commit.
For a runtime premise, include the environment scope and relevant process,
session or generation identity. Reuse existing project identifiers.

Check the connection between the declared subject and the probe's actual inputs
or endpoint. A receipt whose context says "artifact A" while the probe reads
artifact B does not support a premise about A, even if the command exits zero
and B's own digest is correct. Bind input roles and observed identities to the
intended subject, then compare that binding with the object admitted or used.
A missing binding leaves this identity claim UNKNOWN; a demonstrated mismatch
rejects reuse of that evidence. Neither result establishes that the premise
itself is false for the intended subject.

A mechanical binding check establishes only the declared and checked relation.
It does not establish that the collector is honest, that an arbitrary program
actually consumed the input, that dynamic dependencies are complete, or that
the probe's observation implies the whole premise. State those boundaries and
retain the real observation and its provenance. A signed build attestation can
support origin and subject identity; it does not establish worker initialization,
future availability or original product acceptance.

### Use-time validity and dependent behavior

At the point that evidence is used, compare the current subject and relevant
environment/instance coordinates, observation time and validity conditions.
A TTL is an upper limit on reuse, not evidence that a mutable premise remained
true. Known revocation, restart/generation change, configuration or artifact
change, or loss of required observation invalidates the affected claim even
before the TTL expires. Recheck, enforce a suitable lease/immutable boundary,
or use the owning product's declared failure behavior. Record which mechanism
covers the interval between observation and use; an earlier PASS alone does not.

When the existing Contract requires the premise for an action, missing, stale,
unknown or mismatched evidence cannot satisfy that action's requirement. Keep
the reason visible and apply its existing block/degrade/isolate/handoff rule.
An authorized action that does not depend on the disputed premise may continue
under its own Contracts, without claiming that premise established. No blanket
release ban, automatic retry, new approval stage or cross-project rollout follows.

### Targeted controls and assurance record

For an affected probe or evidence adapter, include a valid positive control and
relevant negative controls: A declared but B observed; A tested but B used;
a new process generation using an old receipt; known revocation inside a TTL;
and unavailable or incomplete evidence. Keep each control's executed result and
coverage separate from the production premise. Fault injection challenges known
failure modes and can expose omitted assumptions; it does not prove completeness.

The existing Evidence relation can carry the small assurance argument: named
claim, required premises, why these observations support it, applicable scope,
known counterevidence and remaining uncertainty. A generated graph may index
these relationships and compute affected evidence. Its structural success does
not decide semantic sufficiency or authorize product acceptance.

## 13. Admission of reusable verification evidence

For a claim backed by the primitives verification profile, the producer publishes
the wire format at `mayf3/primitives:assurance/verification-evidence-v1.schema.json`.
The consumer binds the producer commit, the independently reviewed requirement
and the claim ID. The verifier job builds that revision from trusted sources,
compiles the declared theorem against the frozen full claim type and audits its
transitive axioms. Obtain the artifact digest from that trusted job or an
independent rebuild. A digest supplied by the candidate alongside its own JSON
does not authenticate the execution.

The optional consumer CLI applies governance admission policy to those exact
bytes. For a product claim that requires a model proof, pass its independently
selected claim ID. For a separately maintained local model, pass its distinct
trusted repository identity with `--producer` (for example `local/hr-self-healing`).
Omit the proof option when admitting test evidence alone.

```sh
python3 .agents/tools/validate_verification_evidence.py receipt.json \
  --revision "$EXPECTED_PRIMITIVES_COMMIT" \
  --receipt-sha256 "$TRUSTED_RECEIPT_SHA256" \
  --require-model-proof "$FROZEN_CLAIM_ID"
```

A check records its subject outcome, the fixture's expected outcome, and the
verifier gate verdict separately. Expected rejections and zero-premise-hit
controls can demonstrate that the checker detects a bad case. For ordinary
sampling, record a positive eligible case count before reporting a bounded
clear result. Zero hits leave premise satisfiability unresolved. Scoped finite
enumeration, random search and model/implementation differential agreement
support their respective bounds. Only a kernel proof bound to the complete
frozen claim and passing the declared axiom policy supports `MODEL_PROVEN`.
The full theorem type includes quantifiers, assumptions and polarity.
Acceptance of an early-reply counterexample therefore cannot establish
universal successful resumption. Operation and original product acceptance
retain their existing independent evidence requirements.

For an asynchronous or live claim, record the legal initial state and steps of
each finite witness, identify the observed effects and any unavailable reads,
and state the timing/fairness assumptions. Distinguish budget descent on legal
steps from availability of an actual successor in each reachable nonterminal
state. An infinite-run claim may need a parametric witness or a justified
lifting of a finite abstract loop. Record the tested scheduling and fault
model with the evidence.

## 14. Aggregate conformance pilot

A consumer may assemble claim-level observations into the governance
`conformance-receipt.schema.json` format. This aggregate references the
producer evidence from section 13. It can combine model and scoped
implementation observations about the same subject. A conformance result
covers the listed claims, coordinates and tested effects. A product
acceptance depends on the original independent acceptance record.

The aggregate identifies positive claims and negative controls separately.
For a `MODEL_PROVEN` row, `claim_id` refers to the same kernel claim ID in
the section 13 receipt. The aggregate must reproduce the admitted theorem
symbol and transitive axiom set. Review and freeze the meaning of that
claim ID independently. Put the exact frozen UTF-8 statement in
`proposition_binding.expected_claim`; its SHA-256 must match the admitted
producer evidence and the use-time expected claim digest. The checker obtains the lower-level receipt bytes,
producer identity and expected digest from the caller. Its expected model
revision pins both the model and the provenance of its proof. The
`proposition_binding` description alone has no admission authority.

An `IMPLEMENTATION_CONFORMANT` or per-claim `VERIFIED` row in this pilot
requires a differential match, at least one eligible case and comparison
of critical side effects. For example, compare emitted human notifications
and the consumed reply ID alongside the final workflow state. The independently
run implementation adapter supplies a lower-level `DIFFERENTIAL_TEST`
receipt, bound by producer identity, commit and SHA-256. Its details identify
`adapterKind: IMPLEMENTATION`, `adapterId`, `scope`, `witnessKind`,
`modelRevision`, `implementationRevision`, `mappingRevision`, `claimSha256`,
the actual `samplesTried` and `premiseSatisfied`, and the ordered projection
`criticalEffects` with `criticalEffectsMatched`. The upper claim's `scope`,
effect list, tool identity and coordinates must agree. A fixture/absent
adapter can be recorded as UNKNOWN. The aggregate never launches an adapter.
The digest comes from independently running the named implementation adapter
in the declared environment. Finite evidence supports only this recorded scope. An expected
counterexample or an unexercised guard in a deliberately negative fixture
can satisfy that fixture. It contributes zero verified positive claims.

Developers may inspect the structure and effective verdict without using the
record as a gate. At a decision boundary, select the expected positive claim
IDs and artifact digests independently (e.g. from protected CI outputs and
the reviewed acceptance plan). Exact revision coordinates apply to the model,
implementation, mapping, verifier and Spec. For Git model/implementation
revisions supply full commit IDs.

```sh
python3 .agents/tools/validate_conformance_record.py \
  --receipt conformance.json --receipt-sha256 "$TRUSTED_CONFORMANCE_SHA256" \
  --expected-model-rev "$MODEL_COMMIT" --expected-impl-rev "$IMPL_COMMIT" \
  --expected-mapping-rev "$MAPPING_REV" --expected-verifier-rev "$VERIFIER_REV" \
  --expected-spec-rev "$SPEC_REV" --kernel-producer "$MODEL_PRODUCER" \
  --kernel-receipt verification.json --kernel-sha256 "$TRUSTED_VERIFICATION_SHA256" \
  --adapter-producer "$ADAPTER_PRODUCER" --adapter-revision "$ADAPTER_COMMIT" \
  --adapter-receipt comparison.json --adapter-sha256 "$TRUSTED_COMPARISON_SHA256" \
  --require-model-proof "$MODEL_CLAIM" --claim-sha256 "$MODEL_CLAIM=$FROZEN_MODEL_SHA256" \
  --require-differential "$ADAPTER_CLAIM" --claim-sha256 "$ADAPTER_CLAIM=$FROZEN_ADAPTER_SHA256" \
  --require-verified
```

For a model-only decision omit the adapter arguments and differential claim.
A decision requiring both may use the same claim ID for one model row and one
implementation row, each bound to the identical frozen statement. Pass that ID
to both typed requirements and supply its claim digest once. The aggregate
counts the two positive evidence obligations; repeating an evidence class is
invalid. Distinct requirements retain their own IDs.

For a finite comparison, state the finite domain and corpus even when every
case in that domain was explored. For an infinite-run certificate record the
quantification, execution witness and environmental assumptions. The aggregate
validates conformance evidence and cannot authorize rollout.

## 15. Comparing revisions of a decision rule

Use this optional method inside the existing change and review records when
claiming a rule got better. The existing authority decides what counts as a
success, a forbidden effect, an acceptable cost and an operational exit.

1. Before observing the proposed outcomes, freeze the authority revision,
   baseline, candidate, observation adapter, input universe, independent
   labels, ordered effects and budgets. Keep previously found counterexamples.
   Include boundary inputs, a working positive and a prohibited control.
   Record why the adapter distinguishes cases needing opposite decisions.
   An observation collision calls for a richer observation or abstention.
2. Run both on identical inputs in isolation. Choose the same entry point for
   a revision comparison. Record alternative strategies explicitly. Include
   context, schedule and seed in each input digest. Record attempts, ordered
   effects and readback even on errors. Missing decisions are unknown. A
   decision to withhold admission on missing evidence can itself be observed.
3. Apply the comparison below. Investigate any failure, unserved positive,
   changed effect or budget regression. Keep the failing input as a regression
   case. For liveness include wait, interruption, retry and takeover steps,
   terminal outcomes and acknowledged transfer. Supply progress assumptions,
   rank and a bound or a counterexample. A safe stop need not fulfill the task.
4. Re-run the old and new versions when changing cases, authority, observation
   semantics, or cost units. Preserve both reports and explain the change of
   contract separately. Never chain an improvement through a changed scope.
   If the evaluator changes, use a separately pinned model and reviewer,
   check the old counterexamples and try a deliberate evaluator mutation.
   Changing a candidate and its own reference in lockstep gives no independent
   evidence. Follow the existing review and adoption path before operational use.

### Fixed decision criterion

Inside the frozen scope let P, N, U partition inputs into pass, block and
preserve. Write A and B for the sets allowed by baseline and candidate.
Require N nonempty, B meeting P, B disjoint from N, A ∩ P ⊆ B and
A ∩ U = B ∩ U. A violation is `rejected`. Otherwise the decision result is
`strict` if (B ∖ A) ∩ P or (A ∖ B) ∩ N is nonempty, and `equivalent` otherwise.
This order preserves repaired cases through later admissible steps under the
same contract. Denying everything fails. One gain cannot offset a regression.

`decision_obligations_met` additionally requires P ⊆ B. `contract_met` also
requires the declared candidate effects in order with multiplicity, unchanged
preserve effects and all specified cost caps. Without a cap a measured delta
is descriptive. Unmeasured costs have no efficiency verdict. An improvement
only in effects stays separate from decision improvement. An existing failure
can survive a strict improvement. Report `unserved` in both cases.

### Portable comparison

The JSON files use UTF-8 and unique keys. Their SHA-256 digests cover exact
bytes. Get expected digests through a trusted review or capture channel.

- Plan `rule-comparison/v1` uses `schema`, `subject`, `authority` (reference to
  the frozen criterion), `baseline`, `candidate`, `adapter` (three full Git
  revisions), `cost_unit` (identifier or null) and nonempty `cases`. Each case
  has `id`, unique `input_sha256`, `obligation` (`pass`, `block` or `preserve`),
  `effects` (ordered identifiers) and `max_cost` (nonnegative integer or null).
  When varying entry points add `variants` with `baseline` and `candidate` IDs.
- Each `rule-observation/v1` has `schema`, `side` (`baseline` or `candidate`),
  `plan_sha256`, `revision`, `adapter`, optional matching `variant` if declared
  and `cases` with `id`, `input_sha256`, Boolean `allow`, `effects` and `cost`
  (nonnegative integer in the named unit, null when unmeasured). Use stable
  identifiers composed of ASCII letters, digits and `_ . : / -`.
- Require exact coverage. A deterministic replay of the same revision and
  entry must agree on decisions and effects. Different variants compare
  strategies. They cannot establish that a new revision shipped.

```sh
python3 .agents/tools/compare_rule_evolution.py --require-strict \
  --plan plan.json --plan-sha256 "$PLAN_SHA256" \
  --baseline baseline.json --baseline-sha256 "$BASELINE_SHA256" \
  --candidate candidate.json --candidate-sha256 "$CANDIDATE_SHA256"
```

Exit 0 requires the finite contract and, with `--require-strict`, a strict
decision gain. Use `--require-revision-gain` to further require distinct commits
at the same declared entry. Entry IDs are external assumptions. Exit 1 records
unmet requirements. Exit 2 indicates missing
or invalid evidence or usage. Preserve product acceptance separately.
The comparator checks structure and bindings. It cannot authenticate labels,
prove the runs took place, infer unrecorded effects or extrapolate beyond
these inputs. Transfer to a larger domain needs proof that the mapping
preserves labels and decisions, covers that domain and introduces no
fictitious witnesses. Replay and independent readback support that review.
