"""Pair the earlier Svc regression cohorts. Their fixtures, unlike the
11 handoff probes, intentionally differ. Never infer a quality rate for
the deployed service from these counts.
"""
import hashlib
from pathlib import Path
import tempfile

from build_local import BASE, COMPAT, ROOT, SOCKET_FIXTURES, WORK, apply_adapters, archive
from isolate import CORRUPTION_TESTS, require, run

READ = "preservation::exact_fixture_shared_reads_and_cti_bytes_remain_unchanged"


def plan(old):
    for suite, args, size in zip(COMPAT, [["query_"], [], ["upgrade::"], ["concurrent_"], []],
                                [41, 4 if old else 5, 2, 2, 23], strict=True):
        extra = CORRUPTION_TESTS.get(suite, ())
        if extra:
            yield suite, suite + "_corruption", ["--exact", *extra], len(extra)
            for name in extra:
                args.extend(["--skip", name])
        yield suite, suite, args, size - len(extra)


def comparison(before, after):
    result = dict(base=BASE, adapter_commit=SOCKET_FIXTURES,
                  change="paired regression suites with corrected fixtures and one new duplicate control")
    with tempfile.TemporaryDirectory(dir=WORK, prefix="compat-") as tmp:
        folder = Path(tmp)
        archive(BASE, folder)
        result["private_test_adapters"] = apply_adapters(folder)
        for tag, builds, src in [("base", before, folder), ("new", after, ROOT)]:
            old = tag == "base"
            rows = {}
            evidence = {}
            for suite, label, args, size in plan(old):
                binary = WORK / "bin" / f"{tag}_{suite}"
                require(hashlib.sha256(binary.read_bytes()).hexdigest() == builds[suite], "stale binary")
                fault = label.endswith("_corruption")
                row, logs = run(binary, args, source=src, transport=not fault, timeout=900)
                (WORK / "log" / f"compat-{tag}-{label}.log").write_text(logs)
                row.update(filters=args)
                rows[label] = row
                require(row["binary_sha256"] == builds[suite] and not row["ignored"] and
                        row["passed"] + row["failed"] == size and
                        row["exit"] == (101 if row["failed"] else 0) and
                        len(row["failures"]) == row["failed"] and
                        row.get("disposable_fault_injection_only", False) == fault,
                        f"{tag} unexpected coverage or execution {label}")
                require(old or not row["failed"], f"candidate regression {label} {row['failures']}")
                if old:
                    evidence.setdefault(suite[:2], []).append(logs)
            if old:
                markers = [("17", "DuplicateActiveExternalReference", 5),
                           ("37", "active_external_reference_conflict", 1),
                           ("45", "function workflow_m5_writer(uuid) does not exist", 2),
                           ("67", "AdmissionFailed(Unavailable)", 9),
                           ("67", "admission_legacy_input", 1)]
                # Do not require a race-sensitive observation to recur.
                for suite, marker, minimum in markers:
                    require("\n".join(evidence[suite]).count(marker) >= minimum,
                            f"missing earlier regression signal {suite}/{marker}")
                for suite in evidence:
                    require("permission denied to set parameter" not in "\n".join(evidence[suite]),
                            "old suite did not reach its actual failure")
                require("left: 1" in "\n".join(evidence["47"]) or not rows[COMPAT[3]]["failed"],
                        "unrelated concurrency control failure")
            result[tag] = dict(partitions=rows, passed=sum(r["passed"] for r in rows.values()),
                               failed=sum(r["failed"] for r in rows.values()))

        # On the exact same v43 data. The separate mission checks the v43→44 upgrade.
        suite = COMPAT[-1]
        record, _ = run(WORK / "bin" / f"new_{suite}", ["--exact", READ],
                        prior_read=(WORK / "bin" / f"base_{suite}", folder))
        require(record.get("identical") and record["previous_binary_sha256"] == before[suite] and
                record["binary_sha256"] == after[suite], "mixed version readback")
        result["same_v43_snapshot"] = record
    return result

CENSUS = ("46da7fb159605b214252098efc03378c8d18fb28:"
          "formal/m5distributed/autonomy/round4/accepted/record/rechecks/census.json")


def check_history(commit, old, stable, cohorts):
    """Do not allow a renamed, filtered-out, or skipped prior failure to vanish."""
    import json
    from build_local import OWNER
    original = (ROOT / "formal/unattended/fixtures/census.json").read_bytes()
    require(hashlib.sha256(original).hexdigest() ==
            "1cfb57081166effd59110a41c6715e5210833ff123bc6ee54e5a683e83630aa3",
            "frozen historical failures changed")
    cases = json.loads(original)["notPassing"]
    require(len(cases) == len({tuple(case) for case in cases}) == 22, "expected 22 distinct earlier failures")
    checked = []
    for suite, name in cases:
        require(suite in [OWNER, *COMPAT], "previous suite not exercised")
        facts = {}
        for tag in ("base", "new"):
            if suite == OWNER:
                row = old[suite] if tag == "base" else stable["partitions"][suite]
                log = f"frozen-{suite}" if tag == "base" else f"native-{suite}"
            else:
                partitions = cohorts[tag]["partitions"]
                label = suite + "_corruption" if name in CORRUPTION_TESTS.get(suite, ()) else suite
                row = partitions[label]
                log = f"compat-{tag}-{label}"
            body = (WORK / "log" / f"{log}.log").read_text()
            require(f"test {name} ..." in body and not row["ignored"], f"missing test {suite}/{name}")
            facts[tag] = "FAILED" if name in row["failures"] else "PASSED"
        require(facts["new"] == "PASSED", f"still failing {suite}/{name}")
        checked.append(dict(suite=suite, name=name, before=facts["base"], after=facts["new"]))
    return dict(history=CENSUS, history_sha256=hashlib.sha256(original).hexdigest(),
                source=commit, checks=checked)
