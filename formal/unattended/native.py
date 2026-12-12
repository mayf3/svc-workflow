"""Native test partitions for this investigation. A new UDS and PG per partition."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_local import ADH, OWNER, ROOT, SUITES, WORK, setup
from isolate import require, run

LOOPBACK = ("auth::admission::tests::", "forum_sync::owner_assistance_wake_tests::")
CASES = {
    ADH: (12, ["--skip", "mission::worker", "--skip", "custody::rollout::"]),
    OWNER: (54, []),
    "01_migration_tests": (18, []),
    "25_workflow_assistance": (33, []),
    "26_workflow_assistance_http": (1, []),
    "37_assistance_a_max_limit": (1, []),
    "m5_assistance": (1, []),
    "m5_publication": (1, []),
    "m5_delegation": (1, []),
}


def binary(name):
    return WORK / "bin" / f"new_{name}"


def partitions():
    require(set(CASES) | {"m5_repair"} == set(SUITES), "suite plan changed")
    for name, (count, args) in CASES.items():
        yield name, name, count, args, (name == OWNER or name.startswith("m5_"))
    yield "handoff_rollout", ADH, 3, ["custody::rollout::"], False
    yield "lib_other", "lib", 265, ["--skip", LOOPBACK[0], "--skip", LOOPBACK[1]], True
    yield "lib_loopback", "lib", 49, [*LOOPBACK, "--include-ignored"], False
    listing = sp.check_output([binary("m5_repair"), "--list"], cwd=ROOT,
                              env=dict(HOME=str(WORK / "home"), TMPDIR=str(WORK / "tmp")),
                              text=True, timeout=45)
    names = re.findall(r"^(ledger::[\w:]+): test$", listing, re.M)
    require(len(set(names)) == len(names) == 15, "ledger selection changed")
    for i, test in enumerate(names):
        yield f"ledger_{i:02}", "m5_repair", 1, ["--exact", test], True


def gate_replays(logs):
    matched = re.findall(r"(gate\.[\w-]+) inputs 11/11, outputs MATCH 7/7, HTTP (\d+) replay (\d+)", logs)
    rows = (ROOT / "tests/m5_assistance/gate.tsv").read_text().splitlines()
    required_names = {row.split("\t", 1)[0] for row in rows}
    require({k for k, _, _ in matched} == required_names and len(matched) == len(required_names) == 14 and
            all(status == replay for _, status, replay in matched), "incomplete gate replay")
    return {key: int(status) for key, status, _ in matched}


def assess(name, expected_count, binary_digest, record, logs):
    # Protocol vector counts and Rust harness counts are independent.
    if name == "m5_assistance" and record["exit"] == 0:
        record["gate_replays"] = gate_replays(logs)
    return (type(expected_count) is int and record["binary_sha256"] == binary_digest and
            record["exit"] == 0 and record["passed"] == expected_count and
            not record["failed"] and not record["ignored"] and not record["failures"])


def summary_regression():
    # Recheck the exact lines that triggered the fda26e9 false negative.
    # Calibration only. Never insert a saved row into a live run.
    data = json.loads((Path(__file__).parent / "evidence/third_failed.json").read_bytes())
    raw, lines = data["m5_assistance"], data["gate_lines"]
    digest = raw["binary_sha256"]
    test = {k: v for k, v in raw.items() if k != "gate_replays"}
    count, _ = CASES["m5_assistance"]
    text = "\n".join(lines)
    require(assess("m5_assistance", count, digest, test, text) and test == raw,
            "one test with 14 vector replays must be accepted")
    require(not assess("m5_assistance", 14, digest, test, text), "mistook vectors for Rust tests")
    for sample in [lines[:-1], lines + lines[:1], [*lines[:-1], lines[-1].split(" replay ")[0] + " replay 599"]]:
        try:
            assess("m5_assistance", count, digest, test, "\n".join(sample))
        except RuntimeError as exc:
            require(str(exc) == "incomplete gate replay", "incidental summary failure")
        else:
            raise RuntimeError("incomplete, duplicate or inconsistent vector accepted")
    return dict(harness_tests=count, protocol_vectors=len(lines), rejected=4)


def execute(builds):
    records = {}
    failures = []
    started = time.monotonic()
    for label, name, expected, filters, tls in partitions():
        path = binary(name)
        require(hashlib.sha256(path.read_bytes()).hexdigest() == builds[name], "binary changed")
        record, logs = run(path, filters, transport=tls, timeout=600)
        # Raw failure logs may contain private fixture data. Keep them untracked.
        (WORK / "log" / f"native-{label}.log").write_text(logs)
        record.update(suite=name, filters=filters, tls_fixture=tls)
        ok = assess(name, expected, builds[name], record, logs)
        records[label] = record
        (WORK / "log" / "partitions.json").write_text(json.dumps(records, indent=2))
        if not ok:
            failures.append(label)
    require(not failures, "failed native partitions " + ", ".join(failures))
    return dict(partitions=records, passed=sum(v["passed"] for v in records.values()),
                elapsed_seconds=round(time.monotonic()-started, 2))


if __name__ == "__main__":
    setup()
    print(json.dumps(execute(json.loads((WORK / "log" / "new.out").read_bytes())), indent=2))
