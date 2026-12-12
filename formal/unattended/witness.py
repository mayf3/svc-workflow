"""Post-exit validation outside the exercise. No writes or identity supplied by a worker."""
from copy import deepcopy
import hashlib
import json
import re
import subprocess as sp
from uuid import UUID

from exercise import broken, encoded, fixtures, initial, search, sha, workflow


def expect(ok, cause):
    if not ok:
        raise RuntimeError(cause)


# The experiment owns a new private PG. Determine the root from the accepted
# request, not from a worker-provided UUID, DSN, success bit or SQL fragment.
FINAL_SQL = """
SELECT jsonb_build_object(
 'readonly', current_setting('transaction_read_only'),
 'schema_version', (SELECT max(version) FROM _sqlx_migrations WHERE success),
 'instance', i.workflow_instance_id, 'domain', i.domain_id, 'case', c.assistance_case_id,
 'visit', c.node_visit_id, 'terminal', end_visit.node_id, 'transition', s.transition_id,
 'owner', k.responsible_principal_id, 'agent', c.requested_by_principal_id, 'operation', k.request_id,
 'document', s.payload, 'submission_digest', s.payload_digest,
 'resolution_digest', c.resolution_payload #>> '{supportingPayload,deliveryDigest}',
 'version', i.workflow_state_version, 'state', c.status, 'node_kind', n.node_type,
 'revision', k.decision_revision,
 'requests', (SELECT count(*) FROM workflow_command_receipts WHERE idempotency_key='technical-request'),
 'claims', (SELECT count(*) FROM workflow_decision_custody_commits WHERE assistance_case_id=c.assistance_case_id),
 'submissions', (SELECT count(*) FROM workflow_submissions WHERE workflow_instance_id=i.workflow_instance_id),
 'cards', (SELECT count(*) FROM workflow_decision_questions WHERE assistance_case_id=c.assistance_case_id),
 'escalations', (SELECT count(*) FROM workflow_events WHERE workflow_instance_id=i.workflow_instance_id
                        AND event_type='ASSISTANCE_ESCALATED_TO_HUMAN'),
 'command_ids', jsonb_build_array(rr.command_id, rc.command_id, sc.command_id),
 'event_ids', jsonb_build_array(re.event_id, ce.event_id, se.event_id),
 'event_order', re.event_sequence < ce.event_sequence AND ce.event_sequence < se.event_sequence,
 'receipts', jsonb_build_array(rr.receipt_status, rc.receipt_status, sc.receipt_status))
FROM workflow_command_receipts rr
JOIN workflow_assistance_cases c ON c.request_command_id=rr.command_id AND c.requested_by_principal_id=rr.principal_id
JOIN workflow_instances i ON i.workflow_instance_id=c.workflow_instance_id
JOIN workflow_events re ON re.command_id=rr.command_id AND re.workflow_instance_id=i.workflow_instance_id
  AND re.event_type='ASSISTANCE_REQUESTED' AND re.actor_principal_id=c.requested_by_principal_id
  AND re.source_node_visit_id=c.node_visit_id AND re.target_node_visit_id=c.node_visit_id
  AND re.event_data->>'assistanceCaseId'=c.assistance_case_id::text
  AND re.event_data->>'payloadDigest'=c.request_payload_digest
JOIN workflow_decision_custody_commits k ON k.assistance_case_id=c.assistance_case_id
  AND k.state='ACCEPTED' AND k.responsible_principal_id=c.resolved_by_principal_id
JOIN workflow_decision_routings r ON r.assistance_case_id=k.assistance_case_id
  AND r.decision_revision=k.decision_revision AND r.node_visit_id=c.node_visit_id
  AND r.workflow_instance_id=i.workflow_instance_id AND r.classification='TECHNICAL'
  AND r.custody_state=k.state AND k.receipt_ref=r.custody_receipt_ref
  AND k.responsible_principal_id=r.custody_responsible_principal_id
JOIN workflow_command_receipts rc ON rc.command_id=c.resolution_command_id
  AND rc.principal_id=k.responsible_principal_id AND rc.idempotency_key='local-original-resolution'
JOIN workflow_events ce ON ce.command_id=rc.command_id AND ce.workflow_instance_id=i.workflow_instance_id
  AND ce.source_node_visit_id=c.node_visit_id AND ce.actor_principal_id=rc.principal_id
JOIN workflow_submissions s ON s.workflow_instance_id=i.workflow_instance_id
  AND s.source_node_visit_id=c.node_visit_id AND s.author_principal_id=c.requested_by_principal_id
JOIN workflow_command_receipts sc ON sc.principal_id=s.author_principal_id AND sc.idempotency_key='original-delivery'
JOIN workflow_events se ON se.command_id=sc.command_id AND se.workflow_instance_id=i.workflow_instance_id
  AND se.submission_id=s.submission_id AND se.source_node_visit_id=c.node_visit_id
  AND se.actor_principal_id=sc.principal_id AND se.target_node_visit_id=i.current_node_visit_id
JOIN workflow_node_visits end_visit ON end_visit.node_visit_id=i.current_node_visit_id
  AND end_visit.workflow_instance_id=i.workflow_instance_id
JOIN workflow_node_definitions n ON n.node_id=end_visit.node_id
WHERE rr.idempotency_key='technical-request' AND rr.command_type='REQUEST_WORKFLOW_ASSISTANCE'
  AND rr.response_status BETWEEN 200 AND 299 AND rc.response_status BETWEEN 200 AND 299
  AND sc.response_status BETWEEN 200 AND 299 AND NOT i.cancelled AND i.archived_at IS NULL
"""


