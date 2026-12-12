"""Pure classifications for one authorization-checked host observation.

Never execute an operation, consume a generation, sign approval, publish
data or replace a native check. Only the admitted host may use these results
and it must re-check identity, rights, current state and audit at the boundary.
"""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import dataclass, fields, replace
from enum import StrEnum
from itertools import pairwise

from . import evidence as e
from .evidence import Context, Proof, Source


def _unique(values: tuple) -> bool:
    return len(values) == len(set(values))


def _facts(ctx: Context, root: str, source: Source, cls: type, proofs: tuple) -> tuple:
    return tuple(ctx.read(p, source, root, cls) for p in proofs)


# OC-003. A positive result is for native re-evaluation only.
@dataclass(frozen=True)
class Assistance:
    open: bool | None = None
    owner_actions: tuple[e.Action, ...] = ()
    intake: bool | None = None
    resume: bool = False
    termination: e.End = e.End.UNKNOWN


def _join(key: e.CaseKey, command: str, actor: str, receipt: e.Receipt,
          event: e.Event, kind: e.Command, event_kind: e.EventKind,
          status: e.CaseStatus) -> bool:
    return (receipt.success and receipt.kind is kind and event.kind is event_kind
            and receipt.command == command == event.command
            and receipt.case == key == event.case
            and event.source_visit == key.visit == event.target_visit
            and receipt.actor == actor == event.actor and event.status is status
            and event.sequence == event.version)


def _resolution(case: e.Case, attempt: e.Attempt) -> bool:
    r = case.resolution
    if not (r and r.authorized_owner_at_resolution and r.unique_join
            and r.earliest_current_marker and r.request_command != r.resolve_command
            and r.requested.event != r.resolved.event and not r.resolve.synthetic_policy
            and _join(case.key, r.request_command, r.requester, r.request, r.requested,
                      e.Command.REQUEST, e.EventKind.REQUEST, e.CaseStatus.OWNER_PENDING)
            and _join(case.key, r.resolve_command, r.resolver, r.resolve, r.resolved,
                      e.Command.RESOLVE, e.EventKind.RESOLVE, e.CaseStatus.RESOLVED)
            and attempt.baseline < r.requested.sequence < r.resolved.sequence <= case.version):
        return False
    if r.policy is None:
        return not r.request.synthetic_policy and r.requester == case.assignee
    policy, system = r.policy, r.policy.system
    return (system.success and system.kind is e.Command.POLICY and system.case == case.key
            and system.command not in (r.request_command, r.resolve_command)
            and system.actor == r.requester and not system.synthetic_policy
            and r.request.synthetic_policy and policy.persisted_source
            and r.request.idempotency == e.ref("policy-req", system.command)
            and policy.last_attempt == attempt.attempt and policy.activation == case.activation)


def _case_binding(case: e.Case) -> bool:
    """Validate the Owner workflow relation separately from the ADH birth cohort."""
    return (case.linked is not None and case.linked == (case.binding is not None)
            and (not case.linked_acceptance or case.linked)
            and case.managed is not None and case.managed == (case.policy_digest is not None)
            and case.managed == case.review_effect and (not case.managed or case.linked))


def _remedies(ctx: Context, case: e.Case) -> tuple[e.Action, ...]:
    if (not case.active or ctx.scope.principal != case.owner or not _unique(case.actions)
            or case.resolution is not None or not _case_binding(case)):
        return ()
    actions = []
    # Managed REVIEW requires an exact binding for either path. Only resolve
    # also requires child acceptance. Insufficient acceptance may need escalation.
    if e.Action.RESOLVE in case.actions and (not case.linked or case.linked_acceptance):
        actions.append(e.Action.RESOLVE)
    if (e.Action.ESCALATE in case.actions and case.status is e.CaseStatus.OWNER_PENDING
            and (case.birth is e.Birth.LEGACY
                 or (case.birth is e.Birth.MANAGED and case.escalation_guard))):
        actions.append(e.Action.ESCALATE)
    return tuple(actions)


