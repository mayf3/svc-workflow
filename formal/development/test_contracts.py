"""Negative controls for the local boundaries. No model-generated answer is installed here."""
from dataclasses import replace
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import os
import subprocess as sp
import sys
import time
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import challenge  # noqa: E402
import host  # noqa: E402
import pure  # noqa: E402
from ledger import (Journal, Permit, Refused, Route, authorize, batch, disposition,  # noqa: E402
                    initialize, read, recovery, regular, release_file, seal, store)


class Contract(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory(dir=host.HERE.parents[1] / "target")
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.grant = Permit("plan", "instance/visit/case/epoch", "domain", "processor",
                            time.time_ns() + 60 * 10**9)
        self.old, self.new = seal("A"), seal("B")
        self.head = initialize(self.dir, self.grant, self.old)
        self.now = self.grant
        self.j = Journal(self.dir, self.grant, lambda: self.now)

    def test_authority_at_use(self):
        self.j.access(self.head)
        for attr, stale in [("actor", "human"), ("domain", "alien"), ("enabled", False),
                            ("root", "instance/visit/case"), ("plan", "other"), ("audit", False),
                            ("expires", 0)]:
            self.now = replace(self.grant, **{attr: stale})
            with self.assertRaises(Refused):
                self.j.access(self.head, "reserve", self.new)
        self.assertRaises(Refused, authorize, self.grant, self.grant.expires, self.grant)
        self.assertRaises(Refused, authorize, self.grant, 0, None)

    def test_revoke_at_commit(self):
        states = iter([self.grant, replace(self.grant, enabled=False)])
        with self.assertRaises(Refused):
            Journal(self.dir, self.grant, lambda: next(states)).access(self.head, "reserve", self.new)
        self.assertEqual(self.j.access(self.head)["seq"], 0)

    def test_reservation_loss(self):
        before = self.j.access(self.head)
        pending = self.j.access(self.head, "reserve", self.new)
        # Lost ACK. Prior head cannot grant again, even to the same intent.
        self.assertRaises(Refused, self.j.access, self.head, "reserve", self.new)
        self.assertRaises(Refused, self.j.access, seal(pending), "reserve", self.old)
        self.assertRaises(Refused, self.j.access, seal(pending), "settle", self.new)
        self.assertRaises(Refused, self.j.access, seal(pending), "settle", self.old, observed=True)
        for bad in [None, "a", True, "0" * 64]:
            self.assertRaises(Refused, self.j.access, seal(pending), "settle", self.new,
                              observed=True, evidence=bad)
        settled = self.j.access(seal(pending), "settle", self.new, observed=True,
                                evidence=seal(["readback", self.new]))
        self.assertRaises(Refused, self.j.access, seal(settled), "reserve", self.new)
        store(self.dir / "journal", before, replace=True)
        self.assertRaises(Refused, self.j.access, seal(settled))
        self.assertRaises(Refused, initialize, self.dir, self.grant, self.old)

    def test_process_race(self):
        env = host.environment(self.dir)
        env["VALID_UNTIL"] = str(self.grant.expires)
        cmd = [sys.executable, "-ISB", __file__, "race", str(self.dir), self.head]
        procs = [sp.Popen([*cmd, str(i)], cwd=self.dir, env=env, stdin=sp.DEVNULL) for i in range(2)]
        self.assertEqual(sorted(p.wait(timeout=10) for p in procs), [0, 42])
        current = read(self.dir / "journal")
        self.assertEqual((len(current["spends"]), current["seq"]), (1, 1))

    def test_hidden_or_duplicate_writer(self):
        self.assertEqual(recovery(True, True, True, True, False, False), Route.ATTACH)
        self.assertEqual(recovery(True, True, True, False, True, False), Route.CONSUME)
        for bits in [(True, True, False, False, False, True),
                     (True, True, True, False, False, False),
                     (False, True, True, True, False, False),
                     (True, True, True, False, True, True),
                     (True, None, True, False, False, True)]:
            self.assertEqual(recovery(*bits), Route.HOLD)

    def test_recovery_without_reopening(self):
        trial = self.j.access(self.head, "trial", self.new, checked=self.new, prior=self.old)
        self.assertRaises(Refused, self.j.access, seal(trial), "restore", self.old)
        restored = self.j.access(seal(trial), "restore", self.old, compatible=self.old)
        self.assertGreater(restored["high"], trial["high"])
        for head in [seal(trial), seal(restored)]:
            self.assertRaises(Refused, self.j.access, head, "publish", self.new,
                              generation=trial["high"], verified=self.new)
        trial2 = self.j.access(seal(restored), "trial", self.new, checked=self.new, prior=self.old)
        self.assertRaises(Refused, self.j.access, seal(trial2), "publish", self.new,
                          generation=trial["high"], verified=self.new)

    def test_evidence_boundaries(self):
        target = self.dir / "journal"
        link = self.dir / "hidden"
        link.symlink_to(target)
        self.assertRaises(OSError, read, link)
        self.assertRaises(Refused, release_file, self.dir, "../journal")
        self.assertRaises(Refused, regular, self.dir, os.O_RDONLY)
        store(self.dir / self.new, dict(code="swapped"))
        self.assertRaises(Refused, release_file, self.dir, self.new)
        target.unlink()
        self.assertRaises(FileNotFoundError, self.j.access, self.head)

    def test_unambiguous_readback(self):
        from checks import exact, ordered
        from ledger import decode
        for text in [b'{"code":1,"code":0}', b'{"next":{"pid":1,"pid":12}}', b'[NaN]', b'Infinity']:
            self.assertRaises(Refused, decode, text)
        for value in [False, 0.0, "0", None]:
            self.assertRaises(Refused, exact, {"code": value}, {"code": 0}, "typed")
        ordered([1, 2, 3])
        for ticks in [[1, 2, 2], [1, 2, 1], [0, 1], [True, 2], [1, 2.0]]:
            self.assertRaises(Refused, ordered, ticks)

    def test_engine_reconstruction(self):
        from ledger import sha
        data = dict(writer=7, prompt=b"in", argv=["example"], output=b"out", diagnostic=b"log",
                    previous=99, until=200)
        start = dict(pid=82, writer=7, time=101, input=sha(b"in"), command=seal(data["argv"]))
        end = dict(code=0, hash=sha(b"out"), log=sha(b"log"), at=112)
        self.assertEqual(host.engine_record(start, end, **data), 112)
        self.assertEqual(host.engine_record(dict(start, time=113), dict(end, at=114),
                                            **dict(data, previous=112)), 114)
        for time_start, time_end in [(112, 112), (101, 100), (101.0, 112), (99, 105), (101, 200)]:
            self.assertRaises(Refused, host.engine_record, dict(start, time=time_start),
                              dict(end, at=time_end), **data)
        for field, bad in [("code", False), ("log", sha(b"substitute")), ("hash", sha(b"other"))]:
            self.assertRaises(Refused, host.engine_record, start, {**end, field: bad}, **data)

    def test_development_after_handshake(self):
        from checks import controller_time, lifecycle, ordered_windows, window
        start = dict(started_at="1970-01-01T00:00:00.001000+00:00",
                     handshake_at="1970-01-01T00:00:00.003000+00:00",
                     running_at="1970-01-01T00:00:00.003001+00:00")
        final = dict(start, handshake_at="1970-01-01T00:00:00.005000+00:00",
                     finished_at="1970-01-01T00:00:00.005001+00:00")
        engines = [(4_000_000, 4_100_000), (4_200_000, 4_300_000)]
        first, proof = dict(time=4_010_000), dict(at=4_020_000)
        trail = [first, proof, dict(time=4_030_000), dict(time=4_040_000), dict(time=6_000_000)]
        lifecycle(1, 2, 3, start, 2, final, engines, *trail)
        for base, turn, spans in [
            (4_000_001, 2, engines), (2, 0, engines), (2, 3, engines),
            (2, 2, [(1, 4_100_000)]), (2, 2, [(3_001_999, 4_100_000)]),
            (2, 2, [engines[0], (5_100_000, 5_200_000)]),
            (2, 2, [engines[0], (4_099_999, 4_100_001)])]:
            self.assertRaises(Refused, lifecycle, 1, base, 3, start, turn, final, spans, *trail)
        ordered_windows([window(1, 1000), window(2000)])
        self.assertRaises(Refused, ordered_windows, [window(1, 1000), window(1999)])
        for bad in [None, "not a date", "1970-01-01T00:00:00", "1970-01-01T00:00:01+01:00"]:
            self.assertRaises(Refused, controller_time, bad)

    def test_offline_reproduction(self):
        from controls import match_archive
        plan = dict(created=1, expires=100)
        version = dict(plan=seal(plan), postgres="160016")
        absent, result = dict(witness=72), dict(reviewPid=103, submissions=1)
        controls = dict(total=3, incorrect=[])
        end = dict(plan=seal(plan), version="160016", elapsedNs=14, workerExit=0, at=15,
                   result=dict(result, reviewPid=72), disposition="ISOLATED_NATIVE_ACCEPTANCE")
        args = [version, plan, absent, result, controls]
        match_archive(end, controls, *args)
        for key, val in [("at", 16), ("version", "170000"), ("workerExit", False),
                         ("result", result), ("result", dict(result, reviewPid=72, submissions=2))]:
            self.assertRaises(Refused, match_archive, {**end, key: val}, controls, *args)
        self.assertRaises(Refused, match_archive, end, dict(controls, total=1), *args)

    def test_negative_catalog(self):
        cases, goal = challenge.stock.fixtures(8)
        old = challenge.prove_gap(cases, goal)
        self.assertTrue(old["hits"])
        self.assertRaises(Refused, challenge.miss, old, cases, goal)
        self.assertRaises(Refused, challenge.prove_gap, cases, goal, stop=2)
        self.assertRaises(Refused, challenge.prove_gap, cases, [])
        layout = challenge.schema(0)
        wrapped = [challenge.encode(layout, r) for r in cases]
        miss = challenge.prove_gap(wrapped, goal)
        challenge.miss(miss, wrapped, goal)
        miss["results"][-1] = miss["results"][0]
        self.assertRaises(Refused, challenge.miss, miss, wrapped, goal)

    def test_forbid_side_effects_and_constants(self):
        for value in ["0", "'done'", "open('result')", "row.keys()", "row['x'].data",
                      "row['a']['b']['c']['d']", "row[0]", "row[row['name']]", "[]"]:
            src = "def decode(row):\n    return {" + ",".join(f"{k!r}:{value}" for k in pure.KEYS) + "}"
            self.assertRaises(Refused, pure.verify, src.encode())
        for text in ["", "pass", "def decode(row): return {}", "import sys",
                     "@decorator\ndef decode(row): return row", "x" * 2200]:
            self.assertRaises(Refused, pure.verify, text.encode())

    def test_batch_and_person(self):
        self.assertTrue(batch(["a", "b"], {"a": True, "b": True}))
        for roots, checks in [([], {}), (["a", "a"], {"a": True}), (["aa"], {"a": True}),
                              (["a", "b"], {"a": True}), (["a"], {"a": 1}), (["a"], {"a": None})]:
            self.assertFalse(batch(roots, checks))
        for bits in range(8):
            obs = dict(required=bool(bits & 1), personal=bool(bits & 2), alternative=bool(bits & 4))
            self.assertEqual(disposition(**obs), "PERSON" if bits == 3 else "OPEN")
        self.assertEqual(disposition(required=True, personal=True, alternative=None), "OPEN")

    def test_byte_exact_prompt(self):
        import developer
        from ledger import pack
        for i in range(32):
            layout = challenge.schema(i)
            self.assertEqual(layout, json.loads(pack(layout)))
            original = challenge.examples(layout)
            stored = json.loads(pack(original))
            self.assertEqual(original, stored)
            self.assertNotEqual(repr(original), repr(stored))
            for attempt in range(developer.BUDGET):
                expected = developer.question(stored, attempt, "syntax")
                self.assertEqual(developer.question(original, attempt, "syntax"), expected)
                changed = json.loads(pack(original))
                changed[0]["input"]["classification"] = "REVOKED"
                self.assertNotEqual(developer.question(changed, attempt, "syntax"), expected)

    def test_readback_driven_by_observations(self):
        from mission import native_until_readback
        for mode, tape, count, ok in [
                ("continue", [0, 78], 1, True), ("continue", [74, 0], 2, True),
                ("continue", [78, 74, 0], 3, True), ("upgrade", [0], 1, True),
                ("take", [73, 73, 0], 2, False), ("upgrade", [73, 0], 1, False),
                ("continue", [-9, 0], 1, False), ("take", [False], 1, False)]:
            observed = []

            def invoke(verb, values=tape, history=observed):
                history.append(verb)
                return dict(mode=verb, status=values[len(history)-1])

            if ok:
                self.assertEqual(len(native_until_readback(mode, invoke)), count)
            else:
                self.assertRaises(Refused, native_until_readback, mode, invoke)
            self.assertEqual(observed, [mode] * count)

    def test_both_native_services(self):
        self.assertEqual(host.service_ports([55121, 55122]),
                         {"M503B_STUB_PORT_2": "55121", "M503B_STUB_PORT_3": "55122"})
        for broken in [[], [55121], [55121, 55121], [55121, 0], [55439, 55122],
                       [55121, 65536], [55121, True]]:
            self.assertRaises(Refused, host.service_ports, broken)

    def test_real_probe_boundary(self):
        row = self.dir / "releases"
        row.mkdir(mode=0o700)
        old = challenge.materialize(row, challenge.stock.broken(), b"")
        store(self.dir / "plan", dict(created=1, expires=self.grant.expires, permission="isolated-only"))
        store(self.dir / "challenge", {})
        report = host.probe(self.dir, "old", "previous", old, 0)
        self.assertEqual(report["compatible"], old)


if __name__ == "__main__":
    os.umask(0o077)
    if sys.argv[1:2] == ["race"]:
        p = Permit("plan", "instance/visit/case/epoch", "domain", "processor", int(os.environ["VALID_UNTIL"]))
        try:
            Journal(Path(sys.argv[2]), p, lambda: p).access(sys.argv[3], "reserve", seal(sys.argv[4]))
        except Refused as error:
            if str(error) == "stale head":
                sys.exit(42)
            raise
    else:
        unittest.main()
