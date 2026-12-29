"""Synthetic data only. No database, services or private fixtures required."""

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from jsonschema import Draft202012Validator

from analytics import analyze, expected_attempt
from ledger import read_ledger
from observe import schema

DAY = 86_400_000_000
VISIT = "synthetic-visit"
ATTEMPT = expected_attempt(VISIT, 1)
IDENTITY = dict(
    nodeVisitId=VISIT, workflowInstanceId="demo-root", dispatchIntentId="intent", ownerPrincipalId="owner"
)
PLAN = dict(IDENTITY, kind="attempt_planned", atMs=100, attemptId=ATTEMPT)
RUN = dict(
    kind="run_delivered",
    nodeVisitId=VISIT,
    agentId="agt_demo",
    requestId=ATTEMPT,
    sessionId="demo-session",
    reconciliationHandle="handle",
    atMs=110,
)


def sample(**changes):
    row = dict(
        root="demo-root",
        visit=VISIT,
        intent="intent",
        owner="owner",
        paired=True,
        rank=1,
        version=1,
        template="demo-template",
        node="demo-step",
        recent=True,
        start_us=1000,
        end_us=14 * DAY,
        open=True,
        transitioned=False,
        cancelled=False,
        effect=None,
        nth=1,
        help=[],
        waiting=False,
    )
    row.update(changes)
    return dict(
        days=14,
        cut_us=14 * DAY,
        active_instances=1,
        active_templates=1,
        selected_instances=1,
        population=[
            dict(rank=row["rank"], template=row["template"], version=row["version"], active=1, outside=0)
        ],
        history=[],
        visits=[row],
    )


def read(i, result="still_current", version=1):
    e = dict(
        IDENTITY,
        kind="readback_checked",
        agentId="agt_demo",
        requestId=ATTEMPT,
        expectedAttemptId=ATTEMPT,
        expectedGeneration=1,
        expectedReadbackRevision=i,
        observedAtMs=200 + i,
        atMs=200 + i,
        result=result,
        category="version",
    )
    if result == "still_current":
        e["observationBaseline"] = dict(
            kind="late_current_read",
            source="target_agent_instance_detail",
            version=version,
            observedAtMs=200 + i,
        )
    return e


