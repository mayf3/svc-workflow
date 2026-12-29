"""Exercise snapshot.sql and the real CLI with synthetic columns in single-user PostgreSQL."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from uuid import UUID

from analytics import expected_attempt
from test_observer import DAY, RUN, read

HERE = Path(__file__).resolve().parent
LEFT = DAY // 1000  # milliseconds from the epoch
OLD, NEW, ROOT, OWNER, INTENT, NEXT, DOMAIN = (str(UUID(int=i, version=4)) for i in range(1, 8))


def ledger():
    identity = dict(
        nodeVisitId=OLD, workflowInstanceId=ROOT, ownerPrincipalId=OWNER, dispatchIntentId=INTENT
    )
    attempt = expected_attempt(OLD, 1)
    yield dict(
        identity,
        kind="attempt_planned",
        attemptId=attempt,
        atMs=LEFT - 33000,
        deliveryProtocol="write_ahead_v1",
        preDeliveryWorkflowStateVersion=1,
    )
    yield dict(kind="delivery_started", nodeVisitId=OLD, attemptId=attempt, atMs=LEFT - 32999)
    yield dict(RUN, nodeVisitId=OLD, attemptId=attempt, requestId=attempt, atMs=LEFT - 32998)
    for rev, (offset, result) in enumerate([(-29000, "scheduled"), (1000, "closed")]):
        yield dict(
            read(rev, result),
            **identity,
            expectedAttemptId=attempt,
            requestId=attempt,
            observedAtMs=LEFT + offset,
            atMs=LEFT + offset,
            category="baseline",
        )


# The instance stays active via a later help request even if the transition predates L.
SETUP = f"""
CREATE TABLE workflow_instances AS SELECT '{ROOT}'::uuid workflow_instance_id,
  '{NEW}'::uuid current_node_visit_id, NULL::timestamptz cancelled_at, NULL::timestamptz archived_at,
  '{DOMAIN}'::uuid domain_id, 1 definition_version_id, 'BUSINESS' execution_class,
  to_timestamp({LEFT}/1000 - 100) created_at;
CREATE TABLE workflow_definitions AS SELECT '{DOMAIN}'::uuid domain_id, 1 workflow_definition_id,
  'demo' definition_key;
CREATE TABLE workflow_definition_versions AS SELECT 1 definition_version_id, 1 workflow_definition_id,
  1 version_number;
CREATE TABLE workflow_node_definitions AS SELECT id node_id, 1 definition_version_id,
  'TASK' node_type, 'node'||id node_key FROM generate_series(1,2) id;
CREATE TABLE workflow_node_visits(node_id int, node_visit_id uuid, workflow_instance_id uuid,
  visit_number int, created_at timestamptz);
INSERT INTO workflow_node_visits VALUES (1,'{OLD}','{ROOT}',1,to_timestamp({LEFT}/1000 - 100)),
  (2,'{NEW}','{ROOT}',1,NULL);
CREATE TABLE workflow_events(workflow_instance_id uuid, source_node_visit_id uuid,
  target_node_visit_id uuid, transition_effect text, created_at timestamptz);
INSERT INTO workflow_events VALUES ('{ROOT}',NULL,'{OLD}',NULL,to_timestamp({LEFT}/1000 - 100)),
  ('{ROOT}','{OLD}','{NEW}','ADVANCE',NULL), ('{ROOT}','{NEW}','{NEW}',NULL,to_timestamp({LEFT}/1000 + 2));
CREATE TABLE workflow_assistance_cases(workflow_instance_id uuid, node_visit_id uuid,
  created_at timestamptz, resolved_at timestamptz, voided_at timestamptz, status text);
INSERT INTO workflow_assistance_cases VALUES ('{ROOT}','{NEW}',to_timestamp({LEFT}/1000 + 2),
  NULL,NULL,'OWNER_PENDING');
CREATE TABLE workflow_activations(activation_id uuid, workflow_instance_id uuid, node_visit_id uuid,
  owner_principal_id uuid, activation_kind text, initial_next_eligible_at timestamptz);
