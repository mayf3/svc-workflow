"""Read a fixed object set. Build native probes on disposable local inputs only."""

from __future__ import annotations

import io
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tarfile
import tempfile
from contextlib import contextmanager

from archive import HERE, HOME, INSTALL, NODE as NODE, PINS, POLICY, sha

ROOT = HERE.parents[1]
WB = Path(os.getenv("WORKBENCH_SOURCE", HOME / "workspace/project/mayf3-hybrid-workbench"))
IT = Path(os.getenv("ITOPS_SOURCE", HOME / "workspace/project/it-ops-control-plane"))
OLD_WB = "12ebeadb5aa04b9425b2eafb1e5e47e8918b4c06"
OPS_WB = "b7c7863b4450319748510a01aa706be4bcb23d9d"
LINKED = "21ef42bd6ab6a58a24307477608eb0c47ee8c612"
HEAD_WB = "c8b6e8e10cea536f2a8b926a7d0f95c1045a77e6"
HEAD_IT = "f96f39ce3ad4245a60659b0f78cb14b08d5e1235"
HEAD_SVC = "0f3ce273fc6e19f3d78058087e1f79652d1eb0be"
TOOL = "tools/workbench-provisioner/provisioner.mjs"
PROJECTS = ("blog-publishing", "workflow-ops")
PREFIX = "mayf3/mayf3-hybrid-workbench@"
GIT_ENV = dict(
    PATH="/usr/bin:/bin",
    GIT_NO_LAZY_FETCH="1",
    GIT_ALLOW_PROTOCOL="",
    GIT_TERMINAL_PROMPT="0",
    GIT_OPTIONAL_LOCKS="0",
)


def require(value, why):
    if not value:
        raise RuntimeError(why)


def git(repo, *args):
    return sp.check_output(
        ["git", "--no-optional-locks", "-C", repo, *args], env=GIT_ENV, timeout=35, stdin=sp.DEVNULL
    )


def fetch(repo, commit, path):
    return git(repo, "show", commit + ":" + path)


def obj(repo, commit, path):
    raw = git(repo, "ls-tree", "-z", commit, "--", path)
    if not raw:
        return None
    head, named = raw.removesuffix(b"\0").split(b"\t")
    require(named == path.encode(), "unexpected path")
    return head.decode().split()


def stage(root, label, paths):
    repo, pin = PINS[label]
    blob = git(repo, "archive", "--format=tar", pin, "--", *paths)
    seen = {}
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:") as snapshot:
        for entry in snapshot:
            rel = Path(entry.name)
            require(not rel.is_absolute() and ".." not in rel.parts, "invalid path")
            if entry.isdir():
                continue
            require(entry.isfile() and entry.name not in seen, "unexpected tree")
            content = snapshot.extractfile(entry).read()
            if label == "installed":
                require((INSTALL / rel).read_bytes() == content, "running package bytes differ")
            seen[entry.name] = sha(content)
            target = root / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(content)
    require(seen, "empty tree")
    return seen


def encode(data):
    return json.dumps(data, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def sandbox(root, *args):
    return [
        "/usr/bin/sandbox-exec",
        "-D",
        "WORK=" + str(root),
        "-D",
        "REAL=" + str(HOME / ".local/services"),
        "-p",
        POLICY,
        *args,
    ]


def env(root):
    return dict(
        PATH="/usr/bin:/bin", HOME=str(root), TMPDIR=str(root), LANG="en_US.UTF-8", LC_ALL="C", TZ="UTC"
    )


@contextmanager
def scratch():
    with tempfile.TemporaryDirectory(prefix="oc-") as td:
        yield Path(td).resolve(strict=True)


def native(root, cmd, data=b"", sensitive=False):
    result = sp.run(
        sandbox(root, *cmd),
        env=env(root),
        cwd=root,
        input=data,
        capture_output=True,
        timeout=90,
        check=False,
    )
    if result.returncode:
        if not sensitive:
            sys.stderr.write(result.stderr.decode(errors="replace")[-1300:])
        raise RuntimeError("isolated check failed")
    return json.loads(result.stdout)
