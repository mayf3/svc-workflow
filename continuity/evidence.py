"""Closed, content-free observations for the trusted, admitted in-process host.

No parser, native reader, trust bootstrap or authorization service. The host
pins the issuer map outside candidate control, verifies native identities,
receipts, scope, audit, completeness and revocation *before* binding a fact,
and revalidates the same rights before using or releasing a result. Binding
prevents accidental substitution within that host. It is not a signature
or a defense against code executing in the host. Never serialize Proof.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass, field, fields
from enum import Enum, StrEnum
from functools import lru_cache
from types import MappingProxyType, UnionType
from typing import Annotated, Mapping, TypeVar, Union, get_args, get_origin, get_type_hints

Ref = Annotated[str, "sha256"]
Commit = Annotated[str, "git-object"]
record = dataclass(frozen=True, slots=True, repr=False)


def _hex(value: object, lengths: tuple[int, ...]) -> bool:
    return (type(value) is str and len(value) in lengths and
            re.fullmatch("[a-f0-9]+", value) is not None and value.strip("0") != "")


def is_ref(value: object) -> bool:
    return _hex(value, (64,))


@lru_cache(maxsize=None)
def _schema(cls: type) -> dict:
    return get_type_hints(cls, include_extras=True)


def _matches(value: object, expected: object) -> bool:
    if expected == Ref:
        return is_ref(value)
    if expected == Commit:
        return _hex(value, (40, 64))
    if expected is int:
        return type(value) is int and 0 <= value < 2**63
    if get_origin(expected) in (UnionType, Union):
        return any(_matches(value, arg) for arg in get_args(expected))
    if get_origin(expected) is tuple:
        item, _ = get_args(expected)
        return type(value) is tuple and all(_matches(v, item) for v in value)
    return type(value) is expected


class Fact:
    """Host-only immutable data. Invalid shapes fail without reflecting input."""

    __slots__ = ()

    def __post_init__(self) -> None:
        schema = _schema(type(self))
        if not all(_matches(getattr(self, f.name), schema[f.name]) for f in fields(self)):
            raise ValueError("invalid continuity coordinate")


def _encode(value: object) -> object:
    if isinstance(value, Enum):
        return [type(value).__name__, value.value]
    if isinstance(value, Fact):
        return [type(value).__name__, [[f.name, _encode(getattr(value, f.name))]
                                       for f in fields(value)]]
    if type(value) is tuple:
        return ["tuple", [_encode(v) for v in value]]
    if value is None or type(value) in (int, bool) or (type(value) is str and value):
        return [type(value).__name__, value]
    raise ValueError("invalid continuity identity")


def ref(namespace: str, *parts: object) -> str:
    """Host-side digest of complete native coordinates, never a display label.

    Use the full authoritative identifiers. Hashing an incomplete identity,
    unregistered path or a receipt's own claims cannot establish provenance.
    """
    if type(namespace) is not str or not namespace or not parts:
        raise ValueError("invalid continuity identity")
    encoded = json.dumps(["oc-v1", namespace, _encode(parts)], separators=(",", ":"))
    return hashlib.sha256(encoded.encode("ascii")).hexdigest()


class Source(StrEnum):
    MEMBERSHIP = "membership"
    WORKFLOW = "workflow"
    INTAKE = "intake"
    EXECUTION = "execution"
    TERMINATION = "termination"
    ALTERNATE = "alternate"
    RECEIVER = "receiver"
    MANIFEST = "manifest"
    CHECKER = "checker"
    SCHEDULER = "scheduler"
    RUNNER = "runner"
    BUSINESS = "business"
    REPOSITORY = "repository"
    CI = "ci"
    PLATFORM = "platform"
    AUTHORITY = "authority"
    PROVIDER = "provider"
    NECESSITY = "necessity"
    DELIVERY = "delivery"
    ANSWER = "answer"
    CENSUS = "census"
    CREATE = "create"
    SETTLEMENT = "settlement"
    ACCEPTANCE = "acceptance"
    INTERVENTION = "intervention"


@record
class Scope(Fact):
    installation: Ref
    domain: Ref
    principal: Ref
    epoch: int


@record
class Proof:
    source: Source
    issuer: Ref
    scope: Scope
    root: Ref
    fact: Fact
    observed: int
    expires: int
    digest: Ref
    _binding: tuple | None = field(default=None, init=False, compare=False)


F = TypeVar("F", bound=Fact)


@record
class Context:
    scope: Scope
    now: int
    issuers: Mapping[Source, str]
    _host: object = field(default_factory=object, init=False)

    def __post_init__(self) -> None:
        if (type(self.scope) is not Scope or not _matches(self.now, int)
                or not all(type(k) is Source and is_ref(v) for k, v in self.issuers.items())):
            raise ValueError("invalid continuity host")
        object.__setattr__(self, "issuers", MappingProxyType(dict(self.issuers)))

    def bind(self, source: Source, root: str, fact: Fact, observed: int, expires: int) -> Proof:
        if (type(source) is not Source or source not in self.issuers or not is_ref(root)
                or type(fact) not in _FACT_FORMS
                or not _matches(observed, int) or not _matches(expires, int)):
            raise ValueError("invalid continuity binding")
        args = source, self.issuers[source], self.scope, root, fact, observed, expires
        proof = Proof(*args, ref("observation", *args))
        # Ephemeral host custody, intentionally not copied by dataclasses.replace.
        # This identity is never used as a native key or persisted.
        object.__setattr__(proof, "_binding", (self._host, id(proof), proof.digest))
        return proof

    def read(self, proof: Proof | None, source: Source, root: str, cls: type[F]) -> F | None:
        if (type(proof) is not Proof
                or proof._binding != (self._host, id(proof), proof.digest)
                or proof.source is not source or proof.issuer != self.issuers.get(source)
                or proof.scope != self.scope or proof.root != root or not is_ref(root)
                or type(proof.fact) is not cls or not _matches(proof.observed, int)
                or not _matches(proof.expires, int)
                or not proof.observed <= self.now < proof.expires):
            return None
        expected = ref("observation", source, proof.issuer, proof.scope, root,
                       proof.fact, proof.observed, proof.expires)
        return proof.fact if proof.digest == expected else None


# OC-003. Domain, root, authority epoch and evidence lifetime live on Proof.
class CaseStatus(StrEnum):
    OWNER_PENDING = "OWNER_PENDING"
    HUMAN_REQUIRED = "HUMAN_REQUIRED"
    RESOLVED = "RESOLVED"
    VOID = "VOID"


class Action(StrEnum):
    RESOLVE = "resolve_assistance"
    ESCALATE = "escalate_assistance"


class Birth(StrEnum):
    LEGACY = "legacy"
    MANAGED = "managed"
    UNKNOWN = "unknown"


@record
class CaseKey(Fact):
    instance: Ref
    visit: Ref
    case: Ref


@record
class Attempt(Fact):
    instance: Ref
    visit: Ref
    activation: Ref
    baseline: int
    executor: Ref
    attempt: Ref
    request: Ref
    handle: Ref
    process: Ref
    sequence: int
    locator: Ref


class End(StrEnum):
    SETTLED = "settled"
    EVICTED = "evicted"
    MISSING = "missing"
    NEVER = "never"
    PENDING = "pending"
    UNKNOWN = "unknown"


@record
class Termination(Fact):
    attempt: Attempt
    state: End
    receipt: Ref | None


@record
class Release(Fact):
    """Current custody authority's complete census and individual release receipts."""

    attempt: Attempt
    consumers: tuple[Ref, ...]
    released: tuple[Ref, ...]
    receipts: tuple[Ref, ...]
    complete: bool