INSERT INTO workflow_activations SELECT CASE node_id WHEN 1 THEN '{INTENT}' ELSE '{NEXT}' END::uuid,
  workflow_instance_id, node_visit_id, '{OWNER}', 'DISPATCH_INTENT', coalesce(created_at,to_timestamp({LEFT}/1000 + 1))
  FROM workflow_node_visits;
CREATE TABLE workflow_activation_closures AS SELECT '{INTENT}'::uuid activation_id;
CREATE TABLE workflow_dispatch_eligibility_events(activation_id uuid, new_next_eligible_at timestamptz,
  created_at timestamptz, eligibility_event_id uuid);
"""


def script(delta):
    # Substitute the three psql variables. Single-user mode reads one statement per line.
    sql = " ".join(
        line
        for line in (HERE / "snapshot.sql").read_text().splitlines()
        if not line.strip().startswith(("--", "\\"))
    )
    sql = sql.replace(":'days'", "'7'").replace(":'domains'", f"'{DOMAIN}'")
    sql = sql.replace(":'cut'", f"to_timestamp({LEFT}/1000 + 7*86400)")
    at = f"to_timestamp(({LEFT}+{delta})/1000.0)"
    setup = SETUP if delta == -1 else ""
    setup += f"UPDATE workflow_events SET created_at={at} WHERE source_node_visit_id='{OLD}';"
    setup += f"UPDATE workflow_node_visits SET created_at={at} WHERE node_id=2;"
    return (setup.replace("\n", " ") + sql).replace(";", ";\n")


@unittest.skipUnless(shutil.which("initdb") and shutil.which("postgres"), "requires initdb and postgres")
class TestWindow(unittest.TestCase):
    def test_readback_after_departure(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            cluster, wal = base / "cluster", base / "attempts.jsonl"
            wal.write_text("".join(json.dumps(row) + "\n" for row in ledger()))
            env = {"PATH": os.environ["PATH"], "LC_ALL": "C"}
            subprocess.run(
                ["initdb", "-D", cluster, "--no-locale", "-E", "UTF8", "--no-sync"],
                env=env,
                check=True,
                stdout=subprocess.DEVNULL,
            )
            for delta in (-1, 0, 1):
                with self.subTest(departure_ms=delta):
                    pg = subprocess.run(
                        ["postgres", "--single", "-D", cluster, "postgres"],
                        env=env,
                        input=script(delta),
                        text=True,
                        capture_output=True,
                        check=True,
                    )
                    self.assertNotRegex(pg.stderr, r"ERROR:|FATAL:|PANIC:")
                    snapshot, _ = json.JSONDecoder().raw_decode(pg.stdout[pg.stdout.index('{"') :])
                    expected = [OLD, NEW] if delta >= 0 else [NEW]
                    self.assertEqual([r["visit"] for r in snapshot["visits"]], expected)
                    out = base / f"output-{delta}"
                    cli = [
                        sys.executable,
                        "-B",
                        HERE / "observe.py",
                        "--timelines",
                        "--wal",
                        wal,
                        "--output",
                        out,
                    ]
                    subprocess.run(cli, input=json.dumps(snapshot), text=True, check=True)
                    report = json.loads((out / "report.json").read_text())
                    self.check_report(report, delta)

    def check_report(self, report, delta):
        (timeline,) = report["timelines"]
        visits = timeline["visits"]
        self.assertEqual(len(visits), 1 + (delta >= 0))
        self.assertEqual(visits[0]["enter_ms"], 0)
        self.assertEqual(visits[-1]["attempts"], [])
        (template,) = report["templates"]
        (version,) = template["versions"]
        for metrics in (report["totals"], template["metrics"], version["metrics"]):
            self.assertEqual((metrics["readback_checked"], metrics["closed"]), (1, 1))
            self.assertEqual(metrics["active_instances"], 1)
            self.assertEqual(metrics["task_visits"], 1 + (delta > 0))
            self.assertEqual(metrics["task_us"], 7 * DAY)
            self.assertEqual(metrics["wait_us"], 7 * DAY - 2_000_000)
            self.assertEqual(metrics["plan_covered_visits"], int(delta > 0))
        for group in (template, version):
            self.assertEqual(len(group["nodes"]), 2)
            for node in group["nodes"]:
                old = node["node"] != visits[-1]["node"]
                self.assertEqual(node["metrics"]["readback_checked"], int(old))