def assistance(ctx: Context, root: str, key: e.CaseKey, case: Proof | None, *,
               intake: Proof | None = None, attempt: e.Attempt | None = None,
               execution: Proof | None = None, ending: Proof | None = None,
               alternate: Proof | None = None, generation: int | None = None) -> Assistance:
    current = ctx.read(case, Source.WORKFLOW, root, e.Case)
    if current is None or current.key != key:
        return Assistance()
    received = ctx.read(intake, Source.INTAKE, root, e.Intake)
    actual = None
    if (received and received.key == key and current.managed and current.linked
            and received.binding == current.binding
            and received.policy_digest == current.policy_digest
            and received.instance != key.instance):
        actual = received.materialized
    opened = current.status in (e.CaseStatus.OWNER_PENDING, e.CaseStatus.HUMAN_REQUIRED)
    actions = _remedies(ctx, current) if opened else ()
    end = ctx.read(ending, Source.TERMINATION, root, e.Termination)
    state = e.End.UNKNOWN
    if (end and attempt is not None and end.attempt == attempt and attempt.instance == key.instance
            and attempt.visit == key.visit):
        state = end.state
        if end.state is e.End.SETTLED and end.receipt is None:
            state = e.End.UNKNOWN
        if (state is e.End.SETTLED and alternate is not None
                and ctx.read(alternate, Source.ALTERNATE, root, e.Termination) != end):
            state = e.End.UNKNOWN
    run = ctx.read(execution, Source.EXECUTION, root, e.Execution)
    resume = bool(
        current.status is e.CaseStatus.RESOLVED and current.active
        and state is e.End.SETTLED and attempt is not None
        and current.activation == attempt.activation and current.assignee == attempt.executor
        and not current.actions and _case_binding(current)
        and (not current.linked or current.linked_acceptance)
        and run and run.latest == attempt and run.case == key and run.current_version == current.version
        and run.delivered and run.needs_review and run.run_ended_no_submission
        and run.baseline_at_plan and run.no_blockers and run.authorized_executor
        and run.unconsumed and type(generation) is int and generation > 0
        and run.generation == generation and _resolution(current, attempt))
    return Assistance(opened, actions, actual, resume, state)


# OC-004. A set of business bindings cannot be replaced with a set of hashes.
@dataclass(frozen=True)
class Materials:
    ok: bool
    received: int
    verified_manifests: int


def _received(delivery: e.Delivery | None, need: e.Material) -> bool:
    return bool(delivery and delivery.material == need
                and delivery.receiver == need.receiver and delivery.point == need.point
                and delivery.protocol is need.protocol and delivery.adapter == need.adapter
                and delivery.length == need.length and delivery.sha256 == need.sha256
                and delivery.authorized and delivery.refetched and delivery.consumed)


def _manifest(read: e.ManifestRead | None, expected: e.Manifest) -> bool:
    return bool(read and read.manifest == expected and read.fetched and read.binding_verified)


def materials(ctx: Context, root: str, required: tuple[e.Material, ...],
              receipts: tuple[Proof, ...], manifests: tuple[e.Manifest, ...] = (),
              reads: tuple[Proof, ...] = ()) -> Materials:
    deliveries = _facts(ctx, root, Source.RECEIVER, e.Delivery, receipts)
    observed = _facts(ctx, root, Source.MANIFEST, e.ManifestRead, reads)
    received = sum(sum(_received(d, need) for d in deliveries) == 1 for need in required)
    verified = sum(sum(_manifest(m, target) for m in observed) == 1 for target in manifests)
    ok = (_unique(required) and _unique(manifests)
          and received == len(required) == len(receipts)
          and verified == len(manifests) == len(reads))
    return Materials(ok, received, verified)


def _released(attempt: e.Attempt, records: tuple[e.Release | None, ...]) -> bool:
    hits = [r for r in records if r and r.attempt == attempt]
    if len(hits) != 1:
        return False
    record = hits[0]
    return bool(record.complete and record.consumers and _unique(record.consumers)
                and _unique(record.released) and set(record.consumers) == set(record.released)
                and len(record.receipts) == len(record.released) and _unique(record.receipts))