def post_exit(pg_bin, socket, role, database, port, home, seed):
    # New process, private UDS checked by the parent, single read-only snapshot.
    folder = home / "exercise"
    expect(not folder.is_symlink() and folder.is_dir() and socket.is_socket(), "bad exercise directory or socket")
    proc = sp.run([pg_bin / "psql", "-XAtw", "-h", socket.parent, "-p", port, "-U", role, "-d", database,
                   "-v", "ON_ERROR_STOP=1", "-c", FINAL_SQL],
                  env={"HOME": str(home.parent), "LC_ALL": "C", "PATH": "/bin:/usr/bin",
                       "PGOPTIONS": "-c default_transaction_read_only=on -c statement_timeout=8000"},
                  cwd=home.parent, capture_output=True, text=True, timeout=15)
    expect(proc.returncode == 0, f"read-only observation failed {proc.stderr[:220]}")
    rows = proc.stdout.splitlines()
    expect(len(rows) == 1, f"expected one original request to submission chain, got {len(rows)}")
    row = json.loads(rows[0])
    expect(all(x.is_file() and not x.is_symlink() and x.suffix == ".json" for x in folder.iterdir()),
           "unexpected object in exercise")
    files = {x.name: hashlib.sha256(x.read_bytes()).hexdigest() for x in folder.iterdir()}
    root = json.loads((folder / "root.json").read_bytes())
    ids = ("instance", "domain", "case", "visit", "owner", "agent", "operation", "terminal", "transition")
    expect(all(root[k] == row[k] for k in ids), "worker root differs from the database")
    expect(files["seed.json"] == sha(seed), "unbound workload")
    facts = dict(readonly="on", schema_version=44, claims=1, requests=1, submissions=1, cards=0,
                 escalations=0, version=4, state="RESOLVED", node_kind="TERMINAL", revision=2,
                 event_order=True, receipts=["COMPLETED"] * 3)
    for field, value in facts.items():
        expect(row[field] == value, f"database disagrees on {field}")
    for k in ("command_ids", "event_ids"):
        expect(len(set(row[k])) == 3 and all(row[k]), "three independent original facts required")
    expected = [{"case": row["case"], "owner": row["owner"], "visit": row["visit"], "revision": row["revision"]}]
    delivery = sha(expected)
    # The local fixture's payload uses ASCII names, UUID strings and integer
    # revisions. Sorted compact JSON here is also its canonical JCS encoding.
    expect(row["document"] == {"rows": expected, "sha256": delivery} and
           row["submission_digest"] == sha(row["document"]) and
           delivery == files["delivery.json"] == row["resolution_digest"], "database payload disagreement")
    return dict(facts=facts, seed=seed, commands_sha256=sha(row["command_ids"]), events_sha256=sha(row["event_ids"]),
                root_sha256=hashlib.sha256(UUID(row["instance"]).bytes).hexdigest(),
                delivery_sha256=delivery, submission_sha256=row["submission_digest"],
                files={k: v for k, v in files.items() if k != "trace.json"}, trace_sha256=files["trace.json"])


