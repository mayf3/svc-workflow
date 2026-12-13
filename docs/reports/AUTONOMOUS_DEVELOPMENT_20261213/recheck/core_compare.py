"""Optional synthetic differential against two read-only local Core revisions (macOS)."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from verify import PROJECT, packed, reference, require, sha, target  # noqa: E402

sys.path.insert(0, str(PROJECT / "formal/continuity"))
import archive  # noqa: E402

SOURCES = [
    "packages/scheduler/src/eligibility.js",
    "packages/scheduler/src/occurrence-model.js",
    "packages/workflow-execution/src/owner-assistance-resume-engine.js",
]
FILES = ["package.json", "dist/croner.js", "dist/croner.cjs"]


def evaluate(root, label, spec):
    require(archive.PINS[label][1] == spec["pin"], "Core revision")
    require(sha(archive.NODE.read_bytes()) == spec["node"], "Node runtime drift")
    metadata = archive.stage(root, label, SOURCES)
    work = root / label
    require(set(FILES) == set(spec["croner"]), "dependency inventory")
    for name in FILES:
        local = Path("node_modules/croner") / name
        body = (archive.INSTALL / local).read_bytes()
        require(sha(body) == spec["croner"][name], "installed dependency drift")
        if name == "package.json":
            require(json.loads(body)["version"] == "10.0.1", "croner version")
        dest = work / local
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(body)
    (work / "core.mjs").write_bytes((HERE / "core.mjs").read_bytes())
    cmd = [
        "/usr/bin/sandbox-exec",
        "-D",
        "WORK=" + str(root),
        "-D",
        "REAL=" + str(archive.HOME / ".local/services"),
        "-p",
        archive.POLICY,
        archive.NODE,
        "core.mjs",
    ]
    result = subprocess.run(
        cmd,
        cwd=work,
        timeout=30,
        stdin=subprocess.DEVNULL,
        env=dict(
            LC_ALL="C",
            TZ="UTC",
            PATH="/usr/bin:/bin",
            HOME=str(root),
            TMPDIR=str(root),
            NODE_DISABLE_COMPILE_CACHE="1",
        ),
        capture_output=True,
        check=True,
    )
    require(not result.stderr, "unexpected diagnostic")
    return metadata, json.loads(result.stdout)


def main():
    require(
        sys.flags.isolated
        and sys.flags.no_site
        and sys.dont_write_bytecode
        and __debug__,
        "use -ISB",
    )
    os.umask(0o077)
    ref = reference()
    require(
        set(ref["core"]) == set(archive.PINS) == {"installed", "upstream"},
        "expected both revisions",
    )
    for label, spec in ref["core"].items():
        with tempfile.TemporaryDirectory(dir=target()) as folder:
            metadata, data = evaluate(Path(folder), label, spec)
            require(packed(data) == packed(ref["decisions"]), "Core output drift")
            print(
                label,
                metadata["head"],
                len(metadata["modules"]),
                {k: len(v) for k, v in data.items()},
            )


if __name__ == "__main__":
    main()
