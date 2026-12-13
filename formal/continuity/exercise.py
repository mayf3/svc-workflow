"""Observe fresh, non-interactive runs. The witness has no control pipe to workers."""

from __future__ import annotations

from copy import deepcopy
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import stat
import subprocess as sp
import sys
import tempfile
from time import monotonic

from bindings import native_run
from dispatch import read_actual
from evaluation import audit, check_configuration, check_start
from mission import SCENARIOS
from partition import ABSENT
from native.check_guard import check as check_guard
from clock_check import run as check_clock
from publication_check import read_publication
from readback import read_sites, read_provider
from origin_checks import probe
from registry import registry
from sources import GIT_ENV, HERE, HOME, ROOT, encode, git, require, sha
import archive
import pressure


def stamp():
    return datetime.now(timezone.utc).isoformat()


def measured():
    pinned = {}
    for parent in (HERE, ROOT / "continuity", HERE.parent / "unattended"):
        require(not parent.is_symlink(), "linked input")
        for f in sorted(parent.rglob("*")):
            if f.suffix not in {".py", ".rs", ".mjs", ".sql", ".json", ".lean"}:
                continue
            require(f.is_file() and not f.is_symlink(), "nonregular source")
            pinned[str(f.relative_to(ROOT))] = sha(f.read_bytes())
    return dict(
        head=git(ROOT, "rev-parse", "HEAD").strip().decode(),
        files=pinned,
        python=sha(Path(sys.executable).read_bytes()),
    )


def reject(action):
    try:
        action()
    except (RuntimeError, ValueError):
        return
    raise RuntimeError("counterexample passed")


def controls(facts, inventory, diff, witness):
    call = facts["planned"]
    digest = call["payloadHash"]
    require("sha256:" + native_run(call).payload_hash == digest, "native digest not invertible")
    for invalid in (
        digest[7:],
        "other:" + digest[7:],
        digest.upper(),
        digest[:-1],
        digest + "0",
        digest[:7] + ("0" * 64),
        None,
    ):
        reject(lambda invalid=invalid: native_run({**call, "payloadHash": invalid}))
    if facts["scenario"] in ABSENT:
        return
    changed = deepcopy(facts)
    changed["release"]["definition_sha256"] = changed["release"]["graph_sha256"]
    reject(lambda: check_configuration(changed, changed["opened"], inventory, diff, witness))
    changed = deepcopy(facts)
    changed["schedule"]["accepted"] = sha(b"disconnected scheduler status")
    reject(lambda: check_configuration(changed, changed["opened"], inventory, diff, witness))
    changed = deepcopy(facts)
    changed["source"]["exit"] = 1
    reject(lambda: check_start(changed, inventory))


def worker_environment():
    environment = {
        k: v
        for k, v in os.environ.items()
        if k
        in {"CORE_SOURCE", "CORE_MAIN", "CORE_INSTALL", "CORE_NODE", "WORKBENCH_SOURCE", "ITOPS_SOURCE"}
    }
    environment.update(GIT_ENV)
    environment.update(
        HOME=str(HOME),
        PATH=f"{HOME}/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin",
        PYTHONDONTWRITEBYTECODE="1",
        LANG="en_US.UTF-8",
        TZ="UTC",
    )
    return environment


def reentry(folder, pins):
    """Separate observation. No grant or native receipt is imported by a mission."""
    from native.reentry import verify_reentry

    require(measured() == pins, "mixed-cohort input drift")
    with (folder / "reentry.errors").open("xb") as err:
        result = sp.run(
            [sys.executable, "-B", "-S", "-m", "formal.continuity.native.check_reentry"],
            cwd=ROOT,
            env=worker_environment(),
            stdin=sp.DEVNULL,
            stdout=sp.PIPE,
            stderr=err,
            start_new_session=True,
            close_fds=True,
            check=True,
            timeout=900,
        )
    path = folder / "reentry.json"
    with path.open("xb") as dst:
        dst.write(result.stdout)
    observation = path.read_bytes()
    summary = verify_reentry(json.loads(observation))
    require(observation == result.stdout and measured() == pins, "mixed-cohort drift after exit")
    print(json.dumps(dict(control="reentry", roots=summary["roots"], cases=summary["cases"],
                          remaining=summary["residual"], sha256=sha(observation))), flush=True)
    return sha(observation)


