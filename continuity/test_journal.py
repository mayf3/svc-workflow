"""Actual independent interpreters, process death and raw store rollback controls."""

from __future__ import annotations

import hashlib
import json
import multiprocessing as mp
import os
import signal
import sqlite3
from dataclasses import replace

from continuity.bundle import SLOTS
from continuity.engine import Engine, digest
from continuity.test_engine import BASE, FIRST, OTHER, ROOT, Fixture, LocalCase, install, raw

SPAWN = mp.get_context("spawn")


def die_at(plan, phase, point):
    def interrupt(name):
        if name == f"{phase}:{point}":
            os.kill(os.getpid(), signal.SIGKILL)
    host = Fixture(plan)
    engine = Engine(plan, host, checkpoint=interrupt)
    if phase in ("ENROLL", "BASE_SLOT"):
        engine.enroll()
    else:
        host.grant = replace(host.grant, first=False)
        if phase in ("REJECT", "ROLLBACK", "RESTORE"):
            host.reject.add("POST")
        if phase == "FINISH":
            host.facts.clear()
        engine.step()


def compete(plan, pipe):
    host = Fixture(plan)
    host.grant = replace(host.grant, first=False)
    engine = Engine(plan, host)
    pipe.send("ready")
    pipe.recv()
    result = engine.step()
    pipe.send((result.status, result.intent, result.remaining))
    pipe.close()