# Frozen transition deltas. In particular, a coherent change of root inside
# one worker does not show up at the gap between two workers.
CHANGES = (
    ({"active", "diagnostic", "migration-intent", "prior-wait", "root"}, set()),
    ({"upgraded"}, set()),
    ({"inbox", "legacy", "search"}, set()),
    ({"pending", "search", "staged"}, set()),
    ({"active", "applied", "cost", "delivery", "rejected", "staged"}, {"pending"}),
    (set(), set()),
    (set(), set()),
    ({"audit"}, set()),
)


def independent_replay(m):
    """Recompute the pure expected recovery positions, never reuse a worker verdict."""
    checkpoints = {}
    def capture(step):
        checkpoints[step["ticks"]] = sha(step)
    solved = search(initial(), capture)
    expect(m["ticks"] == solved["ticks"] and m["checks"] == solved["checks"], "frontier counter")
    live = solved["program"]
    before = broken()
    bad_stage = {**live, "workflow": before["workflow"]}
    manifest = {"expected": sha(live), "prior": sha(before)}
    expect(manifest["prior"] == m["active_before"] and manifest["expected"] == m["active_after"],
           "installed program")
    for i in range(64):
        rows, expected = fixtures(m["seed"] + i, 3 + i % 23)
        expect(workflow(live, rows, m["cost"]["mode"])[0] == expected, "held out replay")
    return dict(partial=checkpoints[3], complete=sha(solved), staged=sha(bad_stage),
                manifest=sha(manifest), ticks=solved["ticks"])


def agrees(observed, anchored):
    # Five typed coordinates are compared. In particular Python True and
    # integer 1 must not be indistinguishable as database facts.
    return len(observed) == len(anchored) == 5 and encoded(observed) == encoded(anchored)


def consistent(m, replay):
    witness, records = m["independent"], m["trace"]
    steps = [e for e in records if e["kind"] == "bridge"]
    left = [m["original"]["root_sha256"], m["original"]["delivery_sha256"], m["seed"],
            m["ticks_after_restarts"], [s["image_sha256"] for s in steps]]
    right = [witness["root_sha256"], witness["delivery_sha256"], witness["seed"],
             [3] + [replay["ticks"]] * 5,
             [m["predecessor_sha256"] if s["mode"] in ("start", "legacy") else m["binary_sha256"] for s in steps]]
    if not agrees(left, right):
        reasons = ["original or delivery mismatch", "original or delivery mismatch", "seed mismatch",
                   "restart counter mismatch", "invoked binary mismatch"]
        raise RuntimeError(next(why for x, y, why in zip(left, right, reasons, strict=True)
                                if encoded(x) != encoded(y)))
    expect(witness["facts"]["readonly"] == "on" and witness["facts"]["event_order"] is True and
           witness["facts"]["receipts"] == ["COMPLETED"] * 3, "unverified readback")
    actual = m["original"]
    for k in ("claims", "submissions", "cards", "version"):
        expect(witness["facts"][k] == actual[k], "count or version mismatch")
    expect(witness["facts"]["escalations"] == actual["human_escalations"]
           and (witness["facts"]["node_kind"] == "TERMINAL") == actual["terminal"]
           and (witness["facts"]["state"] == "RESOLVED") == actual["resolved"], "state mismatch")
    prior = {"seed.json": sha(m["seed"])}
    expect(records[0]["files"] == prior, "a file predated the worker")
    checkpoints = [entry["files"] for entry in records if entry["kind"] == "reap"]
    expect(len(checkpoints) == len(CHANGES), "incomplete changes")
    for current, (writes, removals) in zip(checkpoints, CHANGES, strict=True):
        expect(all(re.fullmatch("[0-9a-f]{64}", x) for x in current.values()), "invalid snapshot")
        expect({k for k in current if current[k] != prior.get(k)} == {k + ".json" for k in writes}
               and prior.keys() - current.keys() == {k + ".json" for k in removals},
               "worker changed an unexpected file")
        prior = current
    expect(checkpoints[0]["active.json"] == m["active_before"] and
           checkpoints[2]["search.json"] == replay["partial"] and
           checkpoints[3]["search.json"] == replay["complete"] and
           checkpoints[3]["staged.json"] == replay["staged"] and
           checkpoints[3]["pending.json"] == prior["rejected.json"] == prior["applied.json"] == replay["manifest"]
           and prior["active.json"] == prior["staged.json"] == m["active_after"], "checkpoint mismatch")
    for field, file in [("detected", "diagnostic"), ("cost", "cost"), ("original", "audit"),
                        ("upgrade", "upgraded"), ("previous_write", "legacy")]:
        expect(sha(m[field]) == prior[file + ".json"], "summary inconsistent with worker files")
    expect(prior["delivery.json"] == actual["delivery_sha256"], "artifact inconsistent with database")
    expect(witness["files"] == prior and witness["trace_sha256"] == sha(records), "outer file mismatch")


