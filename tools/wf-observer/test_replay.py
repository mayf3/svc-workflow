"""Synthetic WAL through the same parser and pinned Core reducer used by the CLI."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from uuid import UUID

from analytics import analyze, expected_attempt
from ledger import read_ledger
from replay import ReplayUnavailable
from test_observer import sample


def uid(i):
    return str(UUID(int=i, version=4))


VISIT = uid(1)
IDS = dict(nodeVisitId=VISIT, dispatchIntentId=uid(2), workflowInstanceId=uid(3), ownerPrincipalId=uid(4))


def snapshot():
    return sample(visit=VISIT, root=uid(3), owner=uid(4), intent=uid(2))


def event(kind, at, **fields):
    return dict(kind=kind, atMs=at, nodeVisitId=VISIT, **fields)


def plan(n, version, **fields):
    return dict(
        IDS,
        kind="attempt_planned",
        atMs=100 * n,
        generation=n,
        attemptId=expected_attempt(VISIT, n),
        preDeliveryWorkflowStateVersion=version,
        deliveryProtocol="write_ahead_v1",
        **fields,
    )


def delivered(n, version):
    return [
        event("delivery_started", 100 * n + 1),
        event(
            "run_delivered",
            100 * n + 2,
            agentId="agt_demo",
            requestId=expected_attempt(VISIT, n),
            workflowStateVersionAtDispatch=version,
            sessionId="main",
        ),
    ]


def ended(n):
    return event("reconciled", 100 * n + 4, verdict="NEEDS_REVIEW", judgment="run_ended_no_submission")


def owner(n, case):
    version = 2 * n - 1
    previous = expected_attempt(VISIT, n - 1)
    evidence = dict(
        IDS,
        activationState="ACTIVE",
        workflowStateVersion=version,
        assistanceCaseId=uid(case),
        requestEventSequence=version - 1,
        resolutionEventSequence=version,
        requesterPrincipalId=uid(4),
        resolverPrincipalId=uid(7),
        ingress="assignee",
        reason=None,
        lastAttemptId=None,
    )
    return plan(
        n,
        version,
        previousAttemptId=previous,
        retryReason="owner_assistance_resolved",
        assistanceResume=evidence,
    )


def stale():
    return [
        event("stale_superseded", 110, observedWorkflowStateVersion=1),
        plan(2, 1, retryReason="stale_no_progress"),
    ]


FIRST = [plan(1, 1), *delivered(1, 1)]


class TestReplay(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.wal = Path(tmp.name).resolve() / "wal"

    def write(self, events):
        self.wal.write_text("".join(json.dumps(e) + "\n" for e in events))
        return read_ledger(self.wal, {VISIT})

    def test_pinned_source_is_required(self):
        rows = self.write(FIRST + stale())
        with patch.dict(os.environ, {"WF_CORE_ROOT": ""}), self.assertRaises(ReplayUnavailable):
            analyze(snapshot(), rows)
        with (
            patch.dict(os.environ, {"WF_CORE_ROOT": str(self.wal.parent)}),
            self.assertRaises(ReplayUnavailable),
        ):
            analyze(snapshot(), rows)

    def test_projection_omits_payload(self):
        row = event("progress_checkpoint", 105, checkpoint={"note": "unexported"}, reason="unexported")
        self.assertNotIn("unexported", str(self.write([row])))

    @unittest.skipUnless(os.getenv("WF_CORE_ROOT"), "set WF_CORE_ROOT to the pinned local Core copy")
    def test_native_replay(self):
        for prefix in (FIRST, FIRST + [ended(1)]):
            r = analyze(snapshot(), self.write(prefix + stale()), timelines=True)
            self.assertEqual(r["totals"]["retries"], 1)
            self.assertEqual(
                [a["generation"] for a in r["timelines"][0]["visits"][0]["attempts"]], [1, 2]
            )
        path = FIRST + [ended(1), owner(2, 12), *delivered(2, 3), ended(2)]
        r = analyze(snapshot(), self.write(path + [owner(3, 13)]))
        self.assertEqual((r["totals"]["retries"], r["totals"]["owner_resumes"]), (2, 2))
        bad = owner(2, 12)
        bad["assistanceResume"]["extra"] = 1
        wrong = owner(2, 12)
        wrong["assistanceResume"]["requestEventSequence"] = 1
        for events in (
            FIRST + [stale()[1]],
            FIRST + [dict(ended(1), judgment="stale_no_progress"), stale()[1]],
            FIRST + [dict(ended(1), judgment="run_outcome_unknown"), *stale()],
            FIRST + [dict(stale()[0], observedWorkflowStateVersion=2), stale()[1]],
            [FIRST[0], FIRST[2], *stale()],
            FIRST + [owner(2, 12)],
            FIRST + [ended(1), bad],
            FIRST + [ended(1), wrong],
            FIRST + [ended(1), dict(owner(2, 12), previousAttemptId="other")],
            path + [owner(3, 12)],
        ):
            with self.subTest(length=len(events)), self.assertRaisesRegex(ValueError, "RETRY_REPLAY"):
                analyze(snapshot(), self.write(events))

    @unittest.skipUnless(os.getenv("WF_CORE_ROOT"), "set WF_CORE_ROOT to the pinned local Core copy")
    def test_invalid_receipt_blocks_both_kinds_of_retry(self):
        for key in ("agentId", "sessionId"):
            for value in (None, "", "  "):
                run = dict(FIRST[-1])
                if value is None:
                    del run[key]
                else:
                    run[key] = value
                for suffix in (stale(), [ended(1), owner(2, 12)]):
                    with self.subTest(key=key, value=value, reason=suffix[-1]["retryReason"]):
                        with self.assertRaisesRegex(ValueError, "RETRY_REPLAY"):
                            analyze(snapshot(), self.write([*FIRST[:-1], run, *suffix]))

    def test_no_publication_after_unsupported_generation(self):
        self.write(FIRST + [stale()[1]])
        dest = self.wal.parent / "out"
        p = subprocess.run(
            [
                sys.executable,
                "-B",
                Path(__file__).with_name("observe.py"),
                "--wal",
                self.wal,
                "--output",
                dest,
            ],
            input=json.dumps(snapshot()),
            text=True,
            capture_output=True,
        )
        self.assertNotEqual(p.returncode, 0)
        self.assertFalse(dest.exists())
        self.assertNotIn(VISIT, p.stderr + p.stdout)