@record
class Execution(Fact):
    latest: Attempt
    case: CaseKey
    current_version: int
    delivered: bool
    needs_review: bool
    run_ended_no_submission: bool
    baseline_at_plan: bool
    no_blockers: bool
    authorized_executor: bool
    generation: int  # native attempt generation, not a process/handle sequence
    unconsumed: bool


class Command(StrEnum):
    REQUEST = "REQUEST_WORKFLOW_ASSISTANCE"
    RESOLVE = "RESOLVE_WORKFLOW_ASSISTANCE"
    POLICY = "SYSTEM_EXECUTION_ESCALATION"


class EventKind(StrEnum):
    REQUEST = "ASSISTANCE_REQUESTED"
    RESOLVE = "ASSISTANCE_RESOLVED"


@record
class Receipt(Fact):
    command: Ref
    kind: Command
    actor: Ref
    success: bool
    case: CaseKey
    idempotency: Ref
    synthetic_policy: bool = False


@record
class Event(Fact):
    event: Ref
    command: Ref
    kind: EventKind
    case: CaseKey
    source_visit: Ref
    target_visit: Ref
    actor: Ref
    status: CaseStatus
    sequence: int
    version: int


class PolicyReason(StrEnum):
    ATTEMPTS = "ATTEMPTS_EXHAUSTED"
    STALE = "STALE_LOOP_EXHAUSTED"


@record
class Policy(Fact):
    system: Receipt
    reason: PolicyReason
    last_attempt: Ref
    activation: Ref
    persisted_source: bool


