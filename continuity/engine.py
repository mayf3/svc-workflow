"""Default-off, isolated continuity engine. The trusted installer constructs it.

All identities, roles, evidence locators and commitments are full canonical
digests, never display labels. Source mapping, independent inspector, enrollment
and non-rewindable authority storage belong to the host. The host must validate
effective identity, scope, mode, freshness, revocation and native audit at each
callback and serialize revocation with protected operations. No caller-selected
action, command, key, candidate, clock, path or model recommendation is consumed.
"""

from __future__ import annotations

import re
import secrets
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Callable, Protocol

from .bundle import Bundle, Unsafe, digest, load, require, stage
from .journal import Journal, locked


@dataclass(frozen=True, slots=True)
class Root:
    key: str
    promise: str  # frozen business conditions, operation keys, materials and versions
    role: str
    budget: int


@dataclass(frozen=True, slots=True)
class Installation:
    workspace: Path
    authority: Path
    installation: str
    domain: str
    principal: str
    source: str
    checker: str
    cutoff: str
    roots: tuple[Root, ...]
    initial: Bundle
    catalog: tuple[Bundle, ...]
    deadline: int
    enabled: bool = False

    @property
    def binding(self) -> str:
        """Frozen outside the candidate area by the installer before first admission."""
        return _binding(self)


@dataclass(frozen=True, slots=True)
class Grant:
    installation: str
    domain: str
    principal: str
    source: str
    checker: str
    cutoff: str
    roots: tuple[Root, ...]
    epoch: int
    now: int
    expires: int
    audited: bool = False
    first: bool = False
    restore: bool = False
    mode: str = "ISOLATED"
    binding: str = ""


@dataclass(frozen=True, slots=True)
class Fact:
    root: str
    source: str
    visit: str
    case: str
    responsibility: int
    prerequisite: str  # substantive, independently verified facts only
    checkpoint: str
    version: int
    observed: int
    expires: int
    eligible: bool = True
    dependencies: tuple[str, ...] = ()
    effects: tuple[str, ...] = ()


@dataclass(frozen=True, slots=True)
class Probe:
    phase: str
    root: str
    intent: str
    generation: int
    checkpoint: str
    bundle: str
    predecessor: str
    checker: str
    ledger: str
    epoch: int
    scope: str


@dataclass(frozen=True, slots=True)
class Verification:
    probe: Probe
    checker: str
    observed: int
    expires: int
    accepted: bool


class Host(Protocol):
    """Trusted, same-process integration boundary.

    Fence the final observations, permissions, audit and local decision together
    through the durable prepare point, and protect publication through return.
    For example, hold the native transaction or equivalent lock around the
    Engine call. The host must refuse positive evidence or a grant when the
    snapshot, its time window or these protections cannot be guaranteed.
    Repeated reads detect drift but cannot exclude an external change after
    the last callback. The component's file locks serialize local writers only.
    """

    def admit(self, purpose: str) -> Grant | None:
        """Check current authority, complete enrollment and native audit."""

    def observe(self, root: Root) -> Fact | None:
        """Fresh authorized source read for this exact original root."""

    def check(self, probe: Probe, bundle: Bundle) -> Verification | None:
        """Independent consumption and compatibility check under the same key.

        Include retained native dependencies and archived generations. On a
        repeated probe query the original result and revalidate its freshness.
        No native mutation or command is requested.
        """


@dataclass(frozen=True, slots=True)
class Report:
    status: str
    root: str | None = None
    intent: str | None = None
    remaining: int | None = None
    generation: int | None = None
    revision: int | None = None
    reason: str = ""
    missing: str = ""
    producer: str = ""
    recheck: str = ""
    deadline: int | None = None
    role: str | None = None
    checkpoint: str | None = None