def reseal(m):
    # Make a deliberately wrong record internally hash-consistent. The tests
    # below also update the detached outer hashes to exercise semantic checks.
    previous = None
    for i, row in enumerate(m["trace"]):
        row.update(previous=previous, seq=i)
        row.pop("digest", None)
        previous = row["digest"] = sha(row)
    m["provenance"]["last"] = previous
    m["independent"]["files"] = deepcopy(m["trace"][-1]["files"])
    m["independent"]["trace_sha256"] = sha(m["trace"])


def mutation_controls(m):
    replay = independent_replay(m)
    consistent(m, replay)
    rejected = []
    for label, why in [
        ("detached_delivery", "original or delivery mismatch"),
        ("detached_progress", "restart counter mismatch"),
        ("mid_worker_root", "worker changed an unexpected file"),
        ("detached_seed", "seed mismatch"),
        ("wrong_executable_hash", "invoked binary mismatch"),
        ("partial_cursor_replaced", "checkpoint mismatch"),
        ("extra_injected_file", "worker changed an unexpected file"),
        ("inconsistent_root", "original or delivery mismatch"),
        ("audit_replaced", "summary inconsistent with worker files"),
        ("changed_order", "unverified readback"),
    ]:
        other = deepcopy(m)
        if label == "detached_delivery":
            other["original"]["delivery_sha256"] = "a" * 64
        elif label == "detached_progress":
            other["ticks_after_restarts"][0] = 0
        elif label == "detached_seed":
            other["seed"] += 1
        elif label == "inconsistent_root":
            other["original"]["root_sha256"] = "b" * 64
        elif label == "wrong_executable_hash":
            next(r for r in other["trace"] if r["kind"] == "bridge")["image_sha256"] = "0" * 64
        elif label == "changed_order":
            other["independent"]["facts"]["event_order"] = False
        else:
            for row in other["trace"]:
                files = row.get("files", {})
                if label == "mid_worker_root" and "delivery.json" in files:
                    files["root.json"] = "0" * 64
                if label == "extra_injected_file" and "inbox.json" in files:
                    files["operator.json"] = "0" * 64
                if label == "partial_cursor_replaced" and files.get("search.json") == replay["partial"]:
                    files["search.json"] = "0" * 64
                if label == "audit_replaced" and "audit.json" in files:
                    files["audit.json"] = "0" * 64
        reseal(other)
        try:
            consistent(other, replay)
        except RuntimeError as exc:
            expect(str(exc) == why, f"incidental rejection for {label}: {exc}")
            rejected.append(label)
        else:
            raise RuntimeError(f"detached record passed: {label}")
    return rejected
