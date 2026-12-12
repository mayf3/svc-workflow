"""Private scheduler with a single synthetic recording destination and offline readback."""

from copy import deepcopy
import json
import os
from pathlib import Path
import re
import selectors
import shutil
import stat
import subprocess as sp

from sources import INSTALL, NODE, PINS, scratch, stage, sha, sandbox, env, encode, require


# Fixed synthetic Shanghai test slot. No real business time is inferred.
TEST_SLOT_MS = 1_797_178_020_000  # 2026-12-14 00:07:00 +08:00
TEST_CREATED_MS = TEST_SLOT_MS - 10_000
# The fixture has no timeoutSeconds override. Both pinned versions of
# occurrence-reservation.js therefore use this C-025 default.
AGENT_TURN_SAFETY_TIMEOUT_MS = 3600 * 1000
CASES = ("deliver", "fail-before", "lost-ack")
AGENT = "agt_fixture_author"
DIRECTORIES = ("revisions", "artifacts", "attempts", "inbox")
FILES = ("jobs.json", "runs.jsonl")


def _target():
    return dict(mode="announce", channel="feishu", to="chat:fixture")


def _digest(value):
    return type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def _inputs(start, delivery_case):
    require(
        delivery_case in CASES
        and type(start) is dict
        and set(start) == {"original", "candidate", "target"}
        and all(_digest(s) for s in start.values()),
        "unexpected scheduler input",
    )


def _private(path):
    meta = path.lstat()
    require(
        stat.S_ISDIR(meta.st_mode)
        and meta.st_uid == os.geteuid()
        and stat.S_IMODE(meta.st_mode) == 0o700,
        "expected a private scheduler directory",
    )
    return meta.st_dev, meta.st_ino


def _raw(path):
    meta = path.lstat()
    require(
        stat.S_ISREG(meta.st_mode)
        and meta.st_uid == os.geteuid()
        and meta.st_nlink == 1
        and stat.S_IMODE(meta.st_mode) == 0o600
        and 0 < meta.st_size <= 1_048_576,
        "invalid scheduler evidence file",
    )
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW), "rb") as stream:
        require(os.path.samestat(meta, os.fstat(stream.fileno())), "evidence identity changed")
        data = stream.read(meta.st_size + 1)
    require(len(data) == meta.st_size, "incomplete evidence")
    return data


def _object(pairs):
    value = dict(pairs)
    require(len(value) == len(pairs), "duplicate JSON key")
    return value


def _json(data):
    return json.loads(data, object_pairs_hook=_object)


def _reserve(evidence):
    # The orchestrator assigns one fresh, private cwd per scenario.
    path = Path(evidence)
    require(
        path == Path.cwd() / "scheduler",
        "only the designated scheduler evidence directory is writable",
    )
    _private(path.parent)
    path.mkdir(mode=0o700, exist_ok=True)
    identity = _private(path)
    require(not any(path.iterdir()), "scheduler evidence already present")
    return path, identity


def _files(folder, admitted, delivery_case):
    sizes = dict(
        revisions=4 if admitted else 1,
        artifacts=int(admitted),
        attempts=int(admitted),
        inbox=int(admitted and delivery_case != "fail-before"),
    )
    paths = list(FILES)
    for directory, count in sizes.items():
        target = folder / directory
        _private(target)
        names = [f"{i + 1}.json" for i in range(count)]
        require(
            sorted(p.name for p in target.iterdir()) == names, "missing or duplicate scheduler file"
        )
        paths.extend(f"{directory}/{name}" for name in names)
    return {name: _raw(folder / name) for name in paths}


