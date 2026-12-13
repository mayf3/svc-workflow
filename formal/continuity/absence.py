"""macOS lab only. Register once, exit, observe a detached and bounded full exercise.

The service manager is not changed. There is no restart of an ambiguous batch.
The launcher's stdout is the outer receipt. Retain it separately from the child.
The only inputs are the fixed lab program and the repositories used by exercise.
"""
from __future__ import annotations

from datetime import datetime
import json
import os
from pathlib import Path
import re
import stat
import subprocess as sp
import sys
from time import monotonic, sleep

from exercise import measured, stamp, worker_environment
from mission import SCENARIOS
from sources import ROOT, HERE, encode, require, sha

BASE = ROOT / "target"
ORDER = ("past-held", "held", "partial", "fail-before", "lost-ack", "installed",
         "upstream", "past", "split", "split-held", "split-no-read")
MODE = "private-one-shot-v1"


def private(path, prefix):
    require(path.parent == BASE and re.fullmatch(prefix + r"[a-z0-9_]{8}", path.name),
            "not a lab directory")
    for part in (BASE, path):
        info = part.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid()
                and stat.S_IMODE(info.st_mode) == 0o700, "wrong lab owner or mode")


def raw(directory, name):
    path = directory / name
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_uid == os.getuid()
            and not info.st_mode & 0o077, "untrusted local record")
    return path.read_bytes()


def save(directory, name, value):
    data = encode(value) + b"\n"
    with (directory / name).open("xb") as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    return sha(data)


def register():
    import tempfile

    info = BASE.lstat()
    require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid() and
            stat.S_IMODE(info.st_mode) == 0o700, "requires private target")
    require(len(ORDER) == len(set(ORDER)) and set(ORDER) == set(SCENARIOS), "wrong suite")
    folder = Path(tempfile.mkdtemp(prefix="absent-", dir=BASE))
    private(folder, "absent-")
    ticket = dict(mode=MODE, issuer=os.getpid(), order=list(ORDER), at=stamp(), inputs=sha(encode(measured())))
    key = save(folder, "ticket.json", ticket)
    with (folder / "worker.log").open("xb") as log:
        child = sp.Popen([sys.executable, "-B", "-S", HERE / "absence.py", "--claimed", key],
                         cwd=folder, env=worker_environment(), stdin=sp.DEVNULL, stdout=log, stderr=log,
                         close_fds=True, start_new_session=True)
    launch = dict(ticket=key, issuer=os.getpid(), pid=child.pid, name=folder.name)
    digest = save(folder, "launch.json", launch)
    print(json.dumps(dict(folder=folder.name, launch=digest, ticket=key, pid=child.pid)), flush=True)
    # The worker has an independent session. Do not keep a controller,
    # retry loop, scheduler registration or process handle in the issuer.
    os._exit(0)


def detached(launch, observation):
    ids = (launch["issuer"], launch["pid"], observation["parent"], observation["session"])
    return (all(type(x) is int for x in ids) and min(ids[:2]) > 1 and ids[0] != ids[1]
            and ids[2] == 1 and ids[3] == ids[1]
            and observation["closedInput"] is True and observation["sealed"] is True)


def admitted(folder, digest):
    private(folder, "absent-")
    data = raw(folder, "launch.json")
    require(sha(data) == digest, "unbound outer record")
    launch = json.loads(data)
    ticket = raw(folder, "ticket.json")
    require(launch["ticket"] == sha(ticket) and launch["name"] == folder.name, "registration changed")
    intent = json.loads(ticket)
    require(intent["issuer"] == launch["issuer"] and intent["mode"] == MODE and intent["order"] == list(ORDER),
            "wrong issuer, scope or order")
    return launch, intent