@record
class Resolution(Fact):
    request_command: Ref
    requester: Ref
    request: Receipt
    requested: Event
    resolve_command: Ref
    resolver: Ref
    resolve: Receipt
    resolved: Event
    authorized_owner_at_resolution: bool
    unique_join: bool
    earliest_current_marker: bool
    policy: Policy | None = None


@record
class Case(Fact):
    key: CaseKey
    version: int
    status: CaseStatus
    activation: Ref
    assignee: Ref
    active: bool
    owner: Ref | None
    actions: tuple[Action, ...]
    birth: Birth                       # ADH classification at birth
    managed: bool | None               # owner workflow opt-in at original request
    policy_digest: Ref | None
    linked: bool | None
    binding: Ref | None
    linked_acceptance: bool = False
    review_effect: bool = False
    escalation_guard: bool = False
    resolution: Resolution | None = None


@record
class Intake(Fact):
    key: CaseKey
    policy_digest: Ref
    binding: Ref
    responsibility: Ref
    instance: Ref
    receipt: Ref
    materialized: bool


# OC-004. No raw path or payload. The host independently checks the pinned
# Git object, computes both hashes and observes actual use by each recipient.
class Protocol(StrEnum):
    REFERENCE = "reference"
    ENVELOPE = "envelope"


@record
class Material(Fact):
    visit: Ref
    workbench: Ref
    asset: Ref
    revision: Ref
    media: Ref
    length: int
    sha256: Ref
    receiver: Ref
    point: Ref
    protocol: Protocol
    adapter: Ref | None = None


@record
class Delivery(Fact):
    material: Material
    receiver: Ref
    point: Ref
    protocol: Protocol
    length: int
    sha256: Ref
    retrieval: Ref
    consumption: Ref
    authorized: bool
    refetched: bool
    consumed: bool
    adapter: Ref | None = None


@record
class Manifest(Fact):
    repository: Ref
    commit: Commit
    path: Ref
    kind: Ref
    workbench: Ref
    revision: Ref
    file_sha256: Ref
    canonical_sha256: Ref


@record
class ManifestRead(Fact):
    manifest: Manifest
    object_id: Commit
    fetched: bool
    binding_verified: bool


# OC-005. Supplied by independent probes against an exact candidate/reader.
@record
class Continuity(Fact):
    checkpoint: Ref
    ledger: Ref
    high_water: int
    issued: tuple[int, ...]      # all issued generations including archived
    archived: tuple[int, ...]
    dependencies: tuple[Attempt, ...]
    progress: Ref
    unresolved: Ref
    spent: int
    deadline: int
    registration: Ref
    checker: Ref


@record
class Restart(Fact):
    """Host-pinned candidate, unique intent/generation token and restart completion time."""

    candidate: Ref
    token: Ref
    at: int


@record
class RestartRead(Fact):
    """Original authority's answer obtained for this particular restart."""

    restart: Restart
    result: Termination


@record
class Reader(Fact):
    candidate: Ref
    recovered: Continuity
    restarted: bool
    compatible: bool
    independent_transfer: bool
    # Only an independent finding of no loss is False. An unchanged
    # generation or a retained archive alone leaves the risk unclassified.
    would_discard: bool | None = None
    pre_restart: tuple[Termination, ...] = ()
    restart: Restart | None = None


@record
class Target(Fact):
    manifest: Manifest
    infrastructure: Ref
    definition: Ref
    optimizer: Ref


@record
class Run(Fact):
    job: Ref
    revision: int
    occurrence: Ref
    run: Ref
    request: Ref                 # same canonical reference scheme as idempotency
    idempotency: Ref
    payload_hash: Ref
    slot: int | None
    parent: Ref | None = None    # retryOfOccurrenceId, never the previous run ID


@record
class SourceTarget(Fact):
    repository: Ref
    commit: Commit
    artifact: Ref
    required_result: Ref


@record
class VersionPlan(Fact):
    target: Target
    chain: tuple[Run, ...]             # original slot through this exact run
    task: Ref
    sources: tuple[SourceTarget, ...] = ()


@record
class Configuration(Fact):
    target: Target
    infrastructure_verified: bool
    immutable_published_definition: bool
    optimizer_target_verified: bool


@record
class Schedule(Fact):
    target: Target
    chain: tuple[Run, ...]
    stored: bool
    triggered: bool


@record
class RunExecution(Fact):
    run: Run
    used: Target
    receipt: Ref
    succeeded: bool


@record
class RunBusiness(Fact):
    run: Run
    used: Target
    task: Ref
    execution_receipt: Ref
    business_receipt: Ref
    accepted: bool


@record
class SourceResult(Fact):
    target: SourceTarget
    result: Ref
    receipt: Ref
    verified: bool


@record
class Tests(Fact):
    target: SourceTarget
    tested_commit: Commit
    receipt: Ref
    passed: bool


