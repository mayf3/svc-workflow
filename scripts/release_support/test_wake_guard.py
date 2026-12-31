import json
import subprocess
import unittest
from unittest.mock import Mock

import wake_guard as guard


class Containment(unittest.TestCase):
    def test_nonempty_complete_or_frozen_is_permitted(self):
        for counts in ([1, 1, 0, 1], [2, 1, 1, 2], [0, 0, 0, 0]):
            rows = counts + [counts[0], 1, "on", "f" * 64]
            self.assertEqual(guard.inventory(lambda _: json.dumps(rows)), (counts, "f" * 64))

    def test_missing_checks_and_unpaired_rows_denied(self):
        for idx, bad in ((0, 0), (1, -1), (2, True), (3, 2), (4, 0), (5, 0),
                         (6, "off"), (7, "bad")):
            row = [1, 1, 0, 1, 1, 1, "on", "f" * 64]
            row[idx] = bad
            with self.subTest(idx=idx), self.assertRaises(ValueError):
                guard.inventory(lambda _: json.dumps(row))

    def test_row_replacement_not_hidden_by_equal_counts(self):
        self.assertNotEqual(guard.seal("snapshot", ([1, 1, 0, 1], "f" * 64)),
                            guard.seal("snapshot", ([1, 1, 0, 1], "e" * 64)))

    def test_stop_and_lost_acknowledgement_both_allow_exactly_one_forward_action(self):
        for err in (None, OSError(), subprocess.TimeoutExpired("stop", 1),
                    subprocess.CalledProcessError(1, "stop")):
            request = Mock(side_effect=err)
            free = Mock(side_effect=[False, True, OSError(), True, True])
            self.assertEqual(guard.stop_confirmed(request, free, pause=lambda _: None),
                             "confirmed_after_error")
            request.assert_called_once_with()
            self.assertEqual(free.call_count, 5)
        self.assertEqual(guard.stop_confirmed(lambda: None, lambda: True, pause=lambda _: None), "confirmed")

    def test_uncertain_stop_is_not_retried(self):
        for state in (False, None, 1, OSError()):
            request = Mock(side_effect=subprocess.TimeoutExpired("stop", 1))
            with self.assertRaises(TimeoutError):
                guard.stop_confirmed(request, Mock(side_effect=[True, state]), timeout=1,
                                     monotonic=iter([0, 0, 1]).__next__, pause=lambda _: None)
            request.assert_called_once_with()


class ReleaseHistory(unittest.TestCase):
    def setUp(self):
        import hashlib
        import uuid
        import datetime

        def when(n):
            return datetime.datetime.fromtimestamp(n, datetime.timezone.utc).isoformat()

        self.raw = b'{"anchor":true}\n'
        a = dict(source="1"*40, artifact="a"*64, migration="0054", migrations="f"*64,
                 ledger=hashlib.sha256(self.raw).hexdigest(), pid=10, started=1,
                 plistSha256="e"*64, envSha256="b"*64, crossWake=False, followup=False)
        shared = dict(launchctlTarget="realm/service", otherRealmState="absent",
                      actor="installer", authRef="approved", osUser="operator",
                      migrationMaxVersion=a["migration"], migrationBundleDigest=a["migrations"])
        self.plan = dict(anchor=a, core=20, observedAt=when(1), release=shared, prefixBytes=len(self.raw),
                         executable="/service", steps=[])
        self.evidence = []
        for i, (source, binary) in enumerate((("2"*40, "b"*64), ("1"*40, "a"*64))):
            token = str(uuid.uuid4())
            step = dict(attemptId=token, source=source, artifact=binary)
            self.plan["steps"].append(step)
            pre = dict(core=20, keys="e"*64, visits="3"*64, retained=dict(originals="4"*64, count=1, custody=1, effects=1, submitted=1))
            intent = dict(at=when(i*10+2), before=a, attemptId=token, core=20, pre=pre, step=step)
            row = dict(shared, deployedAt=when(i*10+3), sourceSha=source, attemptId=token,
                       previousArtifactSha256=a["artifact"], targetPreimageSha256=a["artifact"],
                       artifactSha256=binary, verification=dict(healthz="200",readyz="200",
                       authHttpStatus="401",runningBinaryPath="/service"))
            self.raw += json.dumps(row,indent=2).encode()+b"\n"
            a = dict(a, pid=i+11, started=i*10+4, source=source, artifact=binary,
                     ledger=hashlib.sha256(self.raw).hexdigest())
            proof = dict(readAt=when(i*10+5), after=a, core=20, verified=True, oldExited=True,
                         attemptId=token, startSha256=guard.receipt_digest(intent), post=pre)
            self.evidence.append([intent,proof])
        self.evidence = json.loads(json.dumps(self.evidence))

    def test_both_directions_preserve_an_existing_off_anchor(self):
        for n, pid in enumerate([10,11,12]):
            length = self.plan["prefixBytes"] if not n else (
                self.raw.index(b"\n{",self.plan["prefixBytes"])+1 if n==1 else len(self.raw))
            live = guard.verify_off_history(self.raw[:length],self.plan,self.evidence[:n],now=16)
            self.assertEqual(live["pid"], pid)
            self.assertIs(live["crossWake"], False)

    def test_reject_old_pid_unexplained_restart_and_misbound_receipts(self):
        for k, value in (("pid",10),("pid",20),("started",3),("artifact","e"*64),("ledger","f"*64),
                         ("plistSha256","1"*64),("envSha256","1"*64),("crossWake",True),("followup",0)):
            with self.subTest(k=k), unittest.mock.patch.dict(self.evidence[1][1]["after"],{k:value}):
                with self.assertRaises(ValueError):
                    guard.verify_off_history(self.raw,self.plan,self.evidence,now=16)
        for k, value in (("core",30),("verified",1),("oldExited",False),("post",{}),("startSha256","a"*64)):
            with self.subTest(k=k), unittest.mock.patch.dict(self.evidence[1][1],{k:value}):
                with self.assertRaises(ValueError):
                    guard.verify_off_history(self.raw,self.plan,self.evidence,now=16)

    def test_no_half_deploy_forged_history_or_swapped_realm(self):
        for data in (self.raw.replace(b"true",b"false"), self.raw+b"{}",
                     self.raw.replace(b"realm/",b"else/"), self.raw.replace(b"0054",b"0053"),
                     self.raw.replace(b'"readyz": "200"',b'"readyz": "500"'), self.raw.replace(b"\n{",b'\n{"actor":"x",',1)):
            with self.assertRaises(ValueError):
                guard.verify_off_history(data,self.plan,self.evidence,now=16)
        with self.assertRaises(ValueError):
            guard.verify_off_history(self.raw,self.plan,self.evidence[:1],now=16)