# Fixed diagnostics only. No exception or host-provided narrative leaves the engine.
_STOPS = {
    "UNAVAILABLE": ("CURRENT_EVIDENCE", "NATIVE_SOURCE", "SOURCE_READABLE"),
    "STALE": ("CONSISTENT_VERSION", "NATIVE_SOURCE", "NEWER_SNAPSHOT"),
    "CHECKER_STALE": ("CURRENT_RECEIPT", "CHECKER", "NEXT_OPTION_OR_CHANGED_FACT"),
    "NOT_ELIGIBLE": ("LOCAL_PREREQUISITE", "NATIVE_SOURCE", "PREREQUISITE_CHANGED"),
    "NO_CHANGE": ("NEW_PREREQUISITE", "NATIVE_SOURCE", "PREREQUISITE_CHANGED"),
    "PRE_FAILED": ("COMPATIBLE_BUNDLE", "CHECKER", "NEXT_OPTION_OR_CHANGED_FACT"),
    "POST_UNKNOWN": ("POST_RECEIPT", "CHECKER", "LOOKUP_SAME_INTENT"),
    "RESTORE_UNKNOWN": ("RESTORATION_PROOF", "CHECKER", "LOOKUP_SAME_INTENT"),
    "RESTORE_DENIED": ("RESTORE_AUTHORITY", "INSTALLER", "ORIGINAL_SCOPE_VERIFIED"),
    "RESTORED": ("COMPATIBLE_BUNDLE", "CHECKER", "NEXT_OPTION_OR_CHANGED_FACT"),
    "REPAIRED": ("BUSINESS_ACCEPTANCE", "NATIVE_SOURCE", "ORIGINAL_CHECKPOINT"),
    "EXHAUSTED": ("BUSINESS_ACCEPTANCE", "NATIVE_SOURCE", "INDEPENDENT_READBACK_ONLY"),
    "EXPIRED": ("BUSINESS_ACCEPTANCE", "NATIVE_SOURCE", "INDEPENDENT_READBACK_ONLY"),
    "PENDING": ("ORIGINAL_INTENT", "CHECKER", "LOOKUP_SAME_INTENT"),
    "UNKNOWN": ("CONTINUITY_PROOF", "INSTALLER", "VERIFY_ORIGINAL_LEDGER"),
    "DENIED": ("CURRENT_AUTHORITY", "INSTALLER", "CURRENT_GRANT_AND_AUDIT"),
}


class _Denied(Exception):
    pass


class _FactLost(Exception):
    """This root's observation failed before a local commit was authorized."""

    def __init__(self, reason: str = "STALE"):
        self.reason = reason


def _number(value: object, minimum: int = 0) -> bool:
    return type(value) is int and minimum <= value < 2 ** 63


def _ids(*keys: object) -> bool:
    return all(type(k) is str and k != "0" * 64 and re.fullmatch("[a-f0-9]{64}", k) for k in keys)


def _roots(roots: tuple[Root, ...]) -> bool:
    return (type(roots) is tuple and bool(roots)
            and all(type(x) is Root and _ids(x.key, x.promise, x.role)
                    and _number(x.budget) for x in roots)
            and len({x.key for x in roots}) == len(roots))


def _coordinates(plan: Installation | Grant) -> tuple:
    return (plan.installation, plan.domain, plan.principal, plan.source,
            plan.checker, plan.cutoff)


def _binding(plan: Installation) -> str:
    if (type(plan) is not Installation or type(plan.enabled) is not bool
            or not _ids(*_coordinates(plan)) or not _roots(plan.roots)
            or not _number(plan.deadline, 1) or type(plan.initial) is not Bundle
            or type(plan.catalog) is not tuple or not all(type(b) is Bundle for b in plan.catalog)
            or len({b.key for b in plan.catalog}) != len(plan.catalog)):
        raise _Denied()
    return digest("isolated-installation-v1", plan.enabled, _coordinates(plan), [asdict(x) for x in plan.roots],
                  str(plan.authority), str(plan.workspace), plan.deadline, plan.initial.key,
                  [b.key for b in plan.catalog])