def observe(name, folder, pins, inventory, diff):
    require(name in SCENARIOS and measured() == pins, "unknown run or input drift")
    started = stamp()
    tick = monotonic()
    # Fresh process group, no PTY, inherited file handles, feedback pipe, or
    # user input. All fault sites and private provider states are fixed in code.
    local = folder / ("local-" + name)
    local.mkdir(mode=0o700)
    with (folder / (name + ".errors")).open("xb") as err:
        result = sp.run(
            [sys.executable, "-B", "-S", HERE / "mission.py", name],
            cwd=local,
            env=worker_environment(),
            stdin=sp.DEVNULL,
            stdout=sp.PIPE,
            stderr=err,
            start_new_session=True,
            close_fds=True,
            check=False,
            timeout=900,
        )
    require(result.returncode == 0, "isolated worker stopped: " + name)
    facts = json.loads(result.stdout)
    require(
        facts["scenario"] == name and result.stdout == encode(facts) + b"\n", "ambiguous worker result"
    )
    with (folder / (name + ".json")).open("xb") as dst:
        dst.write(result.stdout)
    record = dict(
        start=started,
        end=stamp(),
        exit=result.returncode,
        sha256=sha(encode(facts)),
        artifactSha256=sha(result.stdout),
        closedInput=True,
        sameInputs=measured() == pins,
        seconds=round(monotonic() - tick, 3),
    )
    record["stores"] = read_sites(local, facts, inventory, diff)
    record["scheduler"] = read_actual(local, facts, inventory)
    record["provider"] = read_provider(local, facts, inventory)
    record["publication"] = read_publication(local, facts)
    record["originChecks"] = probe(facts, inventory, diff, record["publication"])
    controls(facts, inventory, diff, record["publication"])
    assessment = audit(facts, inventory, diff, record)
    require(measured() == pins, "assessment inputs changed")
    data = dict(run=record, result=assessment)
    with (folder / (name + "-checked.json")).open("xb") as dst:
        dst.write(encode(data) + b"\n")
    a = assessment["account"]
    print(
        json.dumps(
            dict(
                case=name,
                accepted=a["accepted"],
                remaining=a["remaining"],
                unattended=a["unattended"],
                seconds=record["seconds"],
                sha256=record["artifactSha256"],
            )
        ),
        flush=True,
    )
    return data


def main():
    os.umask(0o077)
    base = ROOT / "target"
    perms = base.lstat()
    require(
        stat.S_ISDIR(perms.st_mode) and perms.st_uid == os.getuid() and perms.st_mode & 0o077 == 0,
        "requires private local target",
    )
    names = sys.argv[1:] or list(SCENARIOS)
    require(set(names) <= set(SCENARIOS) and len(set(names)) == len(names), "unknown scenario")
    folder = Path(tempfile.mkdtemp(dir=base, prefix="joined-"))
    print(folder, flush=True)
    pins = measured()
    (folder / "inputs.json").write_bytes(encode(pins) + b"\n")
    inv = registry()
    diff = archive.run()
    # Fixed boundary controls have separate stores. No mission is running
    # when these private fault injections take place.
    controls_file = encode(dict(clock=check_clock(), guard=check_guard(), pressure=pressure.run())) + b"\n"
    (folder / "boundary.json").write_bytes(controls_file)
    complete = set(names) == set(SCENARIOS)
    mixed = reentry(folder, pins) if complete else None
    rows = {name: observe(name, folder, pins, inv, diff) for name in names}
    summary = dict(
        scope="private isolated fixtures only",
        boundary=sha(controls_file),
        inputs=sha(encode(pins)),
        full=complete,
        reentry=mixed,
        runs=rows,
    )
    (folder / "run.json").write_bytes(encode(summary) + b"\n")


if __name__ == "__main__":
    main()
