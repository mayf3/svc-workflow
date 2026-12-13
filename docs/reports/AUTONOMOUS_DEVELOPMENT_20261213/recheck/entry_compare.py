"""Optional one-shot Rust/PG comparison in a fresh, private macOS checkout.

The diagnostic is appended to an archived test module. Leaves the offline
build output, compiled test executable and compiler log under target.
"""

import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from verify import PROJECT, packed, reference, require, sha, target  # noqa: E402

sys.path.insert(0, str(PROJECT / "formal/unattended"))
import build_local  # noqa: E402
import isolate  # noqa: E402


def probe(source, expected):
    build_local.archive(expected["main"], source)
    base = source / "tests/owner_obligations/c1_adoption.rs"
    extra = (HERE / "native_probe.rs").read_bytes()
    require(sha(extra) == expected["probe"], "unexpected diagnostic")
    require(
        sha(base.read_bytes())
        == "f8ee0c9cdae976d6426fcebcac39ff8af1371d57cf4fda2ea114df866435ba64",
        "unexpected test module",
    )
    with base.open("ab") as out:
        out.write(b"\n" + extra)
    areas = ["src", "tests", "migrations", "Cargo.lock", "Cargo.toml", "build.rs"]
    listing = build_local.git(
        "ls-tree", "--name-only", "-r", expected["main"], "--", *areas
    )
    inventory = {
        name: sha((source / name).read_bytes())
        for name in listing.decode().splitlines()
    }
    require(
        len(inventory) == 578 and sha(packed(inventory)) == expected["input"],
        "input manifest",
    )


def main():
    require(
        sys.flags.isolated
        and sys.flags.no_site
        and sys.dont_write_bytecode
        and __debug__,
        "use -ISB",
    )
    work = target()
    require(work == build_local.WORK == isolate.WORK, "project roots")
    expected = reference()["entry"]
    build_local.setup()
    label = "entryReplay"
    owner = build_local.OWNER
    binary = work / "bin" / (label + "_" + owner)
    for item in [binary, work / ("rust_" + label), work / "log" / (label + ".cargo")]:
        require(
            not item.is_symlink() and not item.exists(), "requires fresh build outputs"
        )
    require("SVC_TEST_CARGO_CACHE" not in os.environ, "use private target/cargo")
    with tempfile.TemporaryDirectory(dir=work) as folder:
        source = Path(folder)
        probe(source, expected)
        compiled = build_local.build(source, label, [owner])
        require(sha(binary.read_bytes()) == compiled[owner], "binary")
        record, _ = isolate.run(
            binary,
            ["--exact", "c1_adoption::independent_pending_observations"],
            source=source,
            timeout=270,
        )
        require(
            record["exit"] == record["failed"] == record["ignored"] == 0
            and record["passed"] == 1,
            "original diagnostic failed",
        )
        require(record["postgres"] == "160016", "PostgreSQL version")
        require(
            packed(record["observations"]) == packed(expected["rows"]),
            "observation drift",
        )
        print(expected["main"], compiled[owner], sha(packed(record["observations"])))


if __name__ == "__main__":
    main()