def _preserved(ctx: Context, root: str, after: e.Reader, required: set[e.Attempt],
               transferred: tuple[Proof, ...], expected: e.Restart | None, risk: bool) -> bool:
    dependencies = set(after.recovered.dependencies)
    prior = {}
    for item in after.pre_restart:
        if item.attempt not in dependencies:
            return False
        if item.attempt in required:
            if (item.attempt in prior or item.receipt is None
                    or item.state not in (e.End.PENDING, e.End.SETTLED)):
                return False
            prior[item.attempt] = item

    # An independent no-loss finding removes the need for a transfer, but
    # cannot overrule contrary original-authority evidence for a live key.
    seen = set()
    for proof in transferred:
        read = ctx.read(proof, Source.TERMINATION, root, e.RestartRead)
        if read is None:
            return False
        key = read.result.attempt
        if key not in dependencies:
            return False
        if key not in required:
            continue
        if (expected is None or read.restart != expected or proof.observed < expected.at
                or key in seen or prior.get(key) != read.result):
            return False
        seen.add(key)
    # Custody of an unchanged pending result cannot authorize a resume.
    return not risk or (after.independent_transfer and seen == required)


# OC-005. The durable writer owns pointer publication and roll-forward.
def compatible(ctx: Context, root: str, candidate: str, before: e.Continuity,
               reader: Proof | None, transferred: tuple[Proof, ...] = (),
               deletes_evidence: bool = False, releases: tuple[Proof, ...] = (), *,
               expected_restart: e.Restart | None = None) -> bool:
    # The host may report additional risk. Its default cannot certify safety.
    if (type(deletes_evidence) is not bool or type(transferred) is not tuple
            or type(releases) is not tuple):
        return False
    after = ctx.read(reader, Source.CHECKER, root, e.Reader)
    if not (after and after.candidate == candidate and after.restarted and after.compatible
            and after.recovered == before and _unique(before.dependencies)
            and _unique(before.issued) and _unique(before.archived)
            and before.issued and max(before.issued) == before.high_water
            and set(before.archived) <= set(before.issued)):
        return False
    # The trusted host obtains this expectation independently of both reports.
    # Either observation may come first, but neither may predate the restart.
    if after.restart is not None or expected_restart is not None:
        if (type(expected_restart) is not e.Restart or expected_restart.candidate != candidate
                or after.restart != expected_restart or reader.observed < expected_restart.at):
            return False
    if not before.dependencies:
        return True
    # A release changes the need for transfer, never the retained history.
    records = _facts(ctx, root, Source.SETTLEMENT, e.Release, releases)
    required = {a for a in before.dependencies if not _released(a, records)}
    if not required:
        return True
    risk = after.would_discard is not False or deletes_evidence
    return _preserved(ctx, root, after, required, transferred, expected_restart, risk)


@dataclass(frozen=True)
class VersionEvidence:
    manifest: Proof | None = None
    configuration: Proof | None = None
    schedule: Proof | None = None
    execution: Proof | None = None
    business: Proof | None = None
    repositories: tuple[Proof, ...] = ()
    tests: tuple[Proof, ...] = ()


@dataclass(frozen=True)
class Versions:
    manifest: bool | None
    infrastructure: bool | None
    definition: bool | None
    optimizer: bool | None
    schedule: bool | None
    trigger: bool | None
    execution: bool | None
    business: bool | None
    source: bool | None
    source_required: bool

    @property
    def configuration(self) -> bool | None:
        checks = self.manifest, self.infrastructure, self.definition, self.optimizer
        if False in checks:
            return False
        return None if None in checks else True

    @property
    def ok(self) -> bool:
        return all((self.configuration, self.schedule, self.trigger, self.execution, self.business,
                    not self.source_required or self.source))


def _chain(chain: tuple[e.Run, ...]) -> bool:
    if not chain or chain[0].parent is not None or chain[0].slot is None:
        return False
    if not all(_unique(tuple(getattr(run, key) for run in chain))
               for key in ("occurrence", "run", "request")):
        return False
    if not all(run.request == run.idempotency for run in chain):
        return False
    return all(run.job == previous.job and run.revision == previous.revision
               and run.payload_hash == previous.payload_hash
               and run.parent == previous.occurrence and run.slot is None
               for previous, run in pairwise(chain))