def _export(root, output, admitted, delivery_case):
    folder, identity = output
    require(
        _private(folder) == identity and not any(folder.iterdir()), "scheduler directory changed"
    )
    data = _files(root, admitted, delivery_case)
    for name in DIRECTORIES:
        (folder / name).mkdir(mode=0o700)
    for name, raw in data.items():
        fd = os.open(folder / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        with os.fdopen(fd, "wb") as handle:
            handle.write(raw)
            handle.flush()
            os.fsync(handle.fileno())
    require(_files(folder, admitted, delivery_case) == data, "scheduler export mismatch")


def _message(start, version):
    # Match the exact message string carried by the native agentTurn payload.
    value = {k: start[k] for k in ("original", "candidate", "target")}
    return json.dumps(dict(**value, v=version), separators=(",", ":"))


def _coordinates(job, slot, start):
    # Frozen C-023 natural-slot identity and C-024 execution hash. Delivery
    # is checked separately because it is excluded from the native hash.
    parts = (job, "4", "natural", str(slot))
    key = "|".join(f"{len(s)}:{s}" for s in parts)
    occurrence = "occ:" + sha(key.encode())[:16]
    payload = dict(kind="agentTurn", message=_message(start, 10))
    return dict(
        job=job,
        revision=4,
        slot=slot,
        occurrence=occurrence,
        run="run:" + occurrence,
        request=occurrence,
        idempotency=occurrence,
        payloadHash="sha256:" + sha(encode(dict(agentId=AGENT, payload=payload))),
    )


def _definition(job):
    return {key: value for key, value in job.items() if key != "state"}


def _versions(data, events, start, call, admitted):
    versions = (9, 10, 9, 10) if admitted else (9,)
    previous = None
    for revision, version in enumerate(versions, 1):
        checkpoint = _json(data[f"revisions/{revision}.json"])
        require(
            type(checkpoint["version"]) is int
            and checkpoint["version"] == 3
            and len(checkpoint["jobs"]) == 1
            and checkpoint["occurrences"] == []
            and checkpoint["fences"] == {},
            "unexpected pre-run activity",
        )
        job = checkpoint["jobs"][0]
        slot = job["state"]["nextRunAtMs"]
        if revision == 1:
            created = job["createdAtMs"]
            # The fixed 00:07 Asia/Shanghai cron slot is 16:07 UTC.
            require(
                type(slot) is int
                and type(created) is int
                and slot == TEST_SLOT_MS
                and created == TEST_CREATED_MS
                and 0 < slot - created <= 86_400_000
                and slot % 86_400_000 == 58_020_000
                and job["updatedAtMs"] == created
                and encode(_coordinates(job["id"], slot, start)) == encode(call),
                "wrong projected slot",
            )
        require(
            job["id"] == call["job"]
            and job["agentId"] == AGENT
            and job["enabled"] is True
            and job["logicalKey"] == "fixture:revision"
            and job["name"] == "private-laboratory"
            and job["delivery"] == _target()
            and job["scheduleRevision"] == revision
            and job["schedule"] == dict(kind="cron", expr="7 0 * * *", tz="Asia/Shanghai")
            and job["createdAtMs"] == created
            and type(job["updatedAtMs"]) is int
            and job["revisionActivatedAtMs"]
            == job["updatedAtMs"]
            == TEST_CREATED_MS + (revision - 1) * 1000
            and created <= job["updatedAtMs"] < call["slot"]
            and job["state"] == dict(nextRunAtMs=call["slot"])
            and job["payload"] == dict(kind="agentTurn", message=_message(start, version))
            and job["deleteAfterRun"] is False
            and "retry" not in job,
            "job or revision changed",
        )
        digest = "sha256:" + sha(encode(_definition(job)))
        audit = events[revision - 1]
        require(
            audit["action"] == "self_service_mutation"
            and audit["operation"] == ("create" if revision == 1 else "update")
            and audit["operatorAgentId"] == audit["targetAgentId"] == AGENT
            and audit["jobId"] == call["job"]
            and audit["ts"] == job["updatedAtMs"]
            and audit.get("beforeDigest") == previous
            and audit["afterDigest"] == digest,
            "disconnected native revision history",
        )
        previous = digest
    return job


def _execution(doc, events, call, status):
    occurrence = doc["occurrences"][0]
    observed = dict(
        job=occurrence["jobId"],
        revision=occurrence["scheduleRevision"],
        occurrence=occurrence["occurrenceId"],
        run=occurrence["runId"],
        request=occurrence["requestId"],
        idempotency=occurrence["idempotencyKey"],
        payloadHash=occurrence["payloadHash"],
        slot=occurrence["nominalScheduledAt"],
    )
    # _versions independently checks the original slot and exact payload.
    # C-026 starts the deadline after taking the admission lock.
    # This synthetic scheduler holds its clock still for the entire turn.
    tick = call["slot"] + 1200
    deadline = tick + AGENT_TURN_SAFETY_TIMEOUT_MS
    history = [
        {"at": tick, "from": None, "to": "admitted", "reason": "natural occurrence reserved"},
        {
            "at": tick,
            "from": "admitted",
            "to": "running",
            "reason": "turn start evidence from invoker seam",
        },
        {
            "at": tick,
            "from": "running",
            "to": "succeeded",
            "reason": "invoker returned terminal success",
        },
    ]
    # Both pinned buildOccurrenceRecord implementations write v3 for new
    # admissions. Only legacy migration can produce a v2 record here.
    require(
        type(occurrence["recordSchemaVersion"]) is int
        and occurrence["recordSchemaVersion"] == 3
        and type(occurrence["executionDeadlineAtMs"]) is int
        and occurrence["executionDeadlineAtMs"] == deadline
        and encode(occurrence["history"]) == encode(history),
        "wrong native occurrence schema, deadline or history",
    )
    require(
        encode(observed) == encode(call)
        and occurrence["kind"] == "natural"
        and occurrence["ownerAgentId"] == AGENT
        and occurrence["nativeSessionId"] == "cron-run-" + call["occurrence"]
        and all(
            type(occurrence[field]) is int and occurrence[field] == tick
            for field in ("admittedAt", "startedAt", "endedAt")
        )
        and occurrence["state"] == occurrence["executionOutcome"] == "succeeded"
        and occurrence["deliveryStatus"] == status,
        "scheduler did not complete this natural occurrence",
    )
    job_state = doc["jobs"][0]["state"]
    require(
        job_state["lastRunStatus"] == job_state["lastStatus"] == "succeeded"
        and type(job_state["lastRunAtMs"]) is int
        and job_state["lastRunAtMs"] == tick
        and job_state["lastDeliveryStatus"] == status
        and job_state.get("lastDelivered", False) is (status == "delivered")
        and job_state["nextRunAtMs"] > tick,
        "wrong job terminal projection",
    )
    # turn_start logging is asynchronous. Check the exact multiset and
    # identities without imposing ordering on concurrent evidence writes.
    require(
        sorted(e["action"] for e in events)
        == sorted(
            [
                "occurrence_reserved",
                "router_admission",
                "turn_start",
                "router_admission",
                "outcome",
                "delivery",
            ]
        )
        and all(
            e["occurrenceId"] == call["occurrence"]
            and e["runId"] == call["run"]
            and type(e["ts"]) is int
            and e["ts"] == tick
            for e in events
        ),
        "duplicate or foreign scheduler event",
    )
    entry = {e["action"]: e for e in events}
    reserved, outcome = entry["occurrence_reserved"], entry["outcome"]
    router = [e for e in events if e["action"] == "router_admission"]
    expected_reservation = dict(
        action="occurrence_reserved",
        ts=tick,
        occurrenceId=call["occurrence"],
        runId=call["run"],
        jobId=call["job"],
        kind="natural",
        nominal=call["slot"],
        scheduleRevision=call["revision"],
        payloadHash=call["payloadHash"],
        executionDeadlineAtMs=deadline,
    )
    require(
        encode(reserved) == encode(expected_reservation)
        and outcome["jobId"] == call["job"]
        and outcome["reason"] == history[-1]["reason"]
        and {r["phase"] for r in router} == {"attempted", "accepted"}
        and all(r["requestId"] == call["request"] for r in router)
        and outcome["state"] == outcome["executionOutcome"] == "succeeded"
        and outcome["deliveryStatus"] == entry["delivery"]["deliveryStatus"] == status,
        "run log does not bind execution and delivery",
    )


def read_schedule(evidence, start, call, receipt, *, delivery_case="deliver"):
    """Read only worker files. A None receipt verifies a withheld projection."""
    try:
        return _observe(evidence, start, call, receipt, delivery_case)
    except (OSError, LookupError, TypeError, ValueError) as exc:
        raise RuntimeError("incomplete or malformed scheduler evidence") from exc


def _observe(evidence, start, call, receipt, delivery_case):
    _inputs(start, delivery_case)
    admitted = receipt is not None
    require(not admitted or _digest(receipt), "invalid original test receipt")
    folder = Path(evidence)
    require(
        folder.name == "scheduler" and folder.resolve(strict=True) == folder, "wrong evidence root"
    )
    _private(folder)
    require(
        {p.name for p in folder.iterdir()} == set(FILES + DIRECTORIES),
        "unexpected scheduler evidence",
    )
    data = _files(folder, admitted, delivery_case)
    events = [_json(line) for line in data["runs.jsonl"].splitlines()]
    doc = _json(data["jobs.json"])
    require(
        type(doc["version"]) is int
        and doc["version"] == 3
        and len(doc["jobs"]) == 1
        and doc["fences"] == {}
        and len(doc["occurrences"]) == int(admitted)
        and len(events) == (10 if admitted else 1),
        "unexpected occurrence or run count",
    )
    active = _versions(data, events, start, call, admitted)
    job = doc["jobs"][0]
    require(_definition(job) == _definition(active), "wrong final job")
    status = notification = artifact_sha = None
    if admitted:
        status = "delivered" if delivery_case == "deliver" else "not-delivered"
        _execution(doc, events[4:], call, status)
        artifact = data["artifacts/1.json"]
        artifact_sha = sha(artifact)
        require(
            encode(_json(artifact))
            == encode(dict(call=call, message=dict(**start, v=10), receipt=receipt)),
            "unrelated scheduler output",
        )
        expected = dict(call=call, destination=_target(), receipt=receipt)
        require(
            encode(_json(data["attempts/1.json"])) == encode(expected),
            "unrelated notification attempt",
        )
        if delivery_case != "fail-before":
            notification = _json(data["inbox/1.json"])
            require(
                encode(notification) == encode(expected)
                and data["inbox/1.json"] == data["attempts/1.json"],
                "different notification received",
            )
    else:
        require(data["jobs.json"] == data["revisions/1.json"], "withheld job changed")
    durable = dict(
        calendar="synthetic",
        revisionTimesMs=[e["ts"] for e in events if e["action"] == "self_service_mutation"],
        jobRevision=job["scheduleRevision"],
        version=_json(job["payload"]["message"])["v"],
        occurrences=len(doc["occurrences"]),
        deliveryStatus=status,
        jobsSha256=sha(data["jobs.json"]),
        artifactSha256=artifact_sha,
        files={name: sha(raw) for name, raw in data.items()},
    )
    return dict(
        deliveries=int("inbox/1.json" in data),
        deliveryAttempts=int("attempts/1.json" in data),
        deliveryStatus=status,
        deliveryTarget=job["delivery"],
        notification=notification,
        notificationSha256=sha(encode(notification)) if notification else None,
        durable=durable,
    )


def read_event(child):
    with selectors.DefaultSelector() as sel:
        sel.register(child.stdout, selectors.EVENT_READ)
        require(sel.select(timeout=25), "scheduler hung without a receipt")
        data = child.stdout.readline()
    if not data:
        raise RuntimeError("scheduler closed early")
    return _json(data)


def _stage_worker(root, installation):
    for name in DIRECTORIES:
        (root / name).mkdir(mode=0o700)
    seen = stage(root, installation, ["packages/scheduler/src", "packages/scheduler/package.json"])
    for rel in ("package.json", "dist/croner.js"):
        f = INSTALL / "node_modules" / "croner" / rel
        contents = f.read_bytes()
        if rel == "package.json":
            require(json.loads(contents)["version"] == "10.0.1", "test dependency moved")
        target = root / "node_modules" / "croner" / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(contents)
        seen["croner/" + rel] = sha(contents)
    shutil.copyfile(Path(__file__).with_name("schedule.mjs"), root / "schedule.mjs")
    return seen


def scheduled(installation, start, receiver, *, admit, delivery_case="deliver", evidence=None):
    _inputs(start, delivery_case)
    start = start.copy()
    require(installation in PINS, "unrecognized scheduler installation")
    with scratch() as root:
        if evidence is None:
            folder = root / "scheduler"
            folder.mkdir(mode=0o700)
            output = folder, _private(folder)
        else:
            output = _reserve(evidence)
        seen = _stage_worker(root, installation)
        with sp.Popen(
            sandbox(root, NODE, "schedule.mjs", delivery_case),
            env=env(root),
            cwd=root,
            stdin=sp.PIPE,
            stdout=sp.PIPE,
            stderr=sp.PIPE,
        ) as child:

            def send(row):
                child.stdin.write(encode(row) + b"\n")
                child.stdin.flush()

            try:
                send(start)
                planned = read_event(child)
                require(planned["phase"] == "projected", "missing roster coordinates")
                require(
                    planned["previous"] == 1
                    and encode(planned["call"])
                    == encode(_coordinates(planned["call"]["job"], TEST_SLOT_MS, start)),
                    "wrong synthetic projection before admission",
                )
                consent = admit(deepcopy(planned["call"]))
                require(type(consent) is bool, "missing native lab decision")
                send(dict(occurrence=planned["call"]["occurrence"], authorized=consent))
                opened = read_event(child)
                if not consent:
                    child.stdin.close()
                    require(
                        opened == dict(phase="withheld", oldRevision=planned["previous"], count=0)
                        and child.wait(timeout=10) == 0,
                        "unexpected scheduler activity",
                    )
                    _export(root, output, False, delivery_case)
                    read_schedule(
                        output[0], start, planned["call"], None, delivery_case=delivery_case
                    )
                    return opened
                require(opened["call"] == planned["call"], "late run substitution")
                require(
                    opened["phase"] == "entered" and opened["message"] == {**start, "v": 10},
                    "unrelated occurrence",
                )
                call = opened["call"]
                require(
                    call["revision"] == opened["revisions"][-1]
                    and call["request"] == call["idempotency"],
                    "identity drift",
                )
                receipt = receiver(deepcopy(call))
                require(_digest(receipt), "missing original test receipt")
                send(dict(run=call["run"], receipt=receipt))
                child.stdin.close()
                complete = read_event(child)
                require(child.wait(timeout=15) == 0, "abnormal scheduler close")
                require(
                    complete["phase"] == "complete"
                    and complete["call"] == call
                    and complete["accepted"] == receipt,
                    "unrelated business receipt",
                )
            finally:
                if child.poll() is None:
                    child.kill()
                child.wait(timeout=8)
                if child.returncode:
                    # This subprocess has only generated IDs and digests.
                    import sys

                    sys.stderr.write(child.stderr.read().decode(errors="replace")[-950:])
        _export(root, output, True, delivery_case)
        observed = read_schedule(output[0], start, call, receipt, delivery_case=delivery_case)
        require(
            all(
                complete[k] == observed[k]
                for k in ("deliveryStatus", "deliveryAttempts", "deliveries")
            )
            and complete["state"] == "succeeded"
            and complete["redirectRejected"]
            and complete["staleRejected"]
            and complete["foreignRejected"]
            and opened["revisions"] == [1, 2, 3, 4],
            "scheduler report disagrees with persisted facts",
        )
        return {
            "commit": PINS[installation][1],
            "files": len(seen),
            "moduleDigest": sha(encode(seen)),
            "revisions": opened["revisions"],
            **complete,
            **observed,
        }


if __name__ == "__main__":
    test = {k: sha(k.encode()) for k in ("original", "candidate", "target")}
    for name in PINS:
        print(json.dumps(scheduled(name, test, lambda c: sha(encode(c)), admit=lambda _: True)))