class JournalTests(LocalCase):
    def test_two_interpreters_compete_for_the_same_original(self):
        self.enroll()
        pairs = [SPAWN.Pipe() for _ in range(2)]
        workers = [SPAWN.Process(target=compete, args=(self.plan, child)) for _, child in pairs]
        try:
            for worker in workers:
                worker.start()
            for pipe, child in pairs:
                child.close()
                self.assertTrue(pipe.poll(20))
                self.assertEqual(pipe.recv(), "ready")
            for pipe, _ in pairs:
                pipe.send("go")
            answers = []
            for pipe, _ in pairs:
                self.assertTrue(pipe.poll(20))
                answers.append(pipe.recv())
            for worker in workers:
                worker.join(20)
                self.assertEqual(worker.exitcode, 0)
            self.assertCountEqual([a[0] for a in answers], ["REPAIRED", "BLOCKED"])
            self.assertEqual({a[2] for a in answers}, {2})
            state, audit = raw(self.plan)
            self.assertEqual(state["generation"], 1)
            self.assertEqual([x[1] for x in audit].count("RESERVE"), 1)
            self.assertEqual([x[1] for x in audit].count("ACCEPT"), 1)
        finally:
            for pipe, child in pairs:
                pipe.close()
                child.close()
            for worker in workers:
                if worker.is_alive():
                    worker.kill()
                    worker.join(10)

    def kill(self, plan, phase, point):
        worker = SPAWN.Process(target=die_at, args=(plan, phase, point))
        worker.start()
        worker.join(20)
        if worker.is_alive():
            worker.kill()
            worker.join(10)
            self.fail("worker did not reach checkpoint")
        self.assertEqual(worker.exitcode, -signal.SIGKILL)

    def test_sigkill_each_synced_slot_and_initial_clock(self):
        for phase in ("BASE_SLOT", "SLOT"):
            for index, slot in enumerate(SLOTS):
                with self.subTest(phase=phase, slot=slot):
                    plan = install(self.directory / f"{phase}-{slot}")
                    host = Fixture(plan)
                    if phase == "SLOT":
                        self.assertEqual(Engine(plan, host).enroll().status, "ENROLLED")
                        host.grant = replace(host.grant, first=False)
                    self.kill(plan, phase, slot)
                    count = index + 1 + (4 if phase == "SLOT" else 0)
                    self.assertEqual(len(list(plan.workspace.glob("slot-*"))), count)
                    restart = Engine(plan, host)
                    self.assertIsNone(restart.read())
                    if phase == "BASE_SLOT":
                        self.assertEqual(restart.enroll().status, "ENROLLED")
                        self.assertEqual(restart.read(), BASE)
                    else:
                        before = restart.latest()
                        result = restart.step()
                        self.assertEqual((result.intent, result.remaining), (before.intent, 2))
                        self.assertEqual(result.status, "REPAIRED")
                        self.assertEqual(restart.read(), FIRST)
        self.kill(self.plan, "ENROLL", "clock")
        self.assertEqual(self.engine.read(), BASE)
        self.assertEqual(self.engine.status().revision, 1)

    def test_sigkill_every_transaction_boundary(self):
        phases = ("ENROLL", "RESERVE", "STAGE", "SWITCH", "ACCEPT",
                  "REJECT", "ROLLBACK", "RESTORE", "FINISH")
        for phase in phases:
            for point in ("before", "prepare", "commit", "seal"):
                with self.subTest(phase=phase, point=point):
                    parent = self.directory / f"{phase}-{point}"
                    plan = install(parent, roots=(ROOT, OTHER))
                    host = Fixture(plan)
                    if phase != "ENROLL":
                        self.assertEqual(Engine(plan, host).enroll().status, "ENROLLED")
                        host.grant = replace(host.grant, first=False)
                    self.kill(plan, phase, point)
                    recovered = Engine(plan, host)
                    if phase == "ENROLL":
                        if point == "before":
                            self.assertEqual(recovered.enroll().status, "ENROLLED")
                        self.assertEqual(recovered.read(), BASE)
                        self.assertEqual(len(raw(plan)[1]), 1)
                        continue
                    if phase == "FINISH":
                        host.facts.clear()
                        if point == "before":
                            self.assertEqual(recovered.step().reason, "UNAVAILABLE")
                        self.assertEqual(recovered.read(), BASE)
                        state, audit = raw(plan)
                        self.assertEqual((state["frontier"], len(audit)), (1, 2))
                        continue
                    restore = phase in ("REJECT", "ROLLBACK", "RESTORE")
                    if restore:
                        host.reject.add("POST")
                    first_read = recovered.read()
                    self.assertIn(first_read, (None, BASE, FIRST))
                    state, _ = raw(plan)
                    if state["pending"]:
                        self.assertIsNone(first_read)
                        intent = state["pending"]["intent"]
                        self.assertEqual(recovered.latest().intent, intent)
                    else:
                        intent = state["last"]
                    if intent is None or state["pending"]:
                        result = recovered.step()
                    else:
                        result = recovered.lookup(intent)
                    self.assertEqual(result.status, "RESTORED" if restore else "REPAIRED")
                    if intent:
                        self.assertEqual(result.intent, intent)
                    self.assertEqual(recovered.read(), BASE if restore else FIRST)
                    self.assertEqual((result.remaining, result.generation), (2, 2 if restore else 1))
                    state, audit = raw(plan)
                    self.assertEqual(state["frontier"], 1)
                    self.assertEqual(state["roots"][OTHER.key]["remaining"], 3)
                    self.assertEqual(state["roots"][ROOT.key]["remaining"], 2)
                    self.assertEqual([x[1] for x in audit].count("RESERVE"), 1)
                    self.assertEqual({x[2]["intent"] for x in audit[1:]}, {result.intent})
                    self.assertEqual(recovered.latest(), result)

    def test_old_corrupt_missing_or_unknown_format_never_reinitializes(self):
        self.enroll()
        path = self.plan.workspace / "journal.sqlite"
        backup = path.read_bytes()
        self.assertEqual(self.engine.step().status, "REPAIRED")
        image = path.read_bytes()
        self.host.grant = replace(self.host.grant, first=True)
        for data in (backup, image[:-1], b"not a database", None):
            with self.subTest(length=len(data) if data else None):
                path.unlink()
                if data is not None:
                    path.write_bytes(data)
                    path.chmod(0o400)
                self.assertEqual(self.engine.enroll().status, "UNKNOWN")
                self.assertEqual(self.engine.step().status, "UNKNOWN")
                self.assertIsNone(self.engine.read())
                self.assertEqual(path.exists(), data is not None)

    def test_lost_or_conflicting_witness_is_not_an_empty_ledger(self):
        self.enroll()
        seal = self.plan.authority / "highwater"
        old = seal.read_bytes()
        self.assertEqual(self.engine.step().status, "REPAIRED")
        self.host.grant = replace(self.host.grant, first=True)
        for data in (old, b"{}", None):
            seal.unlink()
            if data is not None:
                seal.write_bytes(data)
                seal.chmod(0o400)
            self.assertIsNone(self.engine.read())
            self.assertEqual(self.engine.enroll().status, "UNKNOWN")

    def test_missing_independent_clock_never_resumes_from_older_time(self):
        self.enroll()
        self.host.grant = replace(self.host.grant, now=20)
        self.assertEqual(self.engine.status().status, "READY")
        (self.plan.authority / "observed").unlink()
        self.host.grant = replace(self.host.grant, now=11)
        self.assertEqual(self.engine.step().status, "UNKNOWN")
        self.assertFalse((self.plan.authority / "observed").exists())

    def test_multiple_open_boundaries_do_not_even_advance_the_seal(self):
        self.enroll()
        self.kill(self.plan, "RESERVE", "prepare")
        seal = self.plan.authority / "highwater"
        before = seal.read_bytes()
        extra = self.plan.authority / "commit-3"
        extra.write_bytes((self.plan.authority / "commit-2").read_bytes())
        extra.chmod(0o400)
        self.assertEqual(self.engine.step().status, "UNKNOWN")
        self.assertEqual(seal.read_bytes(), before)
        self.assertEqual(len(raw(self.plan)[1]), 1)

    def test_even_a_witnessed_newer_schema_is_not_downgraded(self):
        self.enroll()
        journal = self.plan.workspace / "journal.sqlite"
        with sqlite3.connect(":memory:") as future:
            future.deserialize(journal.read_bytes())
            future.execute("PRAGMA user_version=2")
            image = future.serialize()
        future.close()
        journal.unlink()
        journal.write_bytes(image)
        journal.chmod(0o400)
        # Isolated simulated future writer. Its image matches the independent
        # seals, so this control exercises the schema guard, not the file hash.
        for name in ("highwater", "commit-1"):
            path = self.plan.authority / name
            marker = json.loads(path.read_bytes())
            marker["record"]["image"] = hashlib.sha256(image).hexdigest()
            marker["proof"] = digest("witness-v1", marker["record"])
            path.unlink()
            path.write_bytes(json.dumps(marker, sort_keys=True, separators=(",", ":")).encode())
            path.chmod(0o400)
        self.assertEqual(self.engine.step().status, "UNKNOWN")
        self.assertIsNone(self.engine.read())
        self.assertEqual(image, journal.read_bytes())

    def test_prepared_successor_loss_quarantines_without_spending_twice(self):
        self.enroll()
        self.kill(self.plan, "RESERVE", "prepare")
        (self.plan.workspace / "journal.next").unlink()
        self.assertEqual(self.engine.step().status, "UNKNOWN")
        self.assertIsNone(self.engine.read())
        self.assertEqual(len(raw(self.plan)[1]), 1)
        marker = json.loads((self.plan.authority / "commit-2").read_bytes())
        self.assertEqual(marker["record"]["phase"], "RESERVE")
        self.assertFalse((self.plan.authority / "commit-3").exists())

    def test_prepared_state_requires_current_time_and_recovery_authority(self):
        self.enroll()
        self.kill(self.plan, "SWITCH", "prepare")
        self.host.grant = replace(self.host.grant, now=9)
        self.assertEqual(self.engine.step().status, "DENIED")
        self.assertEqual(raw(self.plan)[0]["generation"], 0)
        self.host.grant = replace(self.host.grant, now=10)
        self.host.denied.add("RECOVER")
        self.assertEqual(self.engine.step().status, "DENIED")
        self.assertEqual(raw(self.plan)[0]["generation"], 0)
        self.host.denied.clear()
        self.assertEqual(self.engine.step().status, "REPAIRED")