def _source(ctx: Context, root: str, required: tuple[e.SourceTarget, ...],
            observations: VersionEvidence) -> bool | None:
    if not required:
        return None
    repos = _facts(ctx, root, Source.REPOSITORY, e.SourceResult, observations.repositories)
    tests = _facts(ctx, root, Source.CI, e.Tests, observations.tests)
    if None in repos or None in tests or len(repos) < len(required) or len(tests) < len(required):
        return None
    return (_unique(required) and len(repos) == len(tests) == len(required)
            and all(sum(r.target == t and r.verified and r.result == t.required_result
                        for r in repos) == 1
                    and sum(c.target == t and c.passed and c.tested_commit == t.commit
                            for c in tests) == 1 for t in required))


def versions(ctx: Context, root: str, plan: e.VersionPlan, evidence: VersionEvidence) -> Versions:
    m = ctx.read(evidence.manifest, Source.MANIFEST, root, e.ManifestRead)
    cfg = ctx.read(evidence.configuration, Source.CHECKER, root, e.Configuration)
    schedule = ctx.read(evidence.schedule, Source.SCHEDULER, root, e.Schedule)
    run = ctx.read(evidence.execution, Source.RUNNER, root, e.RunExecution)
    outcome = ctx.read(evidence.business, Source.BUSINESS, root, e.RunBusiness)
    source = _source(ctx, root, plan.sources, evidence)
    target = plan.target
    config = (
        None if m is None else _manifest(m, target.manifest),
        None if cfg is None else (cfg.infrastructure_verified
                                  and cfg.target.infrastructure == target.infrastructure),
        None if cfg is None else (cfg.immutable_published_definition
                                  and cfg.target.definition == target.definition),
        None if cfg is None else (cfg.optimizer_target_verified
                                  and cfg.target.optimizer == target.optimizer),
    )
    if cfg and cfg.target.manifest != target.manifest:
        config = (False, *config[1:])
    if not _chain(plan.chain):
        return Versions(*config, False, False, False, False, source, bool(plan.sources))
    stored = trigger = executed = accepted = None
    if schedule:
        same = schedule.target == plan.target and schedule.chain == plan.chain
        stored, trigger = same and schedule.stored, same and schedule.triggered
    if run:
        executed = run.run == plan.chain[-1] and run.used == plan.target and run.succeeded
        if outcome:
            accepted = (executed and outcome.run == run.run and outcome.task == plan.task
                        and outcome.used == run.used and outcome.execution_receipt == run.receipt
                        and outcome.accepted)
    return Versions(*config, stored, trigger, executed, accepted, source, bool(plan.sources))


# OC-006. Query the old effect independently of fresh operation authority.
@dataclass(frozen=True)
class OperationResult:
    effect: e.Outcome
    authority: e.Authority
    native_check: bool
    question: e.Question | None
    asked: bool | None
    answered: bool | None


def _effect(key: e.Operation, fact: e.Effect | None) -> e.Outcome:
    if (fact and fact.operation == key and fact.receipt
            and fact.outcome in (e.Outcome.APPLIED, e.Outcome.DENIED, e.Outcome.ABSENT)):
        return fact.outcome
    return e.Outcome.UNKNOWN


def _authority(ctx: Context, root: str, key: e.Operation, approval: Proof | None) -> e.Authority:
    grant = ctx.read(approval, Source.AUTHORITY, root, e.Grant)
    if not (approval and grant and grant.operation == key and grant.grantee == ctx.scope.principal
            and grant.scope == e.ref("operation", root, key) and grant.epoch == ctx.scope.epoch
            and grant.valid_from < grant.expires and grant.issued <= approval.observed):
        return e.Authority.UNKNOWN
    if grant.status in (e.Authority.REVOKED, e.Authority.DENIED):
        return grant.status
    if ctx.now >= grant.expires:
        return e.Authority.EXPIRED
    if ctx.now < grant.valid_from:
        return e.Authority.UNKNOWN
    return grant.status