# OC-006. Scope on the proof is read authority. Grant is a distinct,
# operation-specific native write approval and may already be revoked.
@record
class Operation(Fact):
    platform: Ref
    account: Ref
    action: Ref
    version: Ref
    digest: Ref
    intent: Ref


class Outcome(StrEnum):
    APPLIED = "APPLIED"
    DENIED = "DENIED"
    ABSENT = "ABSENT"
    DRAFT = "DRAFT"
    PENDING = "PENDING"
    TIMEOUT = "TIMEOUT"
    RESTRICTED = "RESTRICTED"
    UNKNOWN = "UNKNOWN"


class Authority(StrEnum):
    GRANTED = "GRANTED"
    DENIED = "DENIED"
    REVOKED = "REVOKED"
    EXPIRED = "EXPIRED"
    UNKNOWN = "UNKNOWN"


@record
class Effect(Fact):
    operation: Operation
    outcome: Outcome
    receipt: Ref | None


@record
class Grant(Fact):
    operation: Operation
    authorizer: Ref
    basis: Ref
    grantee: Ref
    scope: Ref
    issued: int
    valid_from: int
    expires: int
    epoch: int
    status: Authority


@record
class Guard(Fact):
    operation: Operation
    epoch: int
    final_atomic: bool
    exclude_late: bool
    exclude_repeat: bool
    prerequisites: bool


@record
class Question(Fact):
    problem: Ref
    revision: int


@record
class Need(Fact):
    operation: Operation
    question: Question
    person: Ref
    missing: Ref
    blocker: Ref
    scope: Ref
    nondelegable: bool
    sole_provider: bool
    no_alternative: bool


@record
class Asked(Fact):
    question: Question
    person: Ref
    receipt: Ref
    delivered: bool


@record
class Answer(Fact):
    question: Question
    person: Ref
    receipt: Ref
    accepted: bool


# OC-007. This census is the authorized complete business population,
# not the smaller HR Agent discovery pool.
@record
class BusinessKey(Fact):
    origin: Ref
    target: Ref
    material: Ref
    revision: Ref


@record
class Query(Fact):
    key: BusinessKey
    aliases: tuple[BusinessKey, ...] = ()


class Lifecycle(StrEnum):
    ACTIVE = "active"         # non-terminal node
    TERMINAL = "terminal"


class Status(StrEnum):
    ACTIVE = "active"         # not cancelled and not archived
    CANCELLED = "cancelled"
    ARCHIVED = "archived"
    CANCELLED_ARCHIVED = "cancelled_archived"  # private readback of both native flags


class Executor(StrEnum):
    HUMAN = "HUMAN"
    AGENT = "AGENT"


@record
class Match(Fact):
    key: BusinessKey
    instance: Ref
    lifecycle: Lifecycle
    status: Status
    executor: Executor | None
    delivered: bool | None


@record
class Census(Fact):
    query: Query
    snapshot: Ref
    authorized: bool
    single_snapshot: bool
    all_pages: bool
    all_states: bool
    all_aliases: bool
    effects_settled: bool
    matches: tuple[Match, ...]


@record
class CreateFence(Fact):
    query: Query
    snapshot: Ref
    all_writers: bool
    atomic_recheck: bool


# OC-008. Freeze the entire promise, including conditions and all outputs.
@record
class Promise(Fact):
    root: Ref
    commitment: Ref
    subject: Ref
    revision: Ref
    outputs: tuple[Ref, ...]
    materials: tuple[Material, ...] = ()
    manifests: tuple[Manifest, ...] = ()
    operations: tuple[Operation, ...] = ()
    versions: VersionPlan | None = None
    handoffs: tuple[Ref, ...] = ()


@record
class Roster(Fact):
    cutoff: Ref
    version: Ref
    promises: tuple[Promise, ...]


@record
class Membership(Fact):
    roster: Roster
    new: tuple[Ref, ...] = ()


@record
class Acceptance(Fact):
    promise: Promise
    outputs: tuple[Ref, ...]
    receipt: Ref
    accepted: bool


@record
class Settlement(Fact):
    promise: Promise
    assistance_clear: bool
    operations_clear: bool
    handoffs: tuple[Ref, ...]
    receipt: Ref
    terminated: bool = False


@record
class Intervention(Fact):
    roster: Roster
    complete: bool
    assisted: tuple[Ref, ...]


# Capture the closed vocabulary at module initialization. Host-side custom
# classes, including subclasses with a free-text body, cannot enter a Proof.
_FACT_FORMS = frozenset(cls for cls in globals().values()
                        if isinstance(cls, type) and issubclass(cls, Fact) and cls is not Fact)