def _fresh(observed: int, expires: int, now: int) -> bool:
    return _number(observed) and _number(expires) and observed <= now < expires


def _snapshot(fact: Fact) -> dict:
    value = asdict(fact)
    for name in ("observed", "expires"):
        del value[name]
    return value


def _hidden(code: str) -> Report:
    missing, producer, recheck = _STOPS[code]
    return Report(code, reason=code, missing=missing, producer=producer, recheck=recheck)


class Engine:
    """Embed in the separately isolated installer. All routine calls are argument-free."""

    def __init__(self, plan: Installation, host: Host, *, checkpoint: Callable[[str], None] = lambda _: None):
        self._plan, self._host, self._checkpoint = plan, host, checkpoint

    def enroll(self) -> Report:
        return self._run("ENROLL")

    def step(self) -> Report:
        return self._run("WRITE")

    def status(self) -> Report:
        return self._run("READ")

    def latest(self) -> Report:
        """Recover the latest original intent after a lost reply."""
        return self._run("LOOKUP")

    def lookup(self, intent: str) -> Report:
        """Read one immutable local result, subject to current same-host authorization."""
        if not _ids(intent):
            return _hidden("UNKNOWN")
        return self._run("LOOKUP", intent)

    def read(self) -> Bundle | None:
        value = self._run("BUNDLE")
        return value if type(value) is Bundle else None

    def _run(self, action: str, intent: str | None = None):
        try:
            p = self._plan
            if type(p) is not Installation or p.enabled is not True:
                raise _Denied()
            binding = p.binding
            call = _Call(p, self._host, binding)
            call.admit("READ")
            with locked(p.workspace, p.authority, binding, self._checkpoint,
                        wait=action in ("WRITE", "ENROLL")) as journal:
                return call.run(journal, action, intent)
        except _Denied:
            return _hidden("DENIED")
        except Exception:
            # Includes unavailable/invalid storage, callback loss and torn state.
            # Never speculate on the outcome of a commit or retry under a new key.
            return _hidden("UNKNOWN")