def operation(ctx: Context, root: str, key: e.Operation, effect: Proof | None,
              approval: Proof | None = None, guard: Proof | None = None,
              need: Proof | None = None, delivery: Proof | None = None,
              answer: Proof | None = None) -> OperationResult:
    observed = _effect(key, ctx.read(effect, Source.PLATFORM, root, e.Effect))
    authority = _authority(ctx, root, key, approval)
    provider = ctx.read(guard, Source.PROVIDER, root, e.Guard)
    problem = ctx.read(need, Source.NECESSITY, root, e.Need)
    question = asked = answered = None
    if (problem and problem.operation == key and problem.scope == e.ref("operation", root, key)
            and problem.question.revision > 0 and problem.nondelegable
            and problem.sole_provider and problem.no_alternative
            and observed not in (e.Outcome.APPLIED, e.Outcome.UNKNOWN)):
        question = problem.question
        sent = ctx.read(delivery, Source.DELIVERY, root, e.Asked)
        response = ctx.read(answer, Source.ANSWER, root, e.Answer)
        if sent and sent.person == problem.person and sent.question == question:
            asked = sent.delivered
        if response and response.person == problem.person and response.question == question:
            answered = response.accepted
    native = bool(observed is e.Outcome.ABSENT and authority is e.Authority.GRANTED
                  and provider and provider.operation == key and provider.epoch == ctx.scope.epoch
                  and provider.final_atomic and provider.exclude_late and provider.exclude_repeat
                  and provider.prerequisites and need is None)
    return OperationResult(observed, authority, native, question, asked, answered)


# OC-007. The narrower discovery filter is never the negative query.
class Dedupe(StrEnum):
    UNKNOWN = "UNKNOWN"
    EXISTS = "EXISTS"
    DELIVERED = "DELIVERED"
    NATIVE_CHECK = "NATIVE_CHECK"


def hr_agent(lifecycle: str, status: str, executor: str | None) -> bool:
    return (lifecycle == e.Lifecycle.ACTIVE and status == e.Status.ACTIVE
            and executor == e.Executor.AGENT)


def _existing(match: e.Match, keys: tuple[e.BusinessKey, ...]) -> Dedupe | None:
    """None means proven inactive, undelivered. The final fence is still required."""
    if match.key not in keys:
        return Dedupe.UNKNOWN
    # CTR-AAL-002..004: current-node lifecycle and cancellation/archive
    # status are independent. Cancelled instances retain a non-terminal Visit.
    if match.lifecycle is e.Lifecycle.ACTIVE:
        if match.executor is None or match.status is e.Status.ARCHIVED:
            return Dedupe.UNKNOWN
        if match.status is e.Status.ACTIVE:
            return Dedupe.EXISTS
    elif match.executor is not None or match.status not in (e.Status.ACTIVE, e.Status.ARCHIVED):
        return Dedupe.UNKNOWN
    if match.delivered is None:
        return Dedupe.UNKNOWN
    return Dedupe.DELIVERED if match.delivered else None


def dedupe(ctx: Context, root: str, query: e.Query, census: Proof | None,
           fence: Proof | None = None) -> Dedupe:
    rows = ctx.read(census, Source.CENSUS, root, e.Census)
    keys = (query.key, *query.aliases)
    if not (rows and rows.query == query and _unique(keys) and rows.authorized
            and rows.single_snapshot and rows.all_pages and rows.all_states and rows.all_aliases
            and len(rows.matches) <= 1):
        return Dedupe.UNKNOWN
    if rows.matches:
        state = _existing(rows.matches[0], keys)
        if state is not None:
            return state
    commit = ctx.read(fence, Source.CREATE, root, e.CreateFence)
    if (rows.effects_settled and commit and commit.query == query
            and commit.snapshot == rows.snapshot and commit.all_writers and commit.atomic_recheck):
        return Dedupe.NATIVE_CHECK
    return Dedupe.UNKNOWN


# OC-008. The trusted host must compare the frozen roster with the current
# independent read and reconcile every original obligation, not a worklist.
@dataclass(frozen=True)
class Item:
    root: str
    acceptance: Proof | None = None
    settlement: Proof | None = None
    receipts: tuple[Proof, ...] = ()
    reads: tuple[Proof, ...] = ()
    effects: tuple[Proof, ...] = ()
    versions: VersionEvidence | None = None
    needs: tuple[Proof, ...] = ()
    deliveries: tuple[Proof, ...] = ()
    answers: tuple[Proof, ...] = ()


