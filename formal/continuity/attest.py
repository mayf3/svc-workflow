"""Retest exactly the proposed Svc library from local Git, never contact a forge."""

from __future__ import annotations

import json
from pathlib import Path
import re
import subprocess as sp
import sys

from sources import HEAD_SVC, ROOT, encode, env, fetch, git, require, sandbox, scratch, sha

COMMIT = "e37f3dbc7092fcc9cce862049660ac56baea5d47"
TREE = "4e3f6ce2b93394be4209b074e46774c469ea8d33"
URL = "https://github.com/mayf3/svc-workflow/pull/162"
TESTS = 105
UNIT = ["-B", "-Werror", "-m", "unittest", "discover", "-s", "continuity", "-t", "."]


def snapshot(root):
    git(ROOT, "merge-base", "--is-ancestor", HEAD_SVC, COMMIT)
    git(ROOT, "merge-base", "--is-ancestor", COMMIT, "HEAD")
    for rev in (COMMIT, "HEAD"):
        require(
            git(ROOT, "rev-parse", rev + ":continuity").strip().decode() == TREE,
            "rebind library, proposal and tests to the new source",
        )
    entries = git(ROOT, "ls-tree", "-rz", COMMIT, "--", "continuity").split(b"\0")
    rows = {}
    (root / "continuity").mkdir(mode=0o700)
    for record in entries:
        if not record:
            continue
        meta, name = record.split(b"\t")
        rel = name.decode()
        require(
            meta.startswith(b"100644 blob ") and re.fullmatch(r"continuity/[a-z_]+\.py", rel),
            "unknown implementation input",
        )
        raw = fetch(ROOT, COMMIT, rel)
        source = ROOT / rel
        require(not source.is_symlink() and source.read_bytes() == raw, "uncommitted implementation")
        rows[rel] = sha(raw)
        (root / rel).write_bytes(raw)
    require(
        rows
        and not (ROOT / "continuity").is_symlink()
        and {x.name for x in (ROOT / "continuity").iterdir() if x.name != "__pycache__"}
        == {Path(x).name for x in rows},
        "unknown library overlay",
    )
    return dict(commit=COMMIT, tree=TREE, files=rows, pull=URL)


def attest():
    with scratch() as tmp:
        source = snapshot(tmp)
        result = sp.run(
            sandbox(tmp, sys.executable, *UNIT),
            cwd=tmp,
            env=env(tmp),
            stdin=sp.DEVNULL,
            capture_output=True,
            timeout=120,
            check=False,
        )
        output = result.stderr.decode()
        if result.returncode:
            sys.stderr.write(output[-1300:])
        require(
            result.returncode == 0
            and not result.stdout
            and re.search(rf"^Ran {TESTS} tests in [0-9.]+s\n\nOK\s*$", output, re.MULTILINE),
            "frozen-source regression failed",
        )
        require(
            all(sha((tmp / k).read_bytes()) == v for k, v in source["files"].items()),
            "test altered source",
        )
        return dict(
            source=source,
            sourceReceipt=sha(encode(source)),
            argv=UNIT,
            interpreter=sha(Path(sys.executable).read_bytes()),
            suite=output,
            tests=TESTS,
            exit=result.returncode,
        )


if __name__ == "__main__":
    print(json.dumps(attest(), indent=2))
