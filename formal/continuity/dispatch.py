"""Bound the isolated release test to one occurrence, then reconcile notification.

A trial is a disposable test of the new definition in a different database.
It never enters the original membership. Only a verified recipient copy lets
the repair Owner proceed to the original job. There is no sender here.
"""

from bindings import e, root_key
from contract import start
from partition import partitions
from sources import encode, require, sha

FAIL = "fail-before"
LOST = "lost-ack"
TEST_CHANNEL = dict(mode="announce", channel="feishu", to="chat:fixture")


def delivery_case(scenario):
    return scenario if scenario in (FAIL, LOST) else "deliver"


def operation(before, inventory, call, publication):
    basis = start(before, inventory)
    require(
        publication
        and publication["version"] == 10
        and publication["immutable"] is True
        and call["revision"] == 4
        and basis["original"] == root_key(before[0]),
        "unbound release",
    )
    return sha(encode(["oc-dispatch-v1", basis, call, publication]))


def trial_result(trial, operation_key, publication):
    from native.canary import verify_canary

    proof = verify_canary(trial, operation_key)
    require(
        proof["call_sha256"] == operation_key
        and proof["definition_sha256"] == publication["definition"]
        and proof["graph_version"] == 10
        and proof["goal"] == "outline_review"
        and proof["instances"] == 1
        and proof["submissions"] == 2
        and proof["events"] == 3
        and proof["replayed"] == 3
        and proof["sent"] == proof["attempted"] == proof["delivered"] == 0
        and proof["queued"] == proof["kicks"] == 2
        and proof["forum"] == proof["wakes"] == 0
        and proof["business_due"] == 0
        and proof["due_counts"] == [0, 0, 0, 0]
        and proof["owner_denied"] is True
        and proof["execution_class"] == "NON_BUSINESS_TEST"
        and e.is_ref(proof["content_sha256"])
        and e.is_ref(proof["outline_sha256"]),
        "new release not exercised",
    )
    return sha(encode(["oc-version-test-v1", operation_key, proof]))


def arrived(call, receipt, job):
    # A missing or inconsistent independent readback never proves delivery.
    expected = dict(call=call, destination=TEST_CHANNEL, receipt=receipt)
    disk = job["durable"]
    return (
        job["deliveryTarget"] == TEST_CHANNEL
        and job["deliveryAttempts"] == 1
        and type(job["deliveries"]) is int
        and job["deliveries"] == 1
        and encode(job["notification"]) == encode(expected)
        and job["notificationSha256"] == sha(encode(expected))
        and disk["files"].get("inbox/1.json") is not None
        and disk["files"]["inbox/1.json"] == disk["files"]["attempts/1.json"]
    )


def valid_run(job, call, receipt, scenario):
    observed = job["durable"]
    status = "delivered" if delivery_case(scenario) == "deliver" else "not-delivered"
    require(
        job["phase"] == "complete"
        and job["state"] == "succeeded"
        and job["deliveryStatus"] == status == observed["deliveryStatus"]
        and job["accepted"] == receipt
        and job["call"] == call
        and job["deliveryTarget"] == TEST_CHANNEL
        and type(job["deliveryAttempts"]) is int
        and job["deliveryAttempts"] == 1
        and job["revisions"] == [1, 2, 3, 4]
        and call["revision"] == observed["jobRevision"] == 4
        and type(observed["occurrences"]) is int
        and observed["occurrences"] == 1
        and observed["version"] == 10
        and e.is_ref(observed["artifactSha256"])
        and observed["files"]["artifacts/1.json"] == observed["artifactSha256"]
        and job["staleRejected"] is True
        and job["foreignRejected"] is True
        and job["redirectRejected"] is True,
        "different applied version, run, artifact or delivery attempt",
    )
    if scenario == FAIL:
        require(
            job["deliveries"] == 0
            and job["notification"] is None
            and job["notificationSha256"] is None
            and "inbox/1.json" not in observed["files"],
            "absent notification has an effect",
        )
        return False
    require(arrived(call, receipt, job), "missing independent receipt")
    return True


def proof_of_test(batch, inventory):
    cohort = partitions(batch["opened"], batch["scenario"])[0]
    key = operation(cohort, inventory, batch["planned"], batch["public"])
    report = batch["trial"]
    require(
        report["raw"]["article"]["root"] not in {r["root"] for r in batch["opened"]}
        and report["provenance"]["binary_sha256"] == batch["build"]["binary_sha256"],
        "canary replaced original or changed build",
    )
    return trial_result(report, key, batch["public"])


def read_actual(local, batch, inventory):
    from schedules import read_schedule

    group = partitions(batch["opened"], batch["scenario"])[0]
    job = batch["schedule"]
    withheld = job["phase"] == "withheld"
    receipt = None if withheld else proof_of_test(batch, inventory)
    station = read_schedule(
        local / "scheduler",
        start(group, inventory),
        batch["planned"],
        receipt,
        delivery_case=delivery_case(batch["scenario"]),
    )
    if withheld:
        require(
            batch["trial"] is None
            and station["deliveries"] == station["deliveryAttempts"] == 0
            and station["durable"]["occurrences"] == 0
            and station["durable"]["version"] == 9
            and station["durable"]["jobRevision"] == 1
            and station["notification"] is None,
            "withheld run or delivery",
        )
    else:
        require(all(encode(job[k]) == encode(v) for k, v in station.items()), "worker and disk differ")
        valid_run(job, batch["planned"], receipt, batch["scenario"])
    return station
