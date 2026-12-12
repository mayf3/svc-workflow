"""D-007 isolated notification controls for both pinned Core schedulers."""

from contextlib import chdir
from copy import deepcopy
import json
import os
from pathlib import Path
import shutil

from schedules import CASES, read_schedule, scheduled
from sources import PINS, encode, require, scratch, sha


def inputs():
    return {key: sha(("synthetic " + key).encode()) for key in ("original", "candidate", "target")}


def receipt_for(call):
    return sha(encode({"testOutcome": "simulated repair", "call": call}))


def _worker(key, case, path):
    # Only the synthetic laboratory is invoked. The supervisor cannot use
    # this process's in-memory recording as evidence after it exits.
    with chdir(path):
        calls = []
        planned = []

        def admit(call):
            planned.append(call)
            return case != "withheld"

        def receive(call):
            calls.append(call)
            return receipt_for(call)

        if case in ("deliver", "withheld"):
            (path / "scheduler").mkdir(mode=0o700)
        mode = "deliver" if case == "withheld" else case
        result = scheduled(
            key,
            inputs(),
            receive,
            admit=admit,
            delivery_case=mode,
            evidence=Path.cwd() / "scheduler",
        )
        require(
            len(planned) == 1 and calls == ([] if case == "withheld" else planned),
            "wrong callback count",
        )
        with Path("result.json").open("xb") as stream:
            stream.write(encode(dict(planned=planned[0], result=result)))


def _trial(root, key, case):
    path = root / (key + "-" + case)
    path.mkdir(mode=0o700)
    pid = os.fork()
    if not pid:
        try:
            _worker(key, case, path)
        except Exception:
            import traceback

            traceback.print_exc()
            os._exit(1)
        os._exit(0)
    _, status = os.waitpid(pid, 0)
    require(os.waitstatus_to_exitcode(status) == 0, "isolated scheduler worker failed")
    answer = json.loads((path / "result.json").read_bytes())
    planned, result = answer["planned"], answer["result"]
    withheld = case == "withheld"
    mode = "deliver" if withheld else case
    receipt = None if withheld else receipt_for(planned)
    folder = path / "scheduler"
    disk = read_schedule(folder, inputs(), planned, receipt, delivery_case=mode)
    if withheld:
        require(
            result == {"phase": "withheld", "oldRevision": 1, "count": 0}
            and disk["durable"]["jobRevision"] == 1
            and disk["durable"]["version"] == 9
            and disk["durable"]["occurrences"]
            == disk["deliveryAttempts"]
            == disk["deliveries"]
            == 0
            and disk["deliveryStatus"]
            is disk["notification"]
            is disk["durable"]["artifactSha256"]
            is None,
            "withheld execution or delivery",
        )
    else:
        require(
            all(result[k] == value for k, value in disk.items())
            and result["call"] == planned
            and result["commit"] == PINS[key][1]
            and result["accepted"] == receipt
            and result["state"] == "succeeded"
            and result["revisions"] == [1, 2, 3, 4]
            and result["redirectRejected"]
            and result["staleRejected"]
            and result["foreignRejected"]
            and disk["durable"]["occurrences"] == disk["deliveryAttempts"] == 1
            and disk["deliveryStatus"] == ("delivered" if case == "deliver" else "not-delivered")
            and disk["deliveries"] == (0 if case == "fail-before" else 1),
            "execution, delivery or receipt count mismatch",
        )
        require(
            (disk["notification"] is None)
            if case == "fail-before"
            else disk["notification"]
            == dict(
                call=planned,
                receipt=receipt,
                destination={"mode": "announce", "channel": "feishu", "to": "chat:fixture"},
            ),
            "notification not bound to this occurrence",
        )
    return dict(planned=planned, result=result, observed=disk)


TIMING_CHANGES = (
    "schema-v2",
    "schema-missing",
    "schema-type",
    "store-version-type",
    "deadline",
    "reserved-deadline",
    "paired-deadlines",
    "missing-deadline",
    "missing-reserved-deadline",
    "history.0",
    "history.1",
    "history.2",
    "history-missing",
    "history-type",
    "paired-reasons",
)