class Gap(StrEnum):
    ITEM = "ITEM"
    ACCEPTANCE = "ACCEPTANCE"
    SETTLEMENT = "SETTLEMENT"
    ASSISTANCE = "ASSISTANCE"
    HANDOFF = "HANDOFF"
    MATERIAL = "MATERIAL"
    MANIFEST = "MANIFEST"
    VERSION = "VERSION"
    EFFECT = "EFFECT"
    TERMINATED = "TERMINATED"

    @property
    def producers(self) -> tuple[Source, ...]:
        return _GAPS[self][0]

    @property
    def recheck(self) -> str:
        return _GAPS[self][1]


# The host joins these descriptions with the original role and fixed deadline.
_GAPS = {
    Gap.ITEM: ((Source.MEMBERSHIP, Source.SETTLEMENT), "ONE_BOUND_ITEM_READABLE"),
    Gap.ACCEPTANCE: ((Source.ACCEPTANCE,), "ORIGINAL_OUTPUTS_VERIFIED"),
    Gap.SETTLEMENT: ((Source.SETTLEMENT,), "ALL_ORIGINAL_INTENTS_SETTLED"),
    Gap.ASSISTANCE: ((Source.WORKFLOW,), "ORIGINAL_CASE_CLOSED"),
    Gap.HANDOFF: ((Source.SETTLEMENT,), "CUSTODY_ACKNOWLEDGED"),
    Gap.MATERIAL: ((Source.RECEIVER,), "REQUIRED_RECIPIENT_CONSUMPTION_VERIFIED"),
    Gap.MANIFEST: ((Source.MANIFEST,), "PINNED_MANIFEST_VERIFIED"),
    Gap.VERSION: ((Source.CHECKER, Source.MANIFEST, Source.SCHEDULER, Source.RUNNER,
                   Source.BUSINESS), "REQUIRED_VERSIONS_AND_RUN_VERIFIED"),
    Gap.EFFECT: ((Source.PLATFORM,), "ORIGINAL_OPERATION_READABLE"),
    Gap.TERMINATED: ((Source.SETTLEMENT,), "AUTHORITATIVE_DISPOSITION_CHANGED"),
}


@dataclass(frozen=True)
class Row:
    root: str
    gaps: tuple[Gap, ...]
    questions: tuple[e.Question, ...] = ()
    assisted: bool | None = None

    @property
    def accepted(self) -> bool:
        return not self.gaps


@dataclass(frozen=True)
class Account:
    total: int | None = None
    accepted: int | None = None
    remaining: int | None = None
    terminated: tuple[str, ...] | None = None
    personal: tuple[str, ...] | None = None
    pending: tuple[str, ...] | None = None
    new: tuple[str, ...] | None = None
    assisted: tuple[str, ...] | None = None
    clear: bool | None = None
    unattended: bool | None = None
    rows: tuple[Row, ...] = ()


def _one(ctx: Context, root: str, source: Source, cls: type, proofs: tuple,
         field: str, expected: object) -> Proof | None:
    hits = [p for p in proofs if (fact := ctx.read(p, source, root, cls)) is not None
            and getattr(fact, field) == expected]
    return hits[0] if len(hits) == 1 else None


def _business_gaps(ctx: Context, promise: e.Promise, observed: Item) -> list[Gap]:
    root = promise.root
    gaps = []
    accepted = ctx.read(observed.acceptance, Source.ACCEPTANCE, root, e.Acceptance)
    if not (accepted and accepted.promise == promise and accepted.accepted
            and _unique(promise.outputs) and _unique(accepted.outputs)
            and set(accepted.outputs) == set(promise.outputs)):
        gaps.append(Gap.ACCEPTANCE)
    settled = ctx.read(observed.settlement, Source.SETTLEMENT, root, e.Settlement)
    if not settled or settled.promise != promise:
        gaps.append(Gap.SETTLEMENT)
    else:
        if settled.terminated:
            gaps.append(Gap.TERMINATED)
        if not settled.assistance_clear:
            gaps.append(Gap.ASSISTANCE)
        if not settled.operations_clear:
            gaps.append(Gap.SETTLEMENT)
        if (not _unique(promise.handoffs) or not _unique(settled.handoffs)
                or set(settled.handoffs) != set(promise.handoffs)):
            gaps.append(Gap.HANDOFF)
    if promise.materials and not materials(ctx, root, promise.materials, observed.receipts).ok:
        gaps.append(Gap.MATERIAL)
    if promise.manifests and not materials(ctx, root, (), (), promise.manifests, observed.reads).ok:
        gaps.append(Gap.MANIFEST)
    if promise.versions and (observed.versions is None
                             or not versions(ctx, root, promise.versions, observed.versions).ok):
        gaps.append(Gap.VERSION)
    return gaps


