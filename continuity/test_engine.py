"""Isolated acceptance examples for CTR-OC-001/002/005/008 (no native write)."""

from __future__ import annotations

import json
import sqlite3
import tempfile
import threading
import unittest
from dataclasses import replace
from pathlib import Path

from continuity.engine import (Bundle, Engine, Fact, Grant, Installation, Root,
                               Verification, digest)

HERE = Path(__file__).resolve().parent
BASE = Bundle(b"wb-v1", b"host-v1", b"flow-v1", b"goal-v1")
FIRST = replace(BASE, workbench=b"wb-v2")
SECOND = Bundle(b"wb-v2", b"host-v2", b"flow-v2", b"goal-v2")
ROOT = Root(digest("root", 1), digest("promise", 1), digest("owner", 1), 3)
OTHER = Root(digest("root", 2), digest("promise", 2), digest("owner", 2), 3)


def install(parent: Path, **changes) -> Installation:
    workspace, authority = parent / "workspace", parent / "authority"
    for path in (workspace, authority):
        path.mkdir(mode=0o700, parents=True)
    p = Installation(workspace, authority, digest("installation"), digest("domain"),
                     digest("principal"), digest("source"), digest("checker"), digest("cutoff"),
                     (ROOT,), BASE, (FIRST, SECOND), 80, enabled=True)
    return replace(p, **changes)


class Fixture:
    """A synthetic, independently pinned installer and source for local tests."""

    def __init__(self, plan):
        self.plan = plan
        p = plan
        self.grant = Grant(p.installation, p.domain, p.principal, p.source, p.checker,
                           p.cutoff, p.roots, 1, 10, 100, audited=True, first=True, restore=True,
                           binding=p.binding)
        self.facts = {
            r.key: Fact(r.key, p.source, digest("visit", r.key), digest("case", r.key), 1,
                        digest("material", 1), digest("checkpoint", r.key), 1, 10, 100,
                        dependencies=(digest("archive", 90),), effects=(digest("effect"),))
            for r in p.roots
        }
        self.reject = set()
        self.unavailable = set()
        self.denied = set()
        self.probes = []
        self.calls = []

    def admit(self, purpose):
        self.calls.append(purpose)
        return self.grant if purpose not in self.denied else None

    def observe(self, root):
        return self.facts.get(root.key)

    def check(self, probe, bundle):
        assert bundle.key == probe.bundle
        self.probes.append(probe)
        if probe.phase in self.unavailable:
            return None
        return Verification(probe, self.plan.checker, self.grant.now, 100,
                            probe.phase not in self.reject)


def raw(plan: Installation) -> tuple[dict, list[tuple]]:
    """Independent readback bypassing the component, never run against live data."""
    with sqlite3.connect(":memory:") as db:
        db.deserialize((plan.workspace / "journal.sqlite").read_bytes())
        state = json.loads(db.execute("SELECT state FROM current").fetchone()[0])
        audit = [(seq, phase, json.loads(payload)) for seq, phase, payload in
                 db.execute("SELECT * FROM audit ORDER BY revision")]
    db.close()
    return state, audit


