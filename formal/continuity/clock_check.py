"""Isolated clocks only. No change to the machine clock or upstream scheduler."""

import json
import os
import subprocess as sp
from time import monotonic

from notification_check import inputs, receipt_for
from schedules import TEST_CREATED_MS, TEST_SLOT_MS, _stage_worker, read_event, scheduled
from sources import NODE, PINS, encode, env, require, sandbox, scratch, sha


def _crossing(root):
    # The original create is 10 s before 00:07. Shift only the first
    # authorized trial update by 20.524 s in this negative process.
    with sp.Popen(
        sandbox(root, NODE, "schedule.mjs", "deliver", "cross-slot"),
        env=env(root),
        cwd=root,
        stdin=sp.PIPE,
        stdout=sp.PIPE,
        stderr=sp.PIPE,
    ) as child:
        try:
            child.stdin.write(encode(inputs()) + b"\n")
            child.stdin.flush()
            projected = read_event(child)
            call = projected["call"]
            require(
                projected["phase"] == "projected" and call["slot"] == TEST_SLOT_MS,
                "missing original slot",
            )
            child.stdin.write(encode(dict(occurrence=call["occurrence"], authorized=True)) + b"\n")
            child.stdin.close()
            require(
                child.wait(timeout=8) == 1
                and not child.stdout.read()
                and b"OC_PROJECTED_SLOT_MOVED" in child.stderr.read(),
                "late trial was not stopped",
            )
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
    doc = json.loads((root / "jobs.json").read_bytes())
    (job,) = doc["jobs"]
    first = json.loads((root / "revisions/1.json").read_bytes())["jobs"][0]
    events = [json.loads(line) for line in (root / "runs.jsonl").read_bytes().splitlines()]
    require(
        first["id"] == job["id"] == call["job"]
        and first["createdAtMs"] == TEST_CREATED_MS
        and first["state"]["nextRunAtMs"] == call["slot"]
        and job["scheduleRevision"] == 2
        and job["updatedAtMs"] == TEST_CREATED_MS + 20_524
        and job["state"]["nextRunAtMs"] == TEST_SLOT_MS + 86_400_000
        and [e["operation"] for e in events] == ["create", "update"]
        and doc["occurrences"] == []
        and all(
            not any((root / folder).iterdir()) for folder in ("artifacts", "attempts", "inbox")
        ),
        "stale slot ran or created a notification",
    )
    return dict(
        projected=call["slot"],
        shifted=job["state"]["nextRunAtMs"],
        elapsedCalendarMs=job["updatedAtMs"] - first["createdAtMs"],
        occurrences=0,
    )


def _contention(root):
    # A private live Owner holds the actual mutation path. The worker uses
    # a 100 ms lock timeout. A frozen lock clock hits the outer timeout.
    lock = root / "jobs.json.lock"
    holder = encode(dict(pid=os.getpid(), token="test-only", createdAtMs=TEST_CREATED_MS))
    lock.write_bytes(holder)
    began = monotonic()
    child = sp.run(
        sandbox(root, NODE, "schedule.mjs", "deliver", "lock-timeout"),
        env=env(root),
        cwd=root,
        input=encode(inputs()) + b"\n",
        capture_output=True,
        timeout=5,
    )
    elapsed = monotonic() - began
    require(
        child.returncode == 1
        and b"OC_CLOCK_LOCK_internal_error" in child.stderr
        and not child.stdout
        and elapsed >= 0.1
        and lock.read_bytes() == holder
        and not (root / "jobs.json").exists(),
        "unbounded lock or mutation under contention",
    )
    return dict(timeoutMs=100, observedMs=round(elapsed * 1000), preserved=True)


def run():
    result = {}
    for key, (_, head) in PINS.items():
        job = scheduled(key, inputs(), receipt_for, admit=lambda _: True)
        require(
            job["call"]["slot"] == TEST_SLOT_MS
            and job["durable"]["calendar"] == "synthetic"
            and job["durable"]["revisionTimesMs"] == [TEST_CREATED_MS + i * 1000 for i in range(4)]
            and [(x["ms"], x["due"]) for x in job["boundary"]]
            == [(0, False), (5, False), (999, False), (1000, True), (1200, True)]
            and job["state"] == "succeeded"
            and job["deliveries"] == 1,
            "virtual calendar changed",
        )
        checks = dict(
            commit=head,
            slot=job["call"]["slot"],
            clock=job["durable"]["revisionTimesMs"],
            boundary=job["boundary"],
        )
        for label, check in (("late", _crossing), ("lock", _contention)):
            with scratch() as root:
                seen = _stage_worker(root, key)
                require(sha(encode(seen)) == job["moduleDigest"], "different upstream probes")
                checks[label] = check(root)
        result[key] = checks
    return result


if __name__ == "__main__":
    os.umask(0o077)
    print(json.dumps(run(), sort_keys=True, indent=2))