class _Call:
    """One serialized operation. No cached trust, mutable frontier or pointer across calls."""

    def __init__(self, plan: Installation, host: Host, binding: str):
        self.plan, self.host, self.binding = plan, host, binding
        self.journal: Journal | None = None
        self.grant: Grant | None = None
        self.bundles = {b.key: b for b in (plan.initial, *plan.catalog)}
        self.roots = {r.key: r for r in plan.roots}

    def remember(self, grant: Grant) -> None:
        if self.journal is not None:
            if grant.now < self.journal.now or grant.epoch < self.journal.epoch:
                raise _Denied()
            self.journal.observe(grant.now, grant.epoch)

    def admit(self, purpose: str) -> Grant:
        # The first pre-lock observation also counts once its ledger is verified.
        if self.grant:
            self.remember(self.grant)
        try:
            g = self.host.admit(purpose)
            if (type(g) is not Grant or type(g.mode) is not str or g.mode != "ISOLATED"
                    or g.audited is not True or type(g.restore) is not bool or type(g.first) is not bool
                    or not _ids(*_coordinates(g)) or _coordinates(g) != _coordinates(self.plan)
                    or not _roots(g.roots) or g.roots != self.plan.roots
                    or not _number(g.epoch, 1) or not _number(g.now)
                    or not _number(g.expires) or g.now >= g.expires
                    or not _ids(g.binding) or g.binding != self.binding
                    or self.plan.enabled is not True or self.plan.binding != self.binding):
                raise _Denied()
        except Exception:
            raise _Denied() from None
        # A trusted new epoch invalidates this call, but is a durable floor
        # for the next one. Invalid or out-of-scope claims never reach here.
        self.remember(g)
        if self.grant and (g.epoch != self.grant.epoch or g.now < self.grant.now):
            raise _Denied()
        self.grant = g
        return g

    def run(self, journal: Journal, action: str, intent: str | None):
        self.journal = journal
        found = journal.open(lambda: self.admit("RECOVER"))
        self.admit("READ")
        self.state = journal.state
        if action == "ENROLL":
            if found or self.admit("ENROLL").first is not True:
                raise _Denied()
            result = self.enroll()
        else:
            require(found)
            if action == "WRITE":
                pending = self.state["pending"]
                self.admit("RECOVER" if pending and pending["phase"] in ("REJECT", "ROLLBACK")
                           else "WRITE")
                result = self.step()
            elif action == "LOOKUP":
                pending = self.state["pending"]
                if pending and intent in (None, pending["intent"]):
                    result = self.hold(pending)
                else:
                    record = self.state["results"].get(intent or self.state["last"])
                    require(record is not None)
                    result = Report(**record)
            else:
                pending = self.state["pending"]
                if pending:
                    result = self.hold(pending)
                else:
                    actual = self.read_bundle(self.state["active"])
                    result = actual if action == "BUNDLE" else self.report("READY")
        journal.verify()
        if not self.state["pending"] and action in ("WRITE", "ENROLL"):
            self.read_bundle(self.state["active"])
        self.admit("PUBLISH")
        return result

    def report(self, status: str, task: dict | None = None, reason: str = "") -> Report:
        key = task["root"] if task else None
        missing, producer, recheck = _STOPS.get(reason, ("", "", ""))
        return Report(status, key, task.get("intent") if task else None,
                      self.state["roots"][key]["remaining"] if key else None,
                      self.state["generation"], self.journal.revision, reason, missing,
                      producer, recheck, self.plan.deadline, self.roots[key].role if key else None,
                      task.get("checkpoint") if task else None)

    def hold(self, task: dict) -> Report:
        if task["phase"] == "SWITCH":
            reason = "POST_UNKNOWN"
        elif task["phase"] in ("REJECT", "ROLLBACK"):
            reason = "RESTORE_UNKNOWN" if self.can_restore(task) else "RESTORE_DENIED"
        else:
            reason = "PENDING"
        return self.report("HOLD", task, reason)

    def read_bundle(self, key: str) -> Bundle:
        self.admit("READ")
        return load(self.journal.data, self.bundles[key])

    def observe(self, root: Root) -> Fact | None:
        self.admit("READ")
        try:
            fact = self.host.observe(root)
        except Exception:
            return None
        g = self.admit("READ")
        if (type(fact) is Fact and _ids(fact.root, fact.source, fact.visit, fact.case,
                                         fact.prerequisite, fact.checkpoint)
                and fact.root == root.key and fact.source == g.source
                and _number(fact.responsibility, 1) and _number(fact.version)
                and type(fact.eligible) is bool and _fresh(fact.observed, fact.expires, g.now)
                and all(type(items) is tuple and _ids(*items) and len(set(items)) == len(items)
                        for items in (fact.dependencies, fact.effects))):
            return fact
        return None

    def current(self, task: dict) -> Fact | None:
        fact = self.observe(self.roots[task["root"]])
        if (fact is not None and fact.eligible and digest(_snapshot(fact)) == task["fact"]
                and self.grant.epoch == task["epoch"]
                and self.grant.now < min(task["expires"], self.plan.deadline)):
            return fact
        return None

    def live_write(self, task: dict, selected: Fact | None = None) -> Grant:
        # Bind the exact snapshot on both sides of the write check. Neither a
        # renewal nor a later read can extend an earlier sample's expiry.
        before = self.current(task)
        if before is None:
            raise _FactLost()
        grant = self.admit("WRITE")
        after = self.current(task)
        if after is None:
            raise _FactLost()
        final = self.admit("WRITE")
        if (final.now >= min(grant.expires, task["expires"], self.plan.deadline)
                or any(not _fresh(f.observed, f.expires, final.now)
                       for f in (selected, before, after) if f is not None)):
            raise _FactLost()
        return final

    def inspect(self, phase: str, task: dict, target: str, generation: int) -> Verification | None:
        bundle = self.read_bundle(target)
        probe = Probe(phase, task["root"], task["intent"], generation, task["checkpoint"],
                      target, task["old"] if phase in ("BASE", "PRE", "POST") else task["new"],
                      self.plan.checker, self.state["ledger"], task["epoch"], task["scope"])
        try:
            answer = self.host.check(probe, bundle)
        except Exception:
            return None
        g = self.admit("READ")
        if (type(answer) is Verification and type(answer.probe) is Probe
                and digest(asdict(answer.probe)) == digest(asdict(probe))
                and answer.checker == self.plan.checker and type(answer.accepted) is bool
                and _fresh(answer.observed, answer.expires, g.now)):
            return answer
        return None

    def commit(self, phase: str, task: dict, *, receipt: Verification | None = None,
               live: bool = False, restore: bool = False, check: tuple[str, ...] = (),
               selected: Fact | None = None) -> None:
        def guard() -> None:
            for key in check:
                self.read_bundle(key)
            purpose = "ENROLL" if phase == "ENROLL" else "RECOVER" if restore else "WRITE"
            g = self.live_write(task, selected) if live else self.admit(purpose)
            if ((phase == "ENROLL" and g.first is not True)
                    or (phase == "RESERVE" and task["restore"] != g.restore)
                    or (restore and not self.can_restore(task))):
                raise _Denied()
            if receipt and not _fresh(receipt.observed, receipt.expires, g.now):
                if live or phase == "REJECT":
                    raise _FactLost("CHECKER_STALE")
                raise _Denied()

        event = {"root": task["root"], "intent": task.get("intent"), "epoch": self.grant.epoch,
                 "pointer": self.state["active"], "generation": self.state["generation"],
                 "checkpoint": task.get("checkpoint"), "observation": task.get("fact"),
                 "at": self.grant.now, "scope": task.get("scope"), "reason": task.get("reason"),
                 "verification": asdict(receipt) if receipt else None}
        self.journal.commit(phase, event, guard)

    def enroll(self) -> Report:
        plan = self.plan
        ledger = secrets.token_hex(32)
        self.state.update(ledger=ledger, generation=0, active=plan.initial.key, frontier=0,
                          results={}, last=None,
                          pending=None, deadline=plan.deadline, roots={
                              r.key: {"remaining": r.budget, "cursor": 0, "tried": [],
                                      "repaired": None, "reason": "PENDING", "observation": None,
                                      "dependencies": [], "effects": []}
                              for r in plan.roots})
        task = {"root": plan.roots[0].key, "intent": digest("init", ledger, self.binding),
                "checkpoint": plan.cutoff, "epoch": self.grant.epoch, "scope": self.binding,
                "old": plan.initial.key}
        stage(self.journal.data, plan.initial, lambda name: self.journal.checkpoint("BASE_SLOT:" + name))
        proof = self.inspect("BASE", task, plan.initial.key, 0)
        require(proof is not None and proof.accepted)
        self.commit("ENROLL", task, receipt=proof, check=(plan.initial.key,))
        return self.report("ENROLLED")

    def select(self) -> Report | None:
        state, plan = self.state, self.plan
        position = state["frontier"]
        root = plan.roots[position]
        row = state["roots"][root.key]
        original = digest(row)
        state["frontier"] = (position + 1) % len(plan.roots)
        task = {"root": root.key}

        def stop(reason: str) -> Report:
            task["reason"] = row["reason"] = reason
            if position != state["frontier"] or digest(row) != original:
                self.commit("FINISH", task)
            status = reason if reason in ("EXPIRED", "EXHAUSTED") else "BLOCKED"
            return self.report(status, task, reason)

        if self.grant.now >= plan.deadline:
            return stop("EXPIRED")
        if row["remaining"] == 0:
            return stop("EXHAUSTED")
        fact = self.observe(root)
        if fact is None:
            return stop("UNAVAILABLE")
        snapshot = _snapshot(fact)
        previous = row["observation"]
        if previous and (fact.responsibility < previous["responsibility"]
                         or fact.version < previous["version"]
                         or (fact.version == previous["version"]
                             and digest(snapshot) != digest(previous))):
            return stop("STALE")
        row["observation"] = snapshot
        # Dependency locators and unknown effects survive later snapshots and restoration.
        # A fresh observation remains necessary for any positive native interpretation.
        for name in ("dependencies", "effects"):
            row[name] = sorted(set(row[name]).union(snapshot[name]))
        task.update(fact=digest(snapshot), checkpoint=fact.checkpoint)
        if self.grant.now >= plan.deadline:
            return stop("EXPIRED")
        if not fact.eligible:
            return stop("NOT_ELIGIBLE")
        if row["repaired"] == fact.prerequisite:
            return stop("NO_CHANGE")
        count = len(plan.catalog)
        for offset in range(count):
            index = (row["cursor"] + offset) % count
            candidate = plan.catalog[index]
            pair = digest("tested", candidate.key, fact.prerequisite)
            if pair not in row["tried"] and candidate.key != state["active"]:
                break
        else:
            return stop("NO_CHANGE")
        self.read_bundle(state["active"])
        self.admit("WRITE")
        row["remaining"] -= 1
        row["cursor"] = (index + 1) % count
        row["tried"].append(pair)
        row["reason"] = "PENDING"
        scope = digest("attempt-v1", self.binding, state["ledger"], root.key, task["fact"],
                       row["dependencies"], row["effects"], state["generation"], state["active"],
                       candidate.key, self.grant.epoch, row["remaining"])
        task.update(intent=digest("intent-v1", scope), scope=scope, epoch=self.grant.epoch,
                    expires=self.grant.expires, restore=self.grant.restore is True,
                    old=state["active"], new=candidate.key, base=state["generation"],
                    prerequisite=fact.prerequisite, phase="RESERVE")
        state["pending"] = task
        self.commit("RESERVE", task, live=True, check=(task["old"],), selected=fact)
        return None

    def finish(self, task: dict, phase: str, status: str, reason: str,
               receipt: Verification | None = None) -> Report:
        row = self.state["roots"][task["root"]]
        task["reason"] = row["reason"] = reason
        row["last"] = {"intent": task["intent"], "reason": reason,
                       "checkpoint": task["checkpoint"]}
        self.state["pending"] = None
        if phase == "ACCEPT":
            row["repaired"] = task["prerequisite"]
        answer = self.report(status, task, reason)
        self.state["last"] = task["intent"]
        self.state["results"][task["intent"]] = {**asdict(answer), "revision": answer.revision + 1}
        self.commit(phase, task, receipt=receipt, live=phase == "ACCEPT",
                    restore=phase == "RESTORE", check=(self.state["active"],))
        return self.report(status, task, reason)

    def step(self) -> Report:
        try:
            return self.advance()
        except _FactLost as lost:
            # No decision exists for the rejected draft. Recover exclusively
            # from the last sealed image before writing a different decision.
            self.journal.reload()
            self.state = self.journal.state
            task = self.state["pending"]
            if not task:
                position = self.state["frontier"]
                root = self.plan.roots[position]
                self.state["frontier"] = (position + 1) % len(self.plan.roots)
                reason = "EXPIRED" if self.grant.now >= self.plan.deadline else lost.reason
                row = self.state["roots"][root.key]
                task = {"root": root.key, "reason": reason}
                if position != self.state["frontier"] or row["reason"] != reason:
                    row["reason"] = reason
                    self.commit("FINISH", task)
                status = "EXPIRED" if reason == "EXPIRED" else "BLOCKED"
                return self.report(status, task, reason)
            if task["phase"] in ("RESERVE", "STAGE"):
                return self.finish(task, "REJECT", "REJECTED", lost.reason)
            require(task["phase"] == "SWITCH")
            task.update(phase="REJECT", reason=lost.reason)
            self.commit("REJECT", task)
            return self.restore(task)

    def advance(self) -> Report:
        if not self.state["pending"]:
            blocked = self.select()
            if blocked:
                return blocked
        task = self.state["pending"]
        old, new, base = task["old"], task["new"], task["base"]
        if task["phase"] in ("RESERVE", "STAGE"):
            require((self.state["active"], self.state["generation"]) == (old, base))
            if not self.current(task):
                return self.finish(task, "REJECT", "REJECTED", "STALE")
            proof = None
            try:
                if task["phase"] == "RESERVE":
                    self.live_write(task)
                    stage(self.journal.data, self.bundles[new],
                          lambda name: self.journal.checkpoint("SLOT:" + name))
                proof = self.inspect("PRE", task, new, base + 1)
                self.read_bundle(new)
            except (OSError, Unsafe):
                pass
            else:
                if proof and proof.accepted:
                    if task["phase"] == "RESERVE":
                        task.update(phase="STAGE", pre=digest(asdict(proof)))
                        self.commit("STAGE", task, receipt=proof, live=True, check=(old, new))
                    # This comparison also guards a stage recovered after an interruption.
                    require(self.state["active"] == old and self.state["generation"] == base)
                    task["phase"] = "SWITCH"
                    self.state.update(active=new, generation=base + 1)
                    self.commit("SWITCH", task, receipt=proof, live=True, check=(old, new))
            if task["phase"] != "SWITCH":
                return self.finish(task, "REJECT", "REJECTED", "PRE_FAILED", proof)

        if task["phase"] == "SWITCH":
            require((self.state["active"], self.state["generation"]) == (new, base + 1))
            try:
                post = self.inspect("POST", task, new, base + 1)
                self.read_bundle(new)
            except (OSError, Unsafe):
                post = None  # confirmed unreadable bundle, independently check predecessor below
            else:
                if not post:
                    return self.report("HOLD", task, "POST_UNKNOWN")
                if post.accepted and self.current(task):
                    return self.finish(task, "ACCEPT", "REPAIRED", "REPAIRED", post)
            task.update(phase="REJECT", reason="RESTORE_UNKNOWN")
            self.commit("REJECT", task, receipt=post)

        return self.restore(task)

    def can_restore(self, task: dict) -> bool:
        return (task["restore"] is True and self.grant.restore is True
                and self.grant.epoch == task["epoch"])

    def restore(self, task: dict) -> Report:
        old, new, base = task["old"], task["new"], task["base"]
        def proof(phase: str) -> Verification | None:
            try:
                return self.inspect(phase, task, old, base + 2)
            except (OSError, Unsafe):
                # Missing or damaged predecessor. Keep the original pending pointer.
                return None

        self.admit("RECOVER")
        if not self.can_restore(task):
            return self.report("HOLD", task, "RESTORE_DENIED")
        if task["phase"] == "REJECT":
            require((self.state["active"], self.state["generation"]) == (new, base + 1))
            pre = proof("RESTORE_PRE")
            if not pre or not pre.accepted:
                return self.report("HOLD", task, "RESTORE_UNKNOWN")
            task["phase"] = "ROLLBACK"
            self.state.update(active=old, generation=base + 2)
            self.commit("ROLLBACK", task, receipt=pre, restore=True, check=(old,))
        require(task["phase"] == "ROLLBACK" and
                (self.state["active"], self.state["generation"]) == (old, base + 2))
        post = proof("RESTORE_POST")
        if not post or not post.accepted:
            return self.report("HOLD", task, "RESTORE_UNKNOWN")
        return self.finish(task, "RESTORE", "RESTORED", "RESTORED", post)
