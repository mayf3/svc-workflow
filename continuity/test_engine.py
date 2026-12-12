"""Isolated acceptance examples for CTR-OC-001/002/005/008 (no native write)."""

from __future__ import annotations

import json
import sqlite3
import tempfile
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
        self.assertEqual(answer.status, "DENIED")
        state, audit = raw(self.plan)
        self.assertEqual(state["generation"], 0)
        self.assertEqual(audit[-1][1], "STAGE")
        self.assertEqual(self.engine.step().status, "REJECTED")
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
