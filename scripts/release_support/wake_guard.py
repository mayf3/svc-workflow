"""Release library for disabling a wake consumer. No launcher or service credentials."""
from __future__ import annotations

import hashlib
import json
import re
import subprocess
import time


# All rows are witnessed in a single read-only snapshot, including pending work.
# Hash inside the database: no payload, credential or principal leaves the query.
FACTS = """
WITH outgoing AS (
 SELECT * FROM workflow_outbox WHERE outbox_kind='CROSS_WORKFLOW_WAKE'
), paired AS (
 SELECT w.wake_id
 FROM workflow_wake_ledger w
 JOIN outgoing o USING(outbox_id)
 JOIN workflow_subscriptions s USING(subscription_id)
 JOIN workflow_acceptances a ON a.acceptance_id=w.acceptance_id
  AND a.workflow_instance_id=w.upstream_instance_id AND a.terminal_event_id=w.upstream_terminal_event_id
 WHERE o.workflow_instance_id=w.upstream_instance_id AND o.event_key='wake:'||w.wake_id::text
  AND o.payload=jsonb_build_object('wakeId',w.wake_id)
  AND o.attempt_count=w.attempt_count AND o.last_error IS NOT DISTINCT FROM w.reason
  AND (o.delivered_at IS NOT NULL)=(w.state IN ('CREATED','RETIRED'))
  AND (o.dead_lettered_at IS NOT NULL)=(w.state='ESCALATED')
  AND (w.state IN ('CREATED','RETIRED') OR
       (s.enabled AND s.mode=w.mode AND s.generation=w.subscription_generation))
  AND (w.state<>'CREATED' OR EXISTS (
    SELECT FROM workflow_instances i
    JOIN workflow_events e ON e.workflow_instance_id=i.workflow_instance_id
    JOIN workflow_command_receipts r ON r.command_id=e.command_id
    WHERE i.workflow_instance_id=w.created_instance_id AND i.domain_id=s.domain_id
      AND i.definition_version_id=s.target_definition_version_id
      AND i.created_by_principal_id=s.created_by_principal_id AND i.execution_class='BUSINESS'
      AND e.event_type='INSTANCE_CREATED' AND e.event_sequence=1
      AND e.command_id=w.creation_command_id AND e.actor_principal_id=s.created_by_principal_id
      AND r.principal_id=s.created_by_principal_id AND r.command_type='CREATE_WORKFLOW_INSTANCE'
      AND r.idempotency_key='wake:'||w.wake_id::text||':g'||w.generation::text
      AND r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299
      AND r.response_body->>'workflowInstanceId'=i.workflow_instance_id::text))
), facts(kind, item) AS (
 SELECT 'w',to_jsonb(w) FROM workflow_wake_ledger w UNION ALL
 SELECT 's',to_jsonb(s) FROM workflow_subscriptions s UNION ALL
 SELECT 'h',to_jsonb(h) FROM workflow_wake_admission_holds h UNION ALL
 SELECT 'o',to_jsonb(o) FROM outgoing o
)
SELECT json_build_array(
 (SELECT count(*) FROM workflow_wake_ledger),
 (SELECT count(*) FROM workflow_subscriptions),
 (SELECT count(*) FROM workflow_wake_admission_holds),
 (SELECT count(*) FROM outgoing),
 (SELECT count(*) FROM paired),
 (SELECT count(*) FROM _sqlx_migrations WHERE success AND version=54),
 current_setting('transaction_read_only'),
 encode(sha256(convert_to(COALESCE(string_agg(kind||item::text,chr(10)
   ORDER BY kind COLLATE "C", item::text COLLATE "C"),''),'UTF8')),'hex'))
FROM facts
"""


def inventory(read):
    result = json.loads(read(FACTS))
    if not isinstance(result, list) or len(result) != 8:
        raise ValueError("Missing wake inventory")
    ledger, subscriptions, holds, outbox, pairs, migration, access, digest = result
    if (not all(type(n) is int and n >= 0 for n in result[:6])
            or access != "on" or migration != 1 or ledger != outbox or pairs != ledger
            or not isinstance(digest, str) or not re.fullmatch("[0-9a-f]{64}", digest)):
        raise ValueError("Inconsistent wake inventory")
    return result[:4], digest


def seal(previous, facts):
    return hashlib.sha256(json.dumps([previous, facts], separators=(",", ":")).encode()).hexdigest()


def stop_confirmed(request_stop, detached, *, timeout=18, monotonic=time.monotonic,
                   pause=time.sleep):
    """Issue one stop. Lost acknowledgement is neither success nor a retry grant."""
    failure = None
    try:
        request_stop()
    except (OSError, subprocess.SubprocessError) as exc:
        failure = exc
    deadline = monotonic() + timeout
    observations = 0
    while True:
        try:
            observations = observations + 1 if detached() is True else 0
        except (OSError, subprocess.SubprocessError) as exc:
            failure = exc
            observations = 0
        if observations == 2:
            return "confirmed_after_error" if failure else "confirmed"
        if monotonic() >= deadline:
            raise TimeoutError("Stop unconfirmed. Reconcile without resending.") from failure
        pause(0.15)


