#!/usr/bin/env python3
"""Bind the recorded Wake lock-wait diagnostic to Git and same-PID SQL logs."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import subprocess


HEAD = "a22a0180ebf0775d42f9e54f09eed33a2de9ed25"
OVERLAYS = {"tests/visit_activation_v1/wake_receipts.rs", "tests/visit_activation_v1/lock_wait_probe.rs"}


def sha(payload):
    return hashlib.sha256(payload).hexdigest()


def git(repo, *args, data=None):
    return subprocess.check_output(["git", "-C", str(repo), *args], input=data)


def blob_hashes(repo, manifest):
    batch = b"".join(f"{HEAD}:{path}\n".encode() for path in manifest)
    raw = git(repo, "cat-file", "--batch", data=batch)
    offset = 0
    hashes = {}
    for path in manifest:
        end = raw.index(b"\n", offset)
        header = raw[offset:end].split()
        offset = end + 1
        if header[-1] == b"missing":
            hashes[path] = None
        else:
            assert header[1] == b"blob"
            size = int(header[2])
            hashes[path] = sha(raw[offset:offset + size])
            assert raw[offset + size:offset + size + 1] == b"\n"
            offset += size + 1
    assert offset == len(raw)
    return hashes


def parse(value):
    return datetime.fromisoformat(value)


def verify(run):
    raw_receipt = (run / "regression-receipt.json").read_bytes()
    receipt = json.loads(raw_receipt)
    repo = Path(receipt["repository"])
    assert receipt["source_head"] == HEAD == git(repo, "rev-parse", "HEAD").decode().strip()
    assert receipt["status"] == "PASS_LOCAL_PG_REGRESSIONS"
    assert receipt["owned_postgres_stopped"] and receipt["cluster_ownership_verified_before_writes"]
    raw_manifest = (run / "source-manifest.json").read_bytes()
    patch = run.parent / "lock-wait-test.overlay.diff"
    assert sha(raw_manifest) == receipt["source_manifest_sha256"]
    assert sha(patch.read_bytes()) == receipt["test_overlay_sha256"]
    git(repo, "apply", "--reverse", "--check", str(patch))
    manifest = json.loads(raw_manifest)
    assert all((repo / key).is_file() and sha((repo / key).read_bytes()) == value for key, value in manifest.items())
    git_hashes = blob_hashes(repo, manifest)
    differences = {key: {"manifest": value, "git_head": git_hashes[key]}
                   for key, value in manifest.items() if git_hashes[key] != value}
    assert differences.keys() == OVERLAYS
    dirty = git(repo, "status", "--short", "--untracked-files=all").decode().splitlines()
    assert {line[3:] for line in dirty} == OVERLAYS
    assert receipt["sources_unchanged"]

    stdout_path = run / "wake-lock.stdout.log"
    postgres_path = run / "postgres.log"
    postgres = postgres_path.read_text().splitlines()
    observations = []
    for output in stdout_path.read_text().splitlines():
        if "WAKE_LOCK_OBS " not in output:
            continue
        row = json.loads(output.split("WAKE_LOCK_OBS ", 1)[1])
        locks = row["locks"]
        pid = locks["b_pid"]
        traced = [(n, text) for n, text in enumerate(postgres, 1)
                  if f"[{pid}]" in text and "execute " in text and "SELECT now()::timestamptz" in text]
        assert len(traced) == 1
        n, trace = traced[0]
        stamp = re.match(r"^([\d-]+ [\d:.]+) UTC", trace).group(1)
        wall = datetime.fromisoformat(stamp).replace(tzinfo=timezone.utc)
        due = parse(row["target_initial_eligibility"])
        observed = parse(row["observed_b_transaction_now"])
        before = parse(row["clock_before_a_commit"])
        completion = parse(row["clock_after_b_complete"])
        assert observed == parse(locks["b_xact_start"]) < wall <= completion
        assert locks["a_pid"] in locks["blocking_pids"] and locks["still_blocked_after_due_reader"]
        # The PG statement log is millisecond precision. The cross-case
        # classification relies on the wider, explicitly measured wall bracket.
        wall_outcome = "ALREADY_DUE" if due <= before else "APPLIED" if due > completion else "UNKNOWN"
        assert wall_outcome == row["post_lock_wall_clock_counterfactual"]
        row.pop("principle", None)
        row["scope"] = "Only transaction-time Wake writes executed. Wall-clock outcomes describe the counterfactual guard."
        row["same_b_backend_select_now_wall_log"] = {"line": n, "text": trace, "wall_timestamp_utc": wall.isoformat()}
        row["hypothetical_wall_clock_effects"] = (
            "ALREADY_DUE: no eligibility/business Event/version update" if wall_outcome == "ALREADY_DUE"
            else "APPLIED: write-time semantics require a separate decision; if post-lock wall time supplies db_now, the new key/payload use it and DEFAULT now() timestamps retain transaction start")
        observations.append(row)
    assert len(observations) == 3
    cross = next(row for row in observations if row["case"] == "CrossedWhileWaiting")
    assert cross["due_feed_initial"] is None
    assert parse(cross["due_feed_while_locked"]["nextEligibleAt"]) == parse(cross["target_initial_eligibility"])
    assert parse(cross["due_feed_after"]["nextEligibleAt"]) == parse(cross["observed_b_transaction_now"])
    verification = {"source_head": HEAD, "source_manifest_sha256": sha(raw_manifest),
                    "git_blob_matches": len(manifest) - len(differences), "input_count": len(manifest),
                    "test_only_overlay": differences, "test_overlay_sha256": receipt["test_overlay_sha256"],
                    "stored_receipt_sha256": sha(raw_receipt), "native_stdout_sha256": sha(stdout_path.read_bytes()),
                    "postgres_statement_log_sha256": sha(postgres_path.read_bytes()), "observations": observations}
    return verification


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    arguments = parser.parse_args()
    print(json.dumps(verify(arguments.run.resolve()), indent=2))


if __name__ == "__main__":
    main()
