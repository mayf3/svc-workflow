#!/usr/bin/env python3
"""Bind the MVCC trial to the frozen Git tree and each actual PostgreSQL backend."""

import argparse
from datetime import datetime, timedelta, timezone
import hashlib
import json
from pathlib import Path
import re
import subprocess


HEAD = "a22a0180ebf0775d42f9e54f09eed33a2de9ed25"
OVERLAYS = {"tests/visit_activation_v1/wake_receipts.rs", "tests/visit_activation_v1/mvcc_commit_probe.rs"}
MILLISECOND = timedelta(milliseconds=1)


def sha(payload):
    return hashlib.sha256(payload).hexdigest()


def git(repo, *args, data=None):
    return subprocess.check_output(["git", "-C", str(repo), *args], input=data)


def input_differences(repo, manifest):
    requests = b"".join(f"{HEAD}:{path}\n".encode() for path in manifest)
    result = git(repo, "cat-file", "--batch", data=requests)
    offset = 0
    differences = {}
    for name, expected in manifest.items():
        assert sha((repo / name).read_bytes()) == expected
        end = result.index(b"\n", offset)
        header = result[offset:end].split()
        offset = end + 1
        if header[-1] == b"missing":
            actual = None
        else:
            assert header[1] == b"blob"
            size = int(header[2])
            actual = sha(result[offset:offset + size])
            assert result[offset + size:offset + size + 1] == b"\n"
            offset += size + 1
        if expected != actual:
            differences[name] = {"manifest": expected, "git_head": actual}
    assert offset == len(result)
    return differences


def log_records(lines):
    result = []
    for line_num, line in enumerate(lines, 1):
        match = re.match(r"^([\d-]+ [\d:.]+) UTC \[(\d+)\] \d+ LOG:  (.+)$", line)
        if match:
            stamp = datetime.fromisoformat(match.group(1)).replace(tzinfo=timezone.utc)
            result.append((line_num, stamp, int(match.group(2)), match.group(3)))
    return result


def execute(records, pid, statement):
    return [entry for entry in records if entry[2] == pid
            and re.search(r"\bexecute \S+: " + re.escape(statement) + r"$", entry[3])]


def detail(entry, raw):
    return {"line": entry[0], "wall_millisecond_utc": entry[1].isoformat(), "text": raw[entry[0] - 1]}


def decode_pg_time(postgres_time):
    return datetime.fromisoformat(postgres_time)