def receipt_digest(record):
    """Digest of a canonical release record including the trailing newline."""
    raw = json.dumps(record, sort_keys=True, separators=(",", ":"), allow_nan=False)
    return hashlib.sha256((raw + "\n").encode()).hexdigest()


def verify_off_history(raw, plan, evidence, *, now):
    """Validate a verified ledger suffix against an independently pinned OFF plan.

    The installer checks plan + release digests and calls the normal live probes
    for the returned identity. This function never invokes a service, takes a
    lock, manufactures a receipt or treats missing observations as a success.
    """
    import datetime
    import uuid

    def require(ok):
        if not ok:
            raise ValueError("Unconfirmed OFF deployment history")

    def same(a, b):
        return json.dumps(a, sort_keys=True, allow_nan=False) == json.dumps(
            b, sort_keys=True, allow_nan=False)

    def unique(pairs):
        obj = dict(pairs)
        require(len(pairs) == len(obj))
        return obj

    def sha(value):
        require(isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value))
        return value

    def epoch(text):
        dt = datetime.datetime.fromisoformat(text)
        require(dt.tzinfo is not None)
        return int(dt.timestamp())

    size, state = plan["prefixBytes"], plan["anchor"]
    require(type(size) is int and 0 < size <= len(raw))
    require(hashlib.sha256(raw[:size]).hexdigest() == sha(state["ledger"]))
    require(state["crossWake"] is False and state["followup"] is False)
    require(type(plan["core"]) is int and plan["core"] > 1)
    require(type(state["pid"]) is int and state["pid"] > 1)
    require(type(state["started"]) is int and 0 < state["started"] <= now)
    require(len(evidence) <= len(plan["steps"]))
    pids, seen = {plan["core"], state["pid"]}, set()
    require(len(pids) == 2)
    offsets = [size + m.start() for m in re.finditer(rb"(?m)^\{", raw[size:])] + [len(raw)]
    require(len(offsets) == len(evidence)+1 and offsets[0] == size)
    common = plan["release"]
    require(common["otherRealmState"] == "absent" and common["migrationMaxVersion"] == state["migration"])
    require(common["migrationBundleDigest"] == sha(state["migrations"]))
    require(all(common[k].strip() for k in ("launchctlTarget", "actor", "authRef", "osUser")))
    require(common["actor"] != "unattributed" and not common["authRef"].endswith("build-only"))
    last = epoch(plan["observedAt"])
    require(state["started"] <= last <= now)
    sha(state["plistSha256"])
    sha(state["envSha256"])
    sha(state["artifact"])
    require(re.fullmatch("[0-9a-f]{40}",state["source"]))
    for i, (intent, proof) in enumerate(evidence):
        step = plan["steps"][i]
        part = raw[offsets[i]:offsets[i+1]]
        row = json.loads(part, object_pairs_hook=unique)
        token = step["attemptId"]
        require(str(uuid.UUID(token)) == token and uuid.UUID(token).version == 4 and token not in seen)
        seen.add(token)
        before, after = intent["before"], proof["after"]
        require(same(before, state) and same(intent["step"], step))
        require(same(intent["core"], plan["core"]) and same(proof["core"], plan["core"]))
        require(proof["verified"] is True and proof["oldExited"] is True)
        require(proof["attemptId"] == token and intent["attemptId"] == token)
        require(proof["startSha256"] == receipt_digest(intent))
        require(same(intent["pre"], proof["post"]) and same(intent["pre"]["core"], plan["core"]))
        for k in ("keys", "visits"):
            sha(intent["pre"][k])
        retained = intent["pre"]["retained"]
        sha(retained["originals"])
        require(all(type(retained[k]) is int and retained[k] >= 0
                    for k in ("count", "custody", "effects", "submitted")))
        pid, started = after["pid"], after["started"]
        require(type(pid) is int and pid > 1 and pid not in pids)
        pids.add(pid)
        require(type(started) is int and started > state["started"])
        require(last <= epoch(intent["at"]) <= epoch(row["deployedAt"]) <= started
                <= epoch(proof["readAt"]) <= now)
        last = epoch(proof["readAt"])
        artifact, source = sha(step["artifact"]), step["source"]
        require(re.fullmatch("[0-9a-f]{40}", source))
        require(same(row, dict(common, deployedAt=row["deployedAt"], sourceSha=source,
            attemptId=token, previousArtifactSha256=sha(state["artifact"]),
            targetPreimageSha256=state["artifact"], artifactSha256=artifact,
            verification=dict(healthz="200", readyz="200", authHttpStatus="401",
                              runningBinaryPath=plan["executable"]))))
        state = dict(state, pid=pid, started=started, source=source, artifact=artifact,
                     ledger=hashlib.sha256(raw[:offsets[i+1]]).hexdigest())
        require(same(state, after))
    return state
