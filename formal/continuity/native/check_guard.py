"""Private macOS regression. Only our own freshly started holder receives a signal."""
from contextlib import closing
import json
import os
from pathlib import Path
import re
import select
import signal
import subprocess as sp
import sys
import time
from unittest.mock import patch

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from native import WORK, _isolate, _require
from native.guard import _absent, _create, _identity, _read, _stopped, _writers, managed


def _fixture(_):
    return None, None


def _proof(resources):
    temp, _, _, sock, env, version = resources
    _require(sock.is_socket() and version.startswith("16"), "missing PG")
    pg = _isolate()
    result = sp.run([pg.PG / "psql", "-XqAt", "-v", "ON_ERROR_STOP=1", "-c",
                     "SELECT current_user,current_setting('is_superuser'),inet_server_addr() IS NULL"],
                    cwd=temp, env=env, capture_output=True, check=True, timeout=10)
    _require(result.stdout == (pg.ROLE + "|off|t\n").encode(), "not the isolated fixture")
    return [temp.name, _identity(temp)]


def _holder():
    with managed(_fixture) as outer, managed(_fixture) as inner:
        # Lost-reply probes may still use the parent's UDS, but cannot
        # keep either lifetime writer alive if the parent disappears.
        pid = os.fork()
        if pid == 0:
            if _writers:
                os._exit(92)
            _proof(outer)
            os._exit(0)
        _require(os.waitpid(pid, 0)[1] == 0 and len(_writers) == 2, "forked lifetime leak")
        print(json.dumps([_proof(outer), _proof(inner)]), flush=True)
        os.read(0, 1)


def _kill_holder():
    proc = sp.Popen([sys.executable, "-ISB", Path(__file__), "--holder"], cwd=WORK,
                    stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL, start_new_session=True, bufsize=0,
                    env=dict(PATH="/bin:/usr/bin", HOME=str(WORK), TMPDIR=str(WORK)))
    try:
        rows = _read(proc.stdout, 120)
        _require(len(rows) == 2 and rows[0][0] != rows[1][0], "expected two distinct clusters")
        paths, pids = [], set()
        for name, token in rows:
            _require(re.fullmatch(r"n[0-9a-f]{4}", name) and _identity(WORK / name) == token,
                     "wrong private fixture")
            temp = WORK / name
            lines = (temp / "pg/postmaster.pid").read_text().splitlines()
            _require(lines[1] == str(temp / "pg") and (temp / (".s.PGSQL." + _isolate().PORT)).is_socket(),
                     "unbound private PG")
            paths.append(temp)
            pids.add(int(lines[0]))
        _require(len(pids) == 2, "shared PG")
        with closing(select.kqueue()) as queue:
            # Watch the two exact postmasters' exit notifications; directory
            # removal alone is insufficient evidence that both have stopped.
            queue.control([select.kevent(pid, filter=select.KQ_FILTER_PROC,
                           flags=select.KQ_EV_ADD | select.KQ_EV_ONESHOT,
                           fflags=select.KQ_NOTE_EXIT) for pid in pids], 0, 0)
            proc.kill()
            _require(proc.wait(timeout=10) == -signal.SIGKILL, "lost holder not reproduced")
            end = time.monotonic() + 60
            while pids and time.monotonic() < end:
                for event in queue.control(None, 2, max(0, end - time.monotonic())):
                    _require(event.ident in pids and event.fflags & select.KQ_NOTE_EXIT, "wrong exit")
                    pids.remove(event.ident)
            while not all(map(_absent, paths)) and time.monotonic() < end:
                time.sleep(.025)
            _require(not pids and all(map(_absent, paths)), "UNKNOWN private PG cleanup")
    finally:
        proc.stdin.close()
        proc.stdout.close()
        proc.wait(timeout=120)


def _controls(live):
    # An existing legitimate workspace is never attached to, even on collision.
    with patch("secrets.token_hex", return_value=live.name[1:]):
        try:
            _create()
        except RuntimeError as error:
            _require("unavailable" in str(error), "unexpected collision result")
        else:
            raise AssertionError("reused a live directory")
    # The manager accepts no caller-supplied target.
    result = sp.run([sys.executable, "-ISB", Path(__file__).with_name("guard.py"), "--invalid"],
                    cwd=WORK, input=b"+", capture_output=True, timeout=10,
                    env=dict(PATH="/bin:/usr/bin", HOME=str(WORK), TMPDIR=str(WORK)))
    _require(result.returncode and not result.stdout, "unexpected manager API")

    class Deadline:
        def wait(self, timeout):
            raise sp.TimeoutExpired("fixture", timeout)

    class Early:
        def wait(self, timeout):
            return 0  # A successful status alone cannot certify deletion.

    for proc in (Deadline(), Early()):
        try:
            _stopped(proc, _identity(WORK), live)
        except RuntimeError as error:
            _require("UNKNOWN" in str(error), "ambiguous cleanup classification")
        else:
            raise AssertionError("unconfirmed cleanup reported success")


def check():
    _identity(WORK)
    with managed(_fixture) as ready:
        _proof(ready)
        _controls(ready[0])
        _kill_holder()
        _proof(ready)  # Neither the other holder nor its guards can target our PG.
    _require(_absent(ready[0]), "survivor not removed on normal close")
    made = []

    def fail(temp):
        made.append(temp)
        raise ValueError("controlled build interruption")

    try:
        with managed(fail):
            raise AssertionError("failed build entered PG")
    except ValueError:
        pass
    _require(len(made) == 1 and _absent(made[0]), "pending workspace survived")
    return {"holder_exit": -signal.SIGKILL, "postmaster_exits": 2, "removed": 2,
            "unrelated_fixture_live": True, "fork_writers": 0, "build_interruption": "removed",
            "collision": "rejected", "target_argument": "rejected", "timeout": "UNKNOWN",
            "remaining_directory": "UNKNOWN"}


if __name__ == "__main__":
    os.umask(0o077)
    if sys.argv[1:] == ["--holder"]:
        _holder()
    else:
        _require(not sys.argv[1:], "no external target accepted")
        print(json.dumps(check()))