def claim(folder, key):
    private(folder, "absent-")
    # A newly launched process may start running before its parent exits.
    until = monotonic() + 15
    while os.getppid() != 1 and monotonic() < until:
        sleep(0.03)
    digest = sha(raw(folder, "launch.json"))
    launch, intent = admitted(folder, digest)
    require(launch["pid"] == os.getpid() and key == launch["ticket"], "wrong successor")
    observed = dict(parent=os.getppid(), session=os.getsid(0),
                    closedInput=os.path.samestat(os.fstat(0), os.stat(os.devnull)) and not os.isatty(0),
                    sealed=sha(encode(measured())) == intent["inputs"])
    require(detached(launch, observed), "no detached successor")
    taken = save(folder, "claimed.json", dict(launch=digest, observed=observed, at=stamp()))
    # Only one claimant can create this record. Never rerun a lost batch.
    with (folder / "runs.log").open("xb") as out:
        child = sp.run([sys.executable, "-B", "-S", HERE / "exercise.py", *ORDER],
                       cwd=HERE, stdin=sp.DEVNULL, stdout=out, close_fds=True,
                       start_new_session=True, env=worker_environment(), timeout=15000, check=True)
    log = raw(folder, "runs.log")
    batch = Path(log.splitlines()[0].decode())
    private(batch, "joined-")
    # Finish proof and readback without a supervisory message or a second start.
    with (folder / "models.json").open("xb") as out:
        proof = sp.run([sys.executable, "-B", "-S", "-Werror", HERE / "verify_models.py", batch],
                       cwd=HERE, stdin=sp.DEVNULL, stdout=out, close_fds=True,
                       start_new_session=True, env=worker_environment(), timeout=1800, check=True)
    require(sha(encode(measured())) == intent["inputs"], "program drift")
    receipt = dict(claim=taken, exercise=child.returncode, verification=proof.returncode, at=stamp(),
                   transcript=sha(log), batch=sha(raw(batch, "run.json")), models=sha(raw(folder, "models.json")))
    save(folder, "completed.json", receipt)
    from autonomy_check import readback
    save(folder, "checked.json", json.loads(readback(folder, digest)))


def verify(folder, digest):
    """Independent structural check. Also rerun verify_models on the reported batch."""
    launch, intent = admitted(folder, digest)
    first, last = raw(folder, "claimed.json"), raw(folder, "completed.json")
    claim, receipt = json.loads(first), json.loads(last)
    require(claim["launch"] == digest and receipt["claim"] == sha(first) and detached(launch, claim["observed"]),
            "missing exit or isolated handoff")
    runs, models = raw(folder, "runs.log"), raw(folder, "models.json")
    require(receipt["transcript"] == sha(runs) and receipt["models"] == sha(models)
            and encode([receipt["exercise"], receipt["verification"]]) == b"[0,0]", "worker failure")
    lines = runs.splitlines()
    private(batch := Path(lines[0].decode()), "joined-")
    require(len(lines) == len(ORDER) + 2, "lost result")
    data = raw(batch, "run.json")
    summary = json.loads(data)
    inputs = json.loads(raw(batch, "inputs.json"))
    now = measured()
    require(inputs["files"] == now["files"] and inputs["python"] == now["python"]
            and summary["inputs"] == intent["inputs"] == sha(encode(inputs))
            and receipt["batch"] == sha(data) and summary["full"] is True and set(summary["runs"]) == set(ORDER)
            and json.loads(models)["native"] is True, "changed batch or proof")
    mixed = raw(batch, "reentry.json")
    control = json.loads(lines[1])
    require(sha(mixed) == summary["reentry"] == control["sha256"] and control["control"] == "reentry",
            "lost reentry control")
    require([control[k] for k in ("roots", "cases", "remaining")] ==
            [json.loads(mixed)["summary"][k] for k in ("roots", "cases", "residual")], "wrong control counts")
    sequence = [intent["at"], claim["at"]]
    for name, line in zip(ORDER, lines[2:], strict=True):
        result = json.loads(line)
        item = summary["runs"][name]
        record, account = item["run"], item["result"]["account"]
        require(result["case"] == name and record["sameInputs"] is True and record["closedInput"] is True
                and type(record["exit"]) is int and record["exit"] == 0
                and result["sha256"] == record["artifactSha256"] == sha(raw(batch, name + ".json"))
                and all(encode(result[k]) == encode(account[k]) for k in ("accepted", "remaining", "unattended")),
                "misordered or unverified outcome")
        sequence.extend((record["start"], record["end"]))
    sequence.append(receipt["at"])
    times = [datetime.fromisoformat(t) for t in sequence]
    require(times == sorted(set(times)), "invalid run order")
    return dict(batch=batch.name, launch=digest, closed=sha(last), head=inputs["head"],
                observed=claim["observed"], began=claim["at"], finished=receipt["at"], cases=len(ORDER),
                proof=receipt["models"], checks=receipt["batch"])


def main():
    os.umask(0o077)
    if len(sys.argv) == 1:
        register()
    elif len(sys.argv) == 3 and sys.argv[1] == "--claimed":
        claim(Path.cwd(), sys.argv[2])
    elif len(sys.argv) == 4 and sys.argv[1] == "--verify":
        from autonomy_check import readback
        folder = BASE / sys.argv[2]
        fresh = readback(folder, sys.argv[3])
        require(raw(folder, "checked.json") == fresh, "post-exit result differs")
        sys.stdout.buffer.write(fresh)
    else:
        raise ValueError("expected empty arguments or one sealed readback")


if __name__ == "__main__":
    main()