class TestObserver(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.base = Path(scratch.name).resolve()
        self.wal = self.base / "sample.jsonl"
        self.wal.touch()

    def rows(self, *entries):
        self.wal.write_text("".join(json.dumps(e) + "\n" for e in entries))
        return read_ledger(self.wal, {VISIT})

    def test_schema_no_sealing_or_extra_fields(self):
        Draft202012Validator.check_schema(schema())
        validator = Draft202012Validator(schema())
        r = analyze(sample(), [], timelines=True)
        validator.validate(r)
        self.assertFalse(validator.is_valid(dict(r, body="private")))
        r["evidence"]["trace"] = "VERIFIED_THROUGH_CUT"
        self.assertFalse(validator.is_valid(r))

    def test_empty(self):
        report = analyze(
            dict(
                days=7,
                cut_us=14 * DAY,
                history=[],
                visits=[],
                active_templates=0,
                active_instances=0,
                selected_instances=0,
                population=[],
            ),
            [],
        )
        Draft202012Validator(schema()).validate(report)
        self.assertEqual(report["templates"], [])
        self.assertIsNone(report["totals"]["wait_fraction"])

    def test_archive_only_retains_template_without_task(self):
        d = sample()
        d["visits"] = []
        d["population"][0]["outside"] = 1
        report = analyze(d, [], timelines=True)
        Draft202012Validator(schema()).validate(report)
        t = report["templates"][0]
        self.assertEqual((t["nodes"], t["versions"][0]["nodes"], report["timelines"]), ([], [], []))
        for m in (report["totals"], t["metrics"], t["versions"][0]["metrics"]):
            self.assertEqual((m["active_instances"], m["task_visits"], m["task_us"]), (1, 0, 0))
            self.assertIsNone(m["wait_fraction"])

    def test_mixed_archive_and_task(self):
        d = sample()
        d.update(active_instances=2, selected_instances=2)
        d["population"][0].update(active=2, outside=1)
        report = analyze(d, [], timelines=True)
        t = report["templates"][0]
        self.assertEqual(t["metrics"]["active_instances"], 2)
        self.assertEqual(t["versions"][0]["metrics"]["active_instances"], 2)
        self.assertEqual(t["nodes"][0]["metrics"]["active_instances"], 1)
        self.assertEqual(len(report["timelines"]), 1)

    def test_missing_task_still_stops(self):
        d = sample()
        d["visits"] = []
        with self.assertRaisesRegex(ValueError, "ROOT_COUNT"):
            analyze(d, [])
        d["population"] = []
        with self.assertRaisesRegex(ValueError, "ROOT_COUNT"):
            analyze(d, [])

    def test_readme_passes_unexported_service(self):
        block = Path(__file__).with_name("README.md").read_text().split("```bash\n")[1].split("```")[0]
        # Only stubs are on PATH. A default service must never satisfy this check.
        for command, body in (("psql", 'test "$PGSERVICE" = offline_copy'), ("python3", "exit 0")):
            stub = self.base / command
            stub.write_text("#!/bin/sh\n" + body + "\n")
            stub.chmod(0o700)
        setup = "WF_CUT=x WF_DOMAINS=x WF_WAL=x WF_OUTPUT=x\n"
        for assignment, expected in (("PGSERVICE=offline_copy\n", True), ("", False)):
            result = subprocess.run(
                [shutil.which("bash"), "-c", setup + assignment + block],
                env={"PATH": str(self.base)},
                cwd=self.base,
                capture_output=True,
            )
            self.assertEqual(result.returncode == 0, expected)

    def test_clipped_union_and_wait(self):
        d = sample(
            start_us=-DAY,
            help=[
                [-DAY, 3 * DAY, "RESOLVED"],
                [2 * DAY, 6 * DAY, "VOIDED"],
                [13 * DAY, None, "OWNER_PENDING"],
            ],
        )
        m = analyze(d, [])["totals"]
        self.assertEqual(m["wait_fraction"], 0.5)
        self.assertEqual(m["requests"], 2)
        self.assertEqual(m["stall_at_cut"]["excluded_wait"], 1)
        self.assertIsNone(m["stall_at_cut"]["rate"])

    def test_silent_open_and_missing_duration(self):
        d = sample()
        d["visits"].append(sample(root="silent", visit="older", recent=False, start_us=-DAY)["visits"][0])
        m = analyze(d, [])["totals"]
        self.assertEqual(
            (m["active_instances"], m["stall_at_cut"]["unknown"], m["missing_duration_visits"]), (1, 2, 2)
        )
        self.assertIsNone(m["p90_ms"])
        self.assertIsNone(m["stall_at_cut"]["excluded_dep_outage"])

    def test_return_not_retry(self):
        d = sample(effect="RETURN", nth=2, open=False, transitioned=True, end_us=2000)
        m = analyze(d, [])["totals"]
        self.assertEqual((m["return_reentry_visits"], m["retries"], m["p50_ms"]), (1, 0, 1))
        self.assertEqual(
            analyze(sample(effect="ADVANCE", nth=2), [])["totals"]["return_reentry_visits"], 0
        )

    def test_second_plan_with_ids_but_no_predecessor_is_rejected(self):
        second_id = expected_attempt(VISIT, 2)
        retry = dict(
            PLAN, atMs=300, attemptId=second_id, generation=2, retryReason="owner_assistance_resolved"
        )
        sent = dict(RUN, atMs=310, requestId=second_id)
        checked = dict(
            read(0, "closed"),
            atMs=320,
            observedAtMs=320,
            expectedGeneration=2,
            expectedAttemptId=second_id,
            requestId=second_id,
        )
        wal = self.rows(PLAN, RUN, read(0), retry, sent, checked)
        with self.assertRaises(ValueError):
            analyze(sample(), wal, timelines=True)

    def test_same_version_is_consecutive_only(self):
        denied = dict(read(2, "unavailable"), reason="free text", nested={"prompt": "unused"})
        wal = self.rows(
            PLAN, RUN, read(0), read(1), denied, read(3), read(4, version=2), read(5, "closed")
        )
        self.assertNotIn("free text", str(wal))
        m = analyze(sample(), wal)["totals"]
        self.assertEqual(
            (m["readback_checked"], m["same_version_repeat"], m["other_unavailable"]), (6, 1, 1)
        )

    def test_plan_before_window(self):
        d = sample(start_us=-DAY)
        wal = self.rows(dict(PLAN, atMs=-10), RUN, read(0))
        m = analyze(d, wal)["totals"]
        self.assertEqual((m["plan_covered_visits"], m["plans"], m["readback_checked"]), (1, 0, 1))

    def test_history_contributes_only_readbacks(self):
        d = sample(root="new", visit="current", node="current")
        d["history"] = [
            sample(
                start_us=-DAY, end_us=-1, open=False, transitioned=True, help=[[-10000, -1, "RESOLVED"]]
            )["visits"][0]
        ]
        before = analyze(d, [], timelines=True)

        def late(i, written):
            x = dict(read(i), atMs=written, observedAtMs=-4 + i)
            x["observationBaseline"]["observedAtMs"] = x["observedAtMs"]
            return x

        wal = self.rows(
            dict(PLAN, atMs=-12),
            dict(RUN, atMs=-11),
            late(0, -2),
            late(1, 0),
            late(2, 1),
            late(3, 14 * DAY // 1000),
        )
        after = analyze(d, wal, timelines=True)
        self.assertEqual(before["timelines"], after["timelines"])
        expected = dict(
            before["totals"],
            readback_checked=2,
            still_current=2,
            same_version_repeat=2,
            within_help=2,
            repeat_within_help=2,
        )
        self.assertEqual(after["totals"], expected)
        self.assertEqual(after["templates"][0]["nodes"][1]["metrics"]["task_visits"], 0)
        wal[3]["ownerPrincipalId"] = "wrong"
        with self.assertRaises(ValueError):
            analyze(d, wal)

    def test_historical_readback_must_have_an_open_attempt_and_integer_revision(self):
        d = sample()
        d["history"], d["visits"] = d["visits"], []
        d["population"][0]["outside"] = 1
        with self.assertRaises(ValueError):
            analyze(d, self.rows(PLAN, RUN, read(0, "closed"), read(1, "closed")))
        with self.assertRaises(ValueError):
            analyze(
                d,
                self.rows(
                    dict(PLAN, atMs=-5),
                    dict(RUN, atMs=-4),
                    dict(read(0, "closed"), atMs=-1, observedAtMs=-2),
                    read(1, "closed"),
                ),
            )
        for key, value in (
            ("expectedGeneration", True),
            ("expectedReadbackRevision", False),
            ("observedAtMs", True),
        ):
            with self.subTest(key=key), self.assertRaises(ValueError):
                analyze(d, self.rows(PLAN, RUN, dict(read(0, "closed"), **{key: value})))

    def test_only_archive_with_late_writes(self):
        d = sample()
        d["history"] = d.pop("visits")
        d["visits"] = []
        d["population"][0]["outside"] = 1
        r = analyze(d, self.rows(PLAN, RUN, read(0, "closed")), timelines=True)
        self.assertEqual(r["timelines"], [])
        self.assertEqual(
            (r["totals"]["readback_checked"], r["totals"]["plans"], r["totals"]["task_us"]), (1, 0, 0)
        )
        self.assertEqual(r["templates"][0]["metrics"]["active_instances"], 1)

    def test_pre_window_visits_do_not_inflate_coverage(self):
        d = sample(start_us=-DAY, end_us=-1, open=False, transitioned=True)
        m = analyze(d, [dict(PLAN, atMs=-100)])["templates"][0]["nodes"][0]["metrics"]
        self.assertEqual((m["active_instances"], m["plan_covered_visits"], m["task_visits"]), (0, 0, 0))

    def test_versions_and_duplicate_visits(self):
        d = sample()
        d["visits"].append(sample(version=2, root="second", visit="new")["visits"][0])
        d.update(active_instances=2, selected_instances=2)
        d["population"].append(dict(d["population"][0], version=2))
        r = analyze(d, [])
        self.assertEqual([v["version"] for v in r["templates"][0]["versions"]], [1, 2])
        d["visits"].append(d["visits"][0])
        with self.assertRaises(ValueError):
            analyze(d, [])

    def test_bad_identity_and_order(self):
        for e in (dict(read(0), dispatchIntentId="wrong"), dict(read(0), agentId="wrong"), read(1)):
            with self.assertRaises(ValueError):
                analyze(sample(), [PLAN, RUN, e])
        with self.assertRaises(ValueError):
            analyze(sample(), [PLAN, PLAN])
        with self.assertRaises(ValueError):
            analyze(sample(), [read(0)])
        with self.assertRaises(ValueError):
            analyze(sample(paired=False), [])

    def test_router_is_not_delivery(self):
        evidence = dict(RUN, kind="deliver", ts=120)
        r = analyze(sample(), [PLAN, RUN], [evidence], True)
        self.assertTrue(r["timelines"][0]["visits"][0]["attempts"][0]["router_match"])
        self.assertIsNone(r["totals"]["delivery_rate"])
        with self.assertRaises(ValueError):
            analyze(sample(), [PLAN, RUN], [dict(evidence, sessionId="other")])

    def test_malformed_or_link(self):
        for raw in (
            b'{"kind":"x"}',
            b'{"kind":"x","kind":"y"}\n',
            b'{"kind":"x"}{}\n',
            b'{"kind":"x","data":[}\n',
        ):
            self.wal.write_bytes(raw)
            with self.assertRaises(ValueError):
                read_ledger(self.wal, {VISIT})
        link = self.base / "link"
        link.symlink_to(self.wal)
        with self.assertRaises((OSError, ValueError)):
            read_ledger(link, {VISIT})

    def test_local_cli(self):
        self.rows(PLAN, RUN, read(0))
        out = self.base / "result"

        def invoke(data):
            return subprocess.run(
                [
                    sys.executable,
                    "-B",
                    str(Path(__file__).with_name("observe.py")),
                    "--wal",
                    str(self.wal),
                    "--output",
                    str(out),
                ],
                input=json.dumps(data),
                text=True,
                capture_output=True,
            )

        self.assertNotEqual(invoke(sample(paired=False)).returncode, 0)
        self.assertFalse(out.exists())
        result = invoke(sample())
        self.assertEqual((result.returncode, result.stdout, result.stderr), (0, "", ""))
        text = (out / "report.json").read_text()
        self.assertEqual(json.loads(text)["timelines"], [])
        for value in ("demo-", VISIT, ATTEMPT):
            self.assertNotIn(value, text + (out / "report.md").read_text())
        self.assertNotEqual(invoke(sample()).returncode, 0)
        self.assertEqual(text, (out / "report.json").read_text())
