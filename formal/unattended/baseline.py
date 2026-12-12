"""Measure the frozen product under the same ADH checks; never load new migrations."""
import hashlib
import json
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from build_local import ADH, BASE, OWNER, WORK, archive, setup
from isolate import run, require


def measure():
    setup()
    data = {}
    with tempfile.TemporaryDirectory(prefix="frozen-", dir=WORK) as tmp:
        old = Path(tmp)
        archive(BASE, old)
        for test, args in [
            ("lib", ["expected_migration_version_matches_latest_migration_file"]),
            (OWNER, ["migration_forward_preserves", "review_not_accepted_has_no_resolve"]),
            (ADH, ["--skip", "upgrade_43_preserves", "--skip", "mission::worker", "--skip", "custody::rollout::"]),
        ]:
            record, logs = run(WORK / "bin" / ("base_" + test), args, source=old, transport=(test == OWNER))
            (WORK / "log" / f"frozen-{test}.log").write_text(logs)
            if test == OWNER:
                require("current transaction is aborted" in logs and
                        "unwrap_err()` on an `Ok` value" in logs, "Owner control changed")
            if test == "lib":
                require("left: 39" in logs and "right: 43" in logs, "old migration ceiling changed")
            require(record["exit"] == 101, "negative control did not fire")
            data[test] = record
    return data


if __name__ == "__main__":
    print(json.dumps(measure(), indent=2))