@dataclass(frozen=True)
class _Reconciliation:
    latest: int
    conflicts: frozenset[Gap]
    disputed: frozenset[e.Operation]
    answers: tuple[Proof, ...]


def _row(ctx: Context, promise: e.Promise, observed: Item, evidence: _Reconciliation) -> Row:
    gaps = _business_gaps(ctx, promise, observed)
    root = promise.root
    people: dict[e.Question, set[str]] = {}
    answered = set()
    verified = _unique(promise.operations)
    for key in promise.operations:
        if key in evidence.disputed:
            # Neither confirmed delivery nor an actionable personal blocker.
            continue
        effect = _one(ctx, root, Source.PLATFORM, e.Effect, observed.effects, "operation", key)
        need = _one(ctx, root, Source.NECESSITY, e.Need, observed.needs, "operation", key)
        fact = ctx.read(need, Source.NECESSITY, root, e.Need)
        delivery = answer = None
        if fact:
            delivery = _one(ctx, root, Source.DELIVERY, e.Asked, observed.deliveries,
                            "question", fact.question)
            answer = _one(ctx, root, Source.ANSWER, e.Answer, evidence.answers,
                          "question", fact.question)
        result = operation(ctx, root, key, effect, need=need, delivery=delivery, answer=answer)
        if result.effect is not e.Outcome.APPLIED:
            verified = False
        if result.question and fact:
            people.setdefault(result.question, set()).add(fact.person)
            if result.answered:
                answered.add(result.question)
    if not verified:
        gaps.append(Gap.EFFECT)
    # Conflicting designations cannot establish a unique required person.
    pending = (q for q, persons in people.items() if len(persons) == 1 and q not in answered)
    gaps.extend(sorted(evidence.conflicts.difference(gaps)))
    return Row(root, tuple(gaps), tuple(sorted(pending, key=lambda q: (q.problem, q.revision))))


def _proofs(item: Item | VersionEvidence) -> Iterator[Proof]:
    """Enumerate supplied envelopes without trusting the enclosing row key."""
    for field in fields(item):
        value = getattr(item, field.name)
        if type(value) is VersionEvidence:
            yield from _proofs(value)
        elif type(value) in (tuple, list):
            yield from (p for p in value if type(p) is Proof)
        elif type(value) is Proof:
            yield value


def _required(promise: e.Promise) -> Iterator[tuple[Source, type[e.Fact], str, object, Gap]]:
    """Exact observations that must be covered by an independent final trace."""
    yield Source.ACCEPTANCE, e.Acceptance, "promise", promise, Gap.ACCEPTANCE
    yield Source.SETTLEMENT, e.Settlement, "promise", promise, Gap.SETTLEMENT
    for material in promise.materials:
        yield Source.RECEIVER, e.Delivery, "material", material, Gap.MATERIAL
    for manifest in promise.manifests:
        yield Source.MANIFEST, e.ManifestRead, "manifest", manifest, Gap.MANIFEST
    for key in promise.operations:
        yield Source.PLATFORM, e.Effect, "operation", key, Gap.EFFECT
    plan = promise.versions
    if plan:
        yield Source.MANIFEST, e.ManifestRead, "manifest", plan.target.manifest, Gap.VERSION
        yield Source.CHECKER, e.Configuration, "target", plan.target, Gap.VERSION
        yield Source.SCHEDULER, e.Schedule, "chain", plan.chain, Gap.VERSION
        if plan.chain:
            yield Source.RUNNER, e.RunExecution, "run", plan.chain[-1], Gap.VERSION
            yield Source.BUSINESS, e.RunBusiness, "run", plan.chain[-1], Gap.VERSION
        for target in plan.sources:
            yield Source.REPOSITORY, e.SourceResult, "target", target, Gap.VERSION
            yield Source.CI, e.Tests, "target", target, Gap.VERSION