def _change_timing(folder, change):
    storage, audit = folder / "jobs.json", folder / "runs.jsonl"
    doc = json.loads(storage.read_bytes())
    record = doc["occurrences"][0]
    events = [json.loads(line) for line in audit.read_bytes().splitlines()]
    reserved = next(e for e in events if e["action"] == "occurrence_reserved")
    if change == "schema-v2":
        record["recordSchemaVersion"] = 2
    elif change == "schema-missing":
        del record["recordSchemaVersion"]
    elif change == "schema-type":
        record["recordSchemaVersion"] = 3.0
    elif change == "store-version-type":
        doc["version"] = 3.0
    elif change == "deadline":
        record["executionDeadlineAtMs"] += 1
    elif change == "reserved-deadline":
        reserved["executionDeadlineAtMs"] += 1
    elif change == "missing-reserved-deadline":
        del reserved["executionDeadlineAtMs"]
    elif change == "paired-deadlines":
        # Same wrong nominal origin in both places instead of locked admission.
        span = record["executionDeadlineAtMs"] - record["admittedAt"]
        record["executionDeadlineAtMs"] = reserved["executionDeadlineAtMs"] = (
            reserved["nominal"] + span
        )
    elif change == "missing-deadline":
        del record["executionDeadlineAtMs"]
    elif change == "history-missing":
        del record["history"][1]["at"]
    elif change == "history-type":
        record["history"][1]["at"] = float(record["startedAt"])
    elif change == "paired-reasons":
        outcome = next(e for e in events if e["action"] == "outcome")
        record["history"][-1]["reason"] = outcome["reason"] = "unrelated success"
    else:
        record["history"][int(change.split(".")[1])]["at"] += 1
    audit_only = change in ("reserved-deadline", "missing-reserved-deadline")
    if not audit_only:
        storage.write_bytes(encode(doc))
    if audit_only or change in ("paired-deadlines", "paired-reasons"):
        audit.write_bytes(b"".join(encode(e) + b"\n" for e in events))


def _reject(root, key, cases):
    # All substitutions are on copies after exit. The original evidence
    # remains available to distinguish lost acknowledgement from absence.
    proven = cases["deliver"]["planned"]
    bad = []
    changes = [
        *("call." + k for k in proven),
        "destination",
        "receipt",
        "copy",
        "extra-attempt",
        "missing",
        "foreign",
        "artifact",
        "revision",
        "outcome",
        "target",
        "log",
        "lost-ack",
        "withheld",
        *TIMING_CHANGES,
    ]
    for change in changes:
        case = change if change in ("lost-ack", "withheld") else "deliver"
        planned = cases[case]["planned"]
        receipt = None if case == "withheld" else receipt_for(planned)
        mode = "lost-ack" if case == "lost-ack" else "deliver"
        with scratch() as temp:
            folder = temp / "scheduler"
            shutil.copytree(root / (key + "-" + case) / "scheduler", folder)
            inbox = folder / "inbox/1.json"
            if change in TIMING_CHANGES:
                _change_timing(folder, change)
            elif change == "withheld":
                shutil.copyfile(root / (key + "-deliver") / "scheduler/inbox/1.json", inbox)
                inbox.chmod(0o600)
            elif change == "lost-ack" or change == "missing":
                inbox.unlink()
            elif change == "copy":
                shutil.copy(inbox, folder / "inbox/2.json")
            elif change == "extra-attempt":
                shutil.copy(inbox, folder / "attempts/2.json")
            elif change == "foreign":
                shutil.copyfile(root / (key + "-lost-ack") / "scheduler/inbox/1.json", inbox)
            elif change == "artifact":
                output = folder / "artifacts/1.json"
                data = json.loads(output.read_bytes())
                data["receipt"] = sha(b"different original")
                output.write_bytes(encode(data))
            elif change == "revision":
                shutil.copyfile(folder / "revisions/2.json", folder / "revisions/3.json")
            elif change in ("outcome", "target"):
                storage = folder / "jobs.json"
                job = json.loads(storage.read_bytes())
                if change == "outcome":
                    job["occurrences"][0]["deliveryStatus"] = "not-delivered"
                else:
                    job["jobs"][0]["delivery"]["to"] = "other-fixture"
                storage.write_bytes(encode(job))
            elif change == "log":
                audit = folder / "runs.jsonl"
                audit.write_bytes(
                    audit.read_bytes() + audit.read_bytes().splitlines(keepends=True)[-1]
                )
            else:
                notification = deepcopy(cases["deliver"]["observed"]["notification"])
                if change == "destination":
                    notification["destination"]["to"] = "other-fixture"
                elif change == "receipt":
                    notification["receipt"] = sha(b"another receipt")
                else:
                    field = change.split(".")[1]
                    notification["call"][field] = cases["lost-ack"]["planned"][field]
                    if notification["call"][field] == proven[field]:
                        notification["call"][field] = (
                            proven[field] + 1
                            if type(proven[field]) is int
                            else "sha256:" + sha(b"different payload")
                        )
                # Alter both sides together so byte equality alone cannot pass.
                for name in ("inbox", "attempts"):
                    (folder / name / "1.json").write_bytes(encode(notification))
            try:
                read_schedule(folder, inputs(), planned, receipt, delivery_case=mode)
            except RuntimeError:
                bad.append(change)
            else:
                raise RuntimeError(f"changed scheduler evidence accepted for {change}")
    return bad


def run():
    result = {}
    with scratch() as root:
        for key in PINS:
            cases = {case: _trial(root, key, case) for case in (*CASES, "withheld")}
            result[key] = dict(cases=cases, rejected=_reject(root, key, cases))
    return result


if __name__ == "__main__":
    os.umask(0o077)
    print(json.dumps(run(), sort_keys=True, indent=2))