class LocalCase(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(dir=HERE)
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        self.plan = install(self.directory)
        self.host = Fixture(self.plan)
        self.engine = Engine(self.plan, self.host)

    def enroll(self, **changes):
        if changes:
            self.plan = replace(self.plan, **changes)
            self.host = Fixture(self.plan)
            self.engine = Engine(self.plan, self.host)
        result = self.engine.enroll()
        self.assertEqual(result.status, "ENROLLED")
        self.host.grant = replace(self.host.grant, first=False)
        self.assertEqual(self.engine.read(), self.plan.initial)
        return result

    def change(self, **changes):
        self.host.facts[ROOT.key] = replace(self.host.facts[ROOT.key], **changes)


class AdmissionTests(LocalCase):
    def test_explicit_first_and_nonempty_complete_inventory(self):
        for change in ({"enabled": False}, {"roots": ()}, {"roots": (ROOT, ROOT)},
                       {"roots": (replace(ROOT, budget=True),)}, {"cutoff": "today"},
                       {"catalog": (FIRST, FIRST)}, {"source": "0" * 64}):
            with self.subTest(change=tuple(change)):
                p = replace(self.plan, **change)
                h = Fixture(self.plan)
                self.assertEqual(Engine(p, h).enroll().status, "DENIED")
                self.assertFalse(h.calls)
        self.assertEqual(self.engine.step().status, "UNKNOWN")
        self.host.grant = replace(self.host.grant, first=False)
        self.assertEqual(self.engine.enroll().status, "DENIED")
        self.assertFalse(list(self.plan.workspace.iterdir()))

    def test_first_enrollment_requires_the_independent_installation_binding(self):
        for change in ({"catalog": (SECOND,)}, {"initial": FIRST}, {"deadline": 9999},
                       {"workspace": self.directory / "other"}, {"authority": self.directory / "fork"}):
            with self.subTest(field=tuple(change)):
                p = replace(self.plan, **change)
                self.assertEqual(Engine(p, self.host).enroll().status, "DENIED")
        self.host.grant = replace(self.host.grant, binding="")
        self.assertEqual(self.engine.enroll().status, "DENIED")
        self.assertFalse(list(self.plan.workspace.iterdir()))
        self.assertFalse(list(self.plan.authority.iterdir()))

    def test_identity_audit_epoch_mode_manifest_and_scope(self):
        self.enroll(roots=(ROOT, OTHER))
        initial = self.host.grant
        for change in ({"mode": "PRODUCTION"}, {"principal": digest("model")},
                       {"installation": digest("other")}, {"source": digest("untrusted")},
                       {"checker": digest("candidate")}, {"cutoff": digest("late")},
                       {"domain": digest("cross")}, {"epoch": 0}, {"audited": False},
                       {"audited": 1}, {"now": 9}, {"expires": 10}, {"roots": (ROOT,)},
                       {"roots": (ROOT, ROOT)}, {"roots": (ROOT, replace(OTHER, promise=ROOT.promise))},
                       {"roots": (ROOT, OTHER, replace(OTHER, key=digest("new")))}):
            with self.subTest(change=tuple(change)):
                self.host.grant = replace(initial, **change)
                answer = self.engine.step()
                self.assertEqual(answer.status, "DENIED")
                self.assertIsNone(answer.root)
                self.assertIsNone(answer.generation)
                self.assertIsNone(self.engine.read())
        self.assertEqual(len(raw(self.plan)[1]), 1)

    def test_publication_revocation_and_lost_reply(self):
        self.enroll()
        self.host.denied.add("PUBLISH")
        answer = self.engine.step()
        self.assertEqual(answer.status, "DENIED")
        self.assertIsNone(answer.intent)
        self.assertIsNone(self.engine.read())
        self.assertEqual(self.engine.latest(), answer)
        self.host.denied.clear()
        result = self.engine.latest()
        self.assertEqual((result.status, result.remaining), ("REPAIRED", 2))
        self.assertEqual(self.engine.lookup(result.intent), result)
        self.assertEqual(self.engine.step().reason, "NO_CHANGE")
        self.assertEqual(self.engine.latest(), result)
        self.assertEqual(self.engine.lookup(digest("forged")).status, "UNKNOWN")
        self.assertEqual(len(self.host.probes), 3)

    def test_clock_and_epoch_high_water_includes_protected_reads(self):
        self.enroll()
        self.host.grant = replace(self.host.grant, now=20, epoch=4)
        self.assertEqual(self.engine.status().status, "READY")
        for changes in (dict(now=19, epoch=4), dict(now=20, epoch=3)):
            self.host.grant = replace(self.host.grant, **changes)
            self.assertEqual(Engine(self.plan, self.host).step().status, "DENIED")
        self.assertEqual(len(raw(self.plan)[1]), 1)

    def test_commit_rechecks_authority_and_current_original(self):
        self.enroll()
        def revoke(point):
            if point == "RESERVE:before":
                self.host.denied.add("WRITE")
        answer = Engine(self.plan, self.host, checkpoint=revoke).step()
        self.assertEqual(answer.status, "DENIED")
        self.assertEqual(len(raw(self.plan)[1]), 1)
        self.host.denied.clear()

        def drift(point):
            if point == "SWITCH:before":
                self.change(case=digest("late"), version=2)
        answer = Engine(self.plan, self.host, checkpoint=drift).step()
        self.assertEqual((answer.status, answer.reason), ("REJECTED", "STALE"))
        state, audit = raw(self.plan)
        self.assertEqual(state["generation"], 0)
        self.assertEqual([x[1] for x in audit], ["ENROLL", "RESERVE", "STAGE", "REJECT"])
        self.assertIsNone(state["pending"])
        self.assertEqual(self.engine.read(), BASE)
        self.assertEqual(raw(self.plan)[0]["roots"][ROOT.key]["remaining"], 2)

    def test_substitution_does_not_create_another_transaction_domain(self):
        self.enroll()
        for change in ({"initial": SECOND}, {"catalog": (SECOND, FIRST)}, {"deadline": 800},
                       {"checker": digest("other")}, {"roots": (replace(ROOT, budget=99),)}):
            with self.subTest(field=tuple(change)):
                p = replace(self.plan, **change)
                e = Engine(p, Fixture(p))
                self.assertEqual(e.step().status, "UNKNOWN")
                self.assertIsNone(e.read())
        self.assertEqual(len(raw(self.plan)[1]), 1)

    def test_opaque_errors_and_no_material_in_ledger(self):
        self.enroll()
        secret = "fixture-sensitive-message"
        def unavailable(_):
            raise ValueError(secret)
        self.host.observe = unavailable
        answer = self.engine.step()
        self.assertEqual(answer.reason, "UNAVAILABLE")
        self.assertNotIn(secret, repr(answer))
        image = (self.plan.workspace / "journal.sqlite").read_bytes()
        for value in (secret.encode(), *BASE.values):
            self.assertNotIn(value, image)
        self.assertNotIn("wb-v1", repr(BASE))


class RotationTests(LocalCase):
    def test_local_gap_does_not_remove_root_or_starve_the_next(self):
        self.enroll(roots=(ROOT, OTHER))
        self.host.facts.pop(ROOT.key)
        first = self.engine.step()
        self.assertEqual((first.reason, first.remaining), ("UNAVAILABLE", 3))
        self.assertTrue(all((first.missing, first.role, first.producer, first.recheck, first.deadline)))
        second = Engine(self.plan, self.host).step()
        self.assertEqual((second.root, second.status), (OTHER.key, "REPAIRED"))
        self.assertEqual(self.engine.step().root, ROOT.key)
        self.assertEqual(set(raw(self.plan)[0]["roots"]), {ROOT.key, OTHER.key})

    def test_progress_is_substantive_and_bound_to_root(self):
        self.enroll()
        self.host.reject.add("PRE")
        one = self.engine.step()
        self.assertEqual((one.status, one.remaining), ("REJECTED", 2))
        self.change(case=digest("other"), responsibility=2, version=2)
        two = Engine(self.plan, self.host).step()
        self.assertEqual((two.status, two.remaining), ("REJECTED", 1))
        self.assertNotEqual(one.intent, two.intent)
        self.assertEqual([p.bundle for p in self.host.probes if p.phase == "PRE"],
                         [FIRST.key, SECOND.key])
        self.assertEqual(self.engine.lookup(one.intent), one)
        self.change(case=digest("later"), responsibility=3, version=3)
        self.host.grant = replace(self.host.grant, epoch=2, now=15)
        self.assertEqual(self.engine.step().reason, "NO_CHANGE")
        self.change(version=4, prerequisite=digest("new material"))
        self.host.reject.clear()
        result = self.engine.step()
        self.assertEqual((result.status, result.remaining), ("REPAIRED", 0))
        self.change(version=5, prerequisite=digest("another change"))
        self.assertEqual(self.engine.step().status, "EXHAUSTED")
        self.assertEqual(len([a for a in raw(self.plan)[1] if a[1] == "RESERVE"]), 3)

    def test_stale_evidence_ignored_and_deadline_fixed(self):
        self.enroll()
        original = self.host.facts[ROOT.key]
        for change in ({"source": digest("wrong")}, {"root": OTHER.key}, {"expires": 10},
                       {"version": True}, {"observed": 11}, {"visit": "short"},
                       {"eligible": 1}, {"effects": ("message",)}):
            self.host.facts[ROOT.key] = replace(original, **change)
            self.assertEqual(self.engine.step().reason, "UNAVAILABLE")
        self.host.facts[ROOT.key] = replace(original, version=7, eligible=False)
        self.assertEqual(self.engine.step().reason, "NOT_ELIGIBLE")
        self.change(version=6, eligible=True)
        self.assertEqual(self.engine.step().reason, "STALE")
        self.change(version=7)
        self.assertEqual(self.engine.step().reason, "STALE")
        self.change(version=8)
        self.host.grant = replace(self.host.grant, now=80)
        stop = self.engine.step()
        self.assertEqual((stop.status, stop.deadline, stop.remaining), ("EXPIRED", 80, 3))

    def test_unchanged_single_root_does_not_generate_unbounded_local_audit(self):
        self.enroll()
        self.change(eligible=False)
        first = self.engine.step()
        self.assertEqual(self.engine.step(), first)
        self.host.facts.clear()
        self.host.grant = replace(self.host.grant, now=self.plan.deadline)
        self.assertEqual(self.engine.step().status, "EXPIRED")

    def test_oscillating_feasibility_is_not_guaranteed_progress(self):
        self.enroll()
        # At each turn the other option would succeed, but the set never stabilizes.
        check = self.host.check
        def alternating(probe, bundle):
            result = check(probe, bundle)
            if probe.phase == "PRE":
                index = sum(x.phase == "PRE" for x in self.host.probes)
                return replace(result, accepted=bundle == (SECOND if index % 2 else FIRST))
            return result
        self.host.check = alternating
        self.assertEqual([self.engine.step().status for _ in range(3)],
                         ["REJECTED", "REJECTED", "BLOCKED"])
        self.assertEqual(self.engine.read(), BASE)


def interrupt_write(plan, host, phase, change, *, write=1):
    """A grant edge just after the corresponding image was synced, before prepare."""
    admit = host.admit
    armed = False
    calls = 0

    def checkpoint(point):
        nonlocal armed
        if point == phase + ":before":
            armed = True

    def during_write(purpose):
        nonlocal calls
        if armed and purpose == "WRITE":
            calls += 1
            if calls == write:
                change(host)
        return admit(purpose)

    host.admit = during_write
    try:
        answer = Engine(plan, host, checkpoint=checkpoint).step()
        assert calls >= write
        return answer
    finally:
        host.admit = admit


class CommitBoundaryTests(LocalCase):
    def pair(self, label):
        plan = install(self.directory / label, roots=(ROOT, OTHER))
        host = Fixture(plan)
        self.assertEqual(Engine(plan, host).enroll().status, "ENROLLED")
        host.grant = replace(host.grant, first=False)
        return plan, host

    def test_fact_window_includes_last_write_and_all_live_phases(self):
        for phase in ("RESERVE", "STAGE", "SWITCH", "ACCEPT"):
            for now, write in ((11, 1), (12, 2)):
                with self.subTest(phase=phase, now=now, write=write):
                    plan, host = self.pair(f"{phase}-{now}")
                    host.facts[ROOT.key] = replace(host.facts[ROOT.key], expires=11)
                    def expire(h, now=now):
                        h.grant = replace(h.grant, now=now)
                    answer = interrupt_write(plan, host, phase, expire, write=write)
                    state, audit = raw(plan)
                    phases = [x[1] for x in audit]
                    self.assertNotIn(phase, phases)
                    self.assertNotIn("ACCEPT", phases)
                    self.assertEqual(answer.root, ROOT.key)
                    self.assertEqual(state["frontier"], 1)
                    self.assertIsNone(state["pending"])
                    self.assertEqual(Engine(plan, host).read(), BASE)
                    if phase == "RESERVE":
                        self.assertEqual(phases, ["ENROLL", "FINISH"])
                        self.assertEqual((answer.status, answer.remaining), ("BLOCKED", 3))
                        self.assertIsNone(answer.intent)
                        self.assertEqual(state["results"], {})
                    else:
                        self.assertEqual(answer.remaining, 2)
                        self.assertEqual(phases.count("RESERVE"), 1)
                        self.assertEqual(answer.status, "RESTORED" if phase == "ACCEPT" else "REJECTED")
                        self.assertEqual(answer.generation, 2 if phase == "ACCEPT" else 0)
                    self.assertEqual(Engine(plan, host).step().status, "REPAIRED")

    def test_newer_window_does_not_extend_expired_input(self):
        self.enroll()
        self.change(expires=11)
        def renew(h):
            h.grant = replace(h.grant, now=11)
            self.change(observed=11, expires=30)
        answer = interrupt_write(self.plan, self.host, "RESERVE", renew)
        self.assertEqual((answer.status, answer.remaining), ("BLOCKED", 3))
        self.assertEqual(self.engine.step().status, "REPAIRED")

    def test_turn_changing_or_disappearing_during_write_leaves_no_intent(self):
        for missing in (True, False):
            plan, host = self.pair(f"missing-{missing}")
            def change(h, missing=missing):
                f = h.facts[ROOT.key]
                h.facts[ROOT.key] = None if missing else replace(f, case=digest("changed"), version=2)
            answer = interrupt_write(plan, host, "RESERVE", change)
            state, audit = raw(plan)
            self.assertEqual((answer.status, answer.remaining, answer.intent), ("BLOCKED", 3, None))
            self.assertEqual([x[1] for x in audit], ["ENROLL", "FINISH"])
            self.assertEqual(state["roots"][ROOT.key]["tried"], [])
            self.assertEqual(state["roots"][ROOT.key]["cursor"], 0)
            self.assertEqual(Engine(plan, host).step().root, OTHER.key)

    def test_one_unstable_original_yields_durably_even_across_restarts(self):
        for missing in (True, False):
            plan, host = self.pair(f"unstable-{missing}")
            reads = {ROOT.key: 0, OTHER.key: 0}
            def observe(root, reads=reads, host=host, missing=missing):
                reads[root.key] += 1
                value = host.facts[root.key]
                if root == OTHER:
                    return value
                if missing:
                    return value if reads[root.key] % 2 else None
                return replace(value, version=reads[root.key])
            host.observe = observe
            answers = [Engine(plan, host).step() for _ in range(8)]
            self.assertEqual([a.root for a in answers], [ROOT.key, OTHER.key] * 4)
            self.assertEqual(answers[1].status, "REPAIRED")
            self.assertGreater(reads[OTHER.key], 0)
            state, audit = raw(plan)
            self.assertEqual(state["roots"][ROOT.key]["remaining"], 3)
            self.assertEqual(state["roots"][OTHER.key]["remaining"], 2)
            self.assertEqual([x[2]["root"] for x in audit if x[1] == "RESERVE"], [OTHER.key])
            self.assertEqual(state["frontier"], 0)

    def test_expiring_checker_receipt_cannot_monopolize_other_originals(self):
        for phase in ("STAGE", "SWITCH", "ACCEPT"):
            plan, host = self.pair(phase)
            check = host.check
            def verify(probe, bundle, check=check, host=host):
                proof = check(probe, bundle)
                return replace(proof, expires=host.grant.now + 1) if probe.root == ROOT.key else proof
            host.check = verify
            def expire(h):
                h.grant = replace(h.grant, now=11)
            answer = interrupt_write(plan, host, phase, expire)
            self.assertEqual(answer.status, "RESTORED" if phase == "ACCEPT" else "REJECTED")
            self.assertNotIn(phase, [x[1] for x in raw(plan)[1]])
            next_result = Engine(plan, host).step()
            self.assertEqual((next_result.root, next_result.status), (OTHER.key, "REPAIRED"))

    def test_trusted_grant_change_fences_old_process_before_and_after_restart(self):
        for phase in ("RESERVE", "STAGE", "SWITCH", "ACCEPT"):
            plan, host = self.pair(phase)
            def change(h):
                h.grant = replace(h.grant, epoch=2, now=12)
            answer = interrupt_write(plan, host, phase, change, write=2)
            self.assertEqual(answer.status, "DENIED")
            self.assertIsNone(answer.root)
            self.assertNotIn(phase, [x[1] for x in raw(plan)[1]])
            self.assertFalse((plan.workspace / "journal.next").exists())
            seen = json.loads((plan.authority / "observed").read_bytes())["record"]
            self.assertEqual((seen["epoch"], seen["now"]), (2, 12))
            for epoch, now in ((1, 11), (1, 12), (2, 11)):
                host.grant = replace(host.grant, epoch=epoch, now=now)
                self.assertEqual(Engine(plan, host).step().status, "DENIED")
                self.assertIsNone(Engine(plan, host).read())
            host.grant = replace(host.grant, epoch=2, now=12)
            resumed = Engine(plan, host).step()
            if phase == "ACCEPT":
                self.assertEqual((resumed.status, resumed.reason), ("HOLD", "RESTORE_DENIED"))
                self.assertIsNone(Engine(plan, host).read())
            elif phase == "RESERVE":
                self.assertEqual(resumed.status, "REPAIRED")
            else:
                self.assertEqual(resumed.status, "REJECTED")
                self.assertEqual(Engine(plan, host).read(), BASE)

    def test_invalid_new_grant_cannot_poison_monotonic_floor(self):
        self.enroll()
        valid = self.host.grant
        for change in ({"domain": digest("other")}, {"audited": False}, {"binding": ""},
                       {"first": 1}, {"expires": 12}, {"source": digest("unauthorized")},
                       {"roots": (OTHER,)}, {"mode": "NOT_ISOLATED"}):
            def deny(h, change=change):
                h.grant = replace(valid, epoch=2, now=12, **change)
            answer = interrupt_write(self.plan, self.host, "RESERVE", deny)
            self.assertEqual(answer.status, "DENIED")
            seen = json.loads((self.plan.authority / "observed").read_bytes())["record"]
            self.assertEqual((seen["epoch"], seen["now"]), (1, 10))
            self.host.grant = valid
        self.assertEqual(self.engine.step().status, "REPAIRED")

    def test_valid_first_read_also_survives_immediate_grant_loss(self):
        self.enroll()
        valid = self.host.grant
        replies = iter([replace(valid, epoch=2, now=12), None])
        self.host.admit = lambda _: next(replies)
        self.assertEqual(self.engine.step().status, "DENIED")
        self.host.admit = lambda _: valid
        self.assertEqual(Engine(self.plan, self.host).step().status, "DENIED")
        self.assertEqual(len(raw(self.plan)[1]), 1)

    def test_expired_restore_proof_stays_quarantined(self):
        self.enroll()
        check = self.host.check
        self.host.check = lambda probe, bundle: replace(check(probe, bundle), expires=11)
        def expire(h):
            h.grant = replace(h.grant, now=11)
        answer = interrupt_write(self.plan, self.host, "ACCEPT", expire)
        self.assertEqual((answer.status, answer.reason), ("HOLD", "RESTORE_UNKNOWN"))
        self.assertIsNone(self.engine.read())
        self.assertEqual(raw(self.plan)[0]["generation"], 1)
        self.host.check = check
        self.assertEqual(self.engine.step().status, "RESTORED")
        self.assertEqual(self.engine.read(), BASE)

    def test_host_fences_final_fact_and_publication_or_denies(self):
        self.enroll()
        lock = threading.Lock()
        protected = threading.Event()
        contended = threading.Event()
        revoked = threading.Event()
        admit = self.host.admit

        def guarded(purpose):
            if revoked.is_set() or (purpose == "WRITE" and not protected.is_set()):
                return None
            return admit(purpose)

        self.host.admit = guarded
        self.assertEqual(self.engine.step().status, "DENIED")
        self.assertEqual(len(raw(self.plan)[1]), 1)

        def revoke():
            if lock.acquire(blocking=False):
                lock.release()
                return
            contended.set()
            with lock:
                self.change(version=2, eligible=False)
                revoked.set()

        writer = threading.Thread(target=revoke)
        def race(point):
            if point == "RESERVE:before":
                writer.start()
                self.assertTrue(contended.wait(5))
        with lock:
            protected.set()
            result = Engine(self.plan, self.host, checkpoint=race).step()
            self.assertEqual(result.status, "REPAIRED")
            self.assertFalse(revoked.is_set())
            protected.clear()
        writer.join(5)
        self.assertTrue(revoked.is_set())
        self.assertEqual(self.engine.lookup(result.intent).status, "DENIED")
        self.assertIsNone(self.engine.read())

    def test_authority_floor_survives_pending_initial_install(self):
        def interrupt(point):
            if point == "ENROLL:prepare":
                raise OSError()
        self.assertEqual(Engine(self.plan, self.host, checkpoint=interrupt).enroll().status, "UNKNOWN")
        old = self.host.grant
        fresh = replace(old, epoch=2, now=12)
        self.host.admit = lambda purpose: fresh if purpose == "RECOVER" else old
        self.assertEqual(self.engine.status().status, "DENIED")
        self.host.admit = lambda _: old
        self.assertEqual(Engine(self.plan, self.host).status().status, "DENIED")
        self.host.admit = lambda _: fresh
        self.assertEqual(Engine(self.plan, self.host).status().status, "READY")
        self.assertEqual(len(raw(self.plan)[1]), 1)
