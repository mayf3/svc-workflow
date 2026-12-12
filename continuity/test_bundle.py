"""Real files, independent reader failures and local data-only controls."""

from __future__ import annotations

import os
from dataclasses import replace
from unittest.mock import patch

from continuity.bundle import SLOTS, slot_name

from continuity.engine import Engine, digest
from continuity.test_engine import BASE, FIRST, ROOT, SECOND, LocalCase, raw


class BundleTests(LocalCase):
    def test_failed_switch_restores_verified_predecessor_then_advances(self):
        self.enroll()
        self.host.reject.add("POST")
        answer = self.engine.step()
        self.assertEqual((answer.status, answer.generation, answer.remaining), ("RESTORED", 2, 2))
        self.assertEqual(answer.checkpoint, self.host.facts[ROOT.key].checkpoint)
        self.assertEqual(self.engine.read(), BASE)
        state, audit = raw(self.plan)
        self.assertEqual([x[1] for x in audit], [
            "ENROLL", "RESERVE", "STAGE", "SWITCH", "REJECT", "ROLLBACK", "RESTORE"])
        self.assertEqual([x[2]["generation"] for x in audit], [0, 0, 0, 1, 1, 2, 2])
        self.assertEqual([x[2]["pointer"] for x in audit],
                         [BASE.key] * 3 + [FIRST.key] * 2 + [BASE.key] * 2)
        self.assertEqual([p.phase for p in self.host.probes],
                         ["BASE", "PRE", "POST", "RESTORE_PRE", "RESTORE_POST"])
        self.assertEqual(state["deadline"], 80)
        self.change(version=2, dependencies=(), effects=())
        self.host.reject.clear()
        second = Engine(self.plan, self.host).step()
        self.assertEqual((second.status, second.generation, second.remaining), ("REPAIRED", 3, 1))
        self.assertEqual(self.engine.lookup(answer.intent), answer)
        self.assertEqual(self.engine.read(), SECOND)
        state, audit = raw(self.plan)
        self.assertEqual(state["roots"][ROOT.key]["dependencies"], [digest("archive", 90)])
        self.assertEqual(state["roots"][ROOT.key]["effects"], [digest("effect")])
        for bundle in (BASE, FIRST, SECOND):
            for name, data in zip(SLOTS, bundle.values, strict=True):
                path = self.plan.workspace / slot_name(bundle, name)
                self.assertEqual(path.read_bytes(), data)
                self.assertEqual(path.stat().st_mode & 0o777, 0o400)

    def test_missing_post_receipt_blocks_and_requeries_original_intent(self):
        self.enroll()
        self.host.unavailable.add("POST")
        first = self.engine.step()
        self.assertEqual((first.status, first.reason), ("HOLD", "POST_UNKNOWN"))
        self.assertIsNone(self.engine.read())
        self.assertEqual(self.engine.status().status, "HOLD")
        self.assertEqual(self.engine.step(), first)
        self.host.unavailable.clear()
        result = Engine(self.plan, self.host).step()
        self.assertEqual(result.intent, first.intent)
        self.assertEqual((result.status, result.remaining), ("REPAIRED", 2))
        self.assertEqual(len({p for p in self.host.probes if p.phase == "POST"}), 1)

    def test_incompatible_old_reader_cannot_erase_an_archived_generation(self):
        self.enroll()
        independent = self.host.check
        archived = {ROOT.key: 90}
        def only_main_reader(probe, bundle):
            receipt = independent(probe, bundle)
            if probe.phase == "PRE":
                # The enrolled first candidate cannot recover the required archived issuance.
                observed = {} if bundle == FIRST else dict(archived)
                return replace(receipt, accepted=observed == archived)
            return receipt
        self.host.check = only_main_reader
        self.assertEqual(self.engine.step().status, "REJECTED")
        self.assertEqual(self.engine.read(), BASE)
        self.assertEqual(self.engine.step().status, "REPAIRED")
        self.assertEqual(self.engine.read(), SECOND)
        self.assertEqual(raw(self.plan)[0]["generation"], 1)

    def test_checker_cannot_substitute_a_receipt_from_another_key(self):
        self.enroll()
        check = self.host.check
        def wrong_probe(probe, bundle):
            proof = check(probe, bundle)
            if probe.phase == "PRE":
                return replace(proof, probe=replace(probe, intent=digest("other")))
            if probe.phase == "POST":
                return replace(proof, checker=digest("candidate"))
            return proof
        self.host.check = wrong_probe
        self.assertEqual(self.engine.step().status, "REJECTED")
        self.assertEqual(self.engine.read(), BASE)
        def stale(probe, bundle):
            proof = check(probe, bundle)
            return replace(proof, expires=10) if probe.phase == "POST" else proof
        self.host.check = stale
        self.assertEqual(self.engine.step().reason, "POST_UNKNOWN")
        self.assertIsNone(self.engine.read())

    def test_recovery_is_not_publishable_until_independent_postcheck(self):
        self.enroll()
        self.host.reject.add("POST")
        self.host.unavailable.add("RESTORE_PRE")
        first = self.engine.step()
        self.assertEqual((first.status, first.generation), ("HOLD", 1))
        self.assertIsNone(self.engine.read())
        self.host.unavailable = {"RESTORE_POST"}
        second = self.engine.step()
        self.assertEqual((second.status, second.generation, second.remaining), ("HOLD", 2, 2))
        self.assertIsNone(self.engine.read())
        self.host.unavailable.clear()
        self.assertEqual(self.engine.step().status, "RESTORED")
        self.assertEqual(self.engine.read(), BASE)

    def test_restore_not_authorized_in_original_grant_stays_isolated(self):
        self.enroll()
        self.host.grant = replace(self.host.grant, restore=False)
        self.host.reject.add("POST")
        result = self.engine.step()
        self.assertEqual(result.reason, "RESTORE_DENIED")
        self.host.grant = replace(self.host.grant, restore=True)
        self.assertEqual(self.engine.step().reason, "RESTORE_DENIED")
        self.assertIsNone(self.engine.read())
        self.assertEqual(raw(self.plan)[0]["generation"], 1)

    def test_unreadable_new_bundle_recovers_old_and_suppresses_mixed_read(self):
        self.enroll()
        reads = []
        def corrupt(point):
            if point == "SWITCH:seal":
                reads.append(self.engine.read())
                path = self.plan.workspace / slot_name(FIRST, "workbench")
                path.unlink()
                path.write_bytes(b"bad!!")
                path.chmod(0o400)
        answer = Engine(self.plan, self.host, checkpoint=corrupt).step()
        self.assertEqual(reads, [None])
        self.assertEqual((answer.status, answer.generation), ("RESTORED", 2))
        self.assertEqual(self.engine.read(), BASE)

    def test_shared_slot_negative_control_and_independent_candidates(self):
        from continuity.test_engine import Fixture, install

        def replay(plan, name):
            host = Fixture(plan)
            def corrupt(point):
                if point == "SWITCH:seal":
                    path = plan.workspace / name(FIRST, "workbench")
                    path.unlink()
                    path.write_bytes(b"bad!!")
                    path.chmod(0o400)
            first = Engine(plan, host, checkpoint=corrupt)
            self.assertEqual(first.enroll().status, "ENROLLED")
            self.assertEqual(first.step().status, "RESTORED")
            restarted = Engine(plan, host)
            self.assertEqual(restarted.read(), BASE)
            return restarted.step().status, restarted.read() == SECOND

        def shared(bundle, name):
            return "slot-" + bundle.hashes[SLOTS.index(name)]
        self.assertEqual(FIRST.workbench, SECOND.workbench)
        with patch("continuity.bundle.slot_name", shared):
            self.assertEqual(replay(install(self.directory / "shared"), shared), ("REJECTED", False))
        self.assertEqual(replay(self.plan, slot_name), ("REPAIRED", True))

    def test_unchanged_slot_damage_cannot_poison_predecessor(self):
        self.enroll()
        self.assertEqual(FIRST.infrastructure, BASE.infrastructure)
        def fault(point):
            if point == "SWITCH:seal":
                (self.plan.workspace / slot_name(FIRST, "infrastructure")).unlink()
        answer = Engine(self.plan, self.host, checkpoint=fault).step()
        self.assertEqual((answer.status, answer.generation), ("RESTORED", 2))
        self.assertEqual(self.engine.read(), BASE)

    def test_missing_old_slot_prevents_unproven_restoration(self):
        self.enroll()
        self.host.reject.add("POST")
        def lose(point):
            if point == "SWITCH:seal":
                (self.plan.workspace / slot_name(BASE, "workbench")).unlink()
        answer = Engine(self.plan, self.host, checkpoint=lose).step()
        self.assertEqual((answer.status, answer.reason), ("HOLD", "RESTORE_UNKNOWN"))
        self.assertIsNone(self.engine.read())
        state, _ = raw(self.plan)
        self.assertEqual(state["generation"], 1)
        self.assertEqual(state["pending"]["phase"], "REJECT")

    def test_private_directories_and_links_fail_closed(self):
        self.plan.workspace.chmod(0o755)
        self.assertEqual(self.engine.enroll().status, "UNKNOWN")
        self.plan.workspace.chmod(0o700)
        self.enroll()
        link = self.directory / "linked"
        link.symlink_to(self.plan.workspace, target_is_directory=True)
        self.assertIsNone(Engine(replace(self.plan, workspace=link), self.host).read())
        candidate = self.plan.workspace / slot_name(FIRST, "workbench")
        outside = self.directory / "untouched"
        outside.write_bytes(b"preserve")
        candidate.symlink_to(outside)
        self.assertEqual(self.engine.step().status, "REJECTED")
        self.assertEqual(outside.read_bytes(), b"preserve")
        self.assertTrue(candidate.is_symlink())
        self.assertEqual(self.engine.read(), BASE)

    def test_reject_hard_links_fifo_and_unexpected_file_permissions(self):
        self.enroll()
        active = self.plan.workspace / slot_name(BASE, "workbench")
        link = self.directory / "outside"
        os.link(active, link)
        self.assertIsNone(self.engine.read())
        link.unlink()
        active.chmod(0o644)
        self.assertIsNone(self.engine.read())
        active.unlink()
        os.mkfifo(active, 0o600)
        self.assertIsNone(self.engine.read())

    def test_directory_swap_is_detected_before_commit(self):
        self.enroll()
        def swap(point):
            if point == "RESERVE:before":
                self.plan.workspace.rename(self.directory / "original")
                self.plan.workspace.mkdir(0o700)
        self.assertEqual(Engine(self.plan, self.host, checkpoint=swap).step().status, "UNKNOWN")
        self.assertEqual(list(self.plan.workspace.iterdir()), [])
        self.assertIsNone(self.engine.read())