def check_observation(row, records, raw):
    pid = row["b_pid"]
    clock_query, = execute(records, pid, "SELECT now()::timestamptz")
    lock_query, = execute(records, pid, "SELECT workflow_state_version, current_node_visit_id, cancelled, archived_at")
    assert "FOR UPDATE" in "\n".join(raw[lock_query[0]:lock_query[0] + 6])
    park, = [entry for entry in records if entry[2] == pid and entry[3].startswith("WAKE_MVCC_PARK ")]
    resume, = [entry for entry in records if entry[2] == pid and entry[3].startswith("WAKE_MVCC_RESUME ")]
    assert all(f"command={row['command_id']}" in entry[3] for entry in (park, resume))
    park_parts = re.search(r"previous=(.+?) sample=(.+?) created=(.+?) wall=(.+)$", park[3]).groups()
    previous, sample, created, parked_wall = map(decode_pg_time, park_parts)
    resumed_wall = decode_pg_time(resume[3].split(" wall=")[1])
    assert previous == datetime.fromisoformat(row["eligibility_boundary_t"])
    assert sample == datetime.fromisoformat(row["application_clock_sample"])
    assert created == datetime.fromisoformat(row["eligibility_created_at"]) == datetime.fromisoformat(row["b_tx_start"])
    first_commit, replay_commit = [entry for entry in records if entry[2] == pid
                                    and entry[0] > resume[0] and entry[3].endswith("statement: COMMIT")]
    rr = execute(records, row["actual_reader_pid"], "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
    assert len(rr) == 3
    due_queries = [entry for entry in records if entry[2] == row["actual_reader_pid"]
                   and re.search(r"\bexecute \S+:\s*$", entry[3])
                   and 'SELECT a.activation_id           AS "dispatchIntentId"' in raw[entry[0]]]
    assert len(due_queries) == 3
    due_commits = [entry for entry in records if entry[2] == row["actual_reader_pid"]
                   and entry[3].endswith("statement: COMMIT")]
    assert len(due_commits) == 3
    for isolated, read, committed in zip(rr, due_queries, due_commits):
        assert isolated[0] < read[0] < committed[0]
    assert lock_query[0] < clock_query[0] < park[0] < rr[0][0] < rr[1][0] < due_commits[1][0] < resume[0]
    assert resume[0] < first_commit[0] < rr[2][0] < due_commits[2][0] < replay_commit[0]
    assert parked_wall < datetime.fromisoformat(row["insert_parked_observed_at"])
    assert row["a_pid"] in row["insert_blocking_pids"] and row["writer_still_parked_after_read"]
    assert row["writer_receipt_rows_visible_during_wait"] == 0
    assert row["other_writer_now_is_native"] and row["same_key_replay_unchanged"]
    assert sample <= parked_wall < previous
    assert resumed_wall < datetime.fromisoformat(row["after_wake_response"])
    start, end = map(datetime.fromisoformat, row["reader_start_bracket"])
    assert start - MILLISECOND <= due_queries[1][1] <= end < resumed_wall
    real_shadow = [entry for entry in records if entry[2] == pid and entry[3].startswith("WAKE_MVCC_CLOCK ")]
    if row["variant"] == "SamplePostLockWall":
        shadow, = real_shadow
        shadow_start, shadow_sample = re.search(r"transaction_start=(.+?) sample=(.+?) query=SELECT now\(\)::timestamptz$", shadow[3]).groups()
        assert lock_query[0] < shadow[0] < clock_query[0]
        assert decode_pg_time(shadow_start) == created < sample == decode_pg_time(shadow_sample)
    else:
        assert not real_shadow and sample == created
    if row["case"] == "cross-before-commit":
        before = row["actual_due_while_uncommitted"]
        after = row["actual_due_after_commit"]
        assert before["dispatchIntentId"] == after["dispatchIntentId"]
        assert sample == datetime.fromisoformat(after["nextEligibleAt"]) < previous == datetime.fromisoformat(before["nextEligibleAt"]) < start
        assert first_commit[1] > previous
    else:
        assert row["actual_due_while_uncommitted"] is None and first_commit[1] < previous
    row["verified_postgres_witnesses"] = {
        "actual_row_lock_completion": detail(lock_query, raw),
        "actual_application_clock_query": detail(clock_query, raw),
        "writer_only_substituted_clock_actual_sample": [detail(item, raw) for item in real_shadow],
        "actual_after_insert_barrier_entered": detail(park, raw),
        "separate_actual_due_reader_repeatable_read": [detail(item, raw) for item in rr],
        "separate_actual_due_reader_select": [detail(item, raw) for item in due_queries],
        "separate_actual_due_reader_commits": [detail(item, raw) for item in due_commits],
        "actual_after_insert_barrier_released": detail(resume, raw),
        "actual_first_writer_commit": detail(first_commit, raw),
        "actual_same_key_replay_transaction_commit": detail(replay_commit, raw),
    }
    return row


def verify(run):
    raw_receipt = (run / "regression-receipt.json").read_bytes()
    receipt = json.loads(raw_receipt)
    repo = Path(receipt["repository"])
    assert receipt["source_head"] == HEAD == git(repo, "rev-parse", "HEAD").decode().strip()
    assert receipt["status"] == "PASS_LOCAL_PG_REGRESSIONS"
    assert receipt["owned_postgres_stopped"] and receipt["cluster_ownership_verified_before_writes"]
    manifest_bytes = (run / "source-manifest.json").read_bytes()
    patch = run.parent / "mvcc-commit-test.overlay.diff"
    assert sha(manifest_bytes) == receipt["source_manifest_sha256"]
    assert sha(patch.read_bytes()) == receipt["test_overlay_sha256"]
    assert sha((run.parent / "run-mvcc.py").read_bytes()) == receipt["runner_sha256"]
    git(repo, "apply", "--reverse", "--check", str(patch))
    manifest = json.loads(manifest_bytes)
    differences = input_differences(repo, manifest)
    assert differences.keys() == OVERLAYS
    dirty = git(repo, "status", "--short", "--untracked-files=all").decode().splitlines()
    assert {line[3:] for line in dirty} == OVERLAYS
    assert receipt["sources_unchanged"]
    assert receipt["commands"][0]["test_counts"] == [{"passed": 4, "failed": 0, "ignored": 0}]

    stdout = (run / "wake-mvcc.stdout.log").read_bytes()
    postgres = (run / "postgres.log").read_bytes()
    raw = postgres.decode().splitlines()
    records = log_records(raw)
    observations = [check_observation(json.loads(line.split("WAKE_MVCC_OBS ", 1)[1]), records, raw)
                    for line in stdout.decode().splitlines() if "WAKE_MVCC_OBS " in line]
    assert len(observations) == 4
    assert {(row["variant"], row["case"]) for row in observations} == {
        (clock, scenario) for clock in ("NativeNow", "SamplePostLockWall")
        for scenario in ("commit-before-t", "cross-before-commit")
    }
    return {"source_head": HEAD, "source_manifest_sha256": sha(manifest_bytes), "input_count": len(manifest),
            "git_blob_matches": len(manifest) - len(differences), "test_only_overlay": differences,
            "test_overlay_sha256": receipt["test_overlay_sha256"], "stored_receipt_sha256": sha(raw_receipt),
            "native_stdout_sha256": sha(stdout), "postgres_statement_log_sha256": sha(postgres),
            "observations": observations}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    print(json.dumps(verify(parser.parse_args().run.resolve()), indent=2))