def _reconcile(ctx: Context, promise: e.Promise, proofs: tuple[Proof, ...]) -> _Reconciliation:
    """Misfiling cannot erase conflicting facts, intervention, or a later read.

    This pass never supplies a missing business receipt to a different row.
    Positive delivery still requires the exact row and the normal typed checks.
    """
    latest = 0
    conflicts = set()
    disputed = set()
    for source, cls, field, target, gap in _required(promise):
        facts = set()
        for proof in proofs:
            fact = ctx.read(proof, source, promise.root, cls)
            if type(fact) is e.RunBusiness and fact.task != promise.versions.task:
                continue
            if fact is not None and getattr(fact, field) == target:
                facts.add(fact)
                latest = max(latest, proof.observed)
        if len(facts) > 1:
            conflicts.add(gap)
            if source is Source.PLATFORM:
                disputed.add(target)
    answers = {answer: p for p in proofs
               if (answer := ctx.read(p, Source.ANSWER, promise.root, e.Answer)) is not None
               and answer.accepted}
    return _Reconciliation(latest, frozenset(conflicts), frozenset(disputed), tuple(answers.values()))


def _known_interventions(ctx: Context, batch: str, roster: e.Roster,
                         proofs: tuple[Proof, ...]) -> set[str]:
    # Any authenticated same-batch positive suffices to defeat a negative.
    # Only the designated complete trace may attest to no intervention.
    traces = _facts(ctx, batch, Source.INTERVENTION, e.Intervention, proofs)
    known = {root for t in traces if t and t.roster == roster for root in t.assisted}
    return known.intersection(p.root for p in roster.promises)


def account(ctx: Context, roster: e.Roster, membership: Proof | None,
            items: tuple[Item, ...], intervention: Proof | None = None) -> Account:
    batch = e.ref("roster", roster)
    verified = ctx.read(membership, Source.MEMBERSHIP, batch, e.Membership)
    roots = tuple(p.root for p in roster.promises)
    if (not roots or not _unique(roots) or not membership or not verified or verified.roster != roster
            or not _unique(verified.new) or set(roots).intersection(verified.new)):
        return Account()
    proofs = tuple(p for item in items for p in _proofs(item))
    if type(intervention) is Proof:
        proofs += (intervention,)
    rows = []
    known = _known_interventions(ctx, batch, roster, proofs)
    latest = membership.observed
    for promise in roster.promises:
        evidence = _reconcile(ctx, promise, proofs)
        latest = max(latest, evidence.latest)
        if evidence.answers:
            known.add(promise.root)
        hits = [i for i in items if i.root == promise.root]
        rows.append(_row(ctx, promise, hits[0], evidence)
                    if len(hits) == 1 else Row(promise.root, (Gap.ITEM,)))
    accepted = sum(row.accepted for row in rows)
    clear = accepted == len(roots)
    trace = ctx.read(intervention, Source.INTERVENTION, batch, e.Intervention)
    complete = False
    if (intervention and trace and trace.roster == roster and _unique(trace.assisted)
            and set(trace.assisted) <= set(roots)):
        complete = trace.complete and intervention.observed >= latest
    no_intervention = False if complete else None
    rows = [replace(r, assisted=True if r.root in known else no_intervention) for r in rows]
    assisted = tuple(r.root for r in rows if r.assisted) if known or complete else None
    unattended = False
    if clear and not known:
        unattended = True if complete else None
    return Account(len(roots), accepted, len(roots) - accepted,
                   tuple(r.root for r in rows if Gap.TERMINATED in r.gaps),
                   tuple(r.root for r in rows if r.questions),
                   tuple(r.root for r in rows if not r.accepted
                         and Gap.TERMINATED not in r.gaps and not r.questions),
                   verified.new, assisted, clear, unattended, tuple(rows))
