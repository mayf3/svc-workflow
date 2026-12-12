"""A test-only PG lifetime independent of its disposable worker.

Only this manager creates the short UDS directory. No path, connection
string, existing database or stop target is accepted from the worker.
"""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import secrets
import select
import shutil
import stat
import subprocess as sp
import sys
from time import monotonic

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from native import WORK, _isolate, _private, _require
else:
    from . import WORK, _isolate, _private, _require


def _identity(path):
    _private(path)
    st = path.lstat()
    _require(path.resolve(strict=True) == path, "linked test directory")
    return [st.st_dev, st.st_ino]


def _absent(path):
    try:
        path.lstat()
    except FileNotFoundError:
        return True
    return False


def _create():
    for _ in range(32):
        temp = WORK / ("n" + secrets.token_hex(2))
        try:
            temp.mkdir(mode=0o700)
        except FileExistsError:
            continue  # Never attach to or modify a pre-existing cluster.
        return temp
    raise RuntimeError("private workspace unavailable")


def _send(value):
    sys.stdout.buffer.write(json.dumps(value).encode() + b"\n")
    sys.stdout.buffer.flush()


def _postmaster(data):
    identity = _identity(data)
    path = data / "postmaster.pid"
    st = path.lstat()
    _require(stat.S_ISREG(st.st_mode) and st.st_uid == os.getuid(), "unbound private PG")
    lines = path.read_bytes().splitlines()[:3]
    _require(len(lines) == 3 and lines[0].isdigit() and lines[1] == os.fsencode(data)
             and lines[2].isdigit(), "unbound private postmaster")
    return identity, st.st_dev, st.st_ino, lines


def _serve():
    os.umask(0o077)
    _require(len(sys.argv) == 1 and Path.cwd() == WORK
             and all(stat.S_ISFIFO(os.fstat(fd).st_mode) for fd in (0, 1)), "private startup required")
    base = _identity(WORK)
    pg = _isolate()
    temp = _create()
    token = _identity(temp)
    data = temp / "pg"
    pid, sock = data / "postmaster.pid", temp / (".s.PGSQL." + pg.PORT)
    try:
        _send([temp.name, token])
        start = os.read(0, 1)
        if not start:  # Worker died or failed during its offline build.
            return
        _require(start == b"+" and _identity(WORK) == base and _identity(temp) == token
                 and all(f.name in ("driver", "migrations") for f in temp.iterdir()), "not a fresh test workspace")
        with pg.database(temp) as (socket, env, version):
            cluster = None
            try:
                cluster = _postmaster(data)
                _require(socket == sock and sock.is_socket(), "unbound private cluster")
                _send([env, version])
                _require(os.read(0, 1) == b"", "invalid lifetime message")
            finally:
                # Never enter the pinned harness's pg_ctl stop against a
                # substituted location. Exit nonzero preserves UNKNOWN.
                try:
                    same = _identity(WORK) == base and _identity(temp) == token and _postmaster(data) == cluster
                except (OSError, RuntimeError):
                    same = False
                if not same:
                    os._exit(86)
    finally:
        _require(_identity(WORK) == base and _identity(temp) == token and _absent(pid)
                 and _absent(sock) and _absent(temp / (sock.name + ".lock")), "UNKNOWN private PG teardown")
        shutil.rmtree(temp)


def _read(stream, seconds):
    deadline = monotonic() + seconds
    data = b""
    while not data.endswith(b"\n"):
        _require(select.select([stream], [], [], max(0, deadline - monotonic()))[0], "UNKNOWN manager startup")
        chunk = os.read(stream.fileno(), 8192)
        _require(chunk and len(data) + len(chunk) <= 16384, "UNKNOWN manager reply")
        data += chunk
    return json.loads(data)


# The original client alone owns the lifetime writer. A forked lost-reply
# probe can still use the parent's PG via UDS, without extending its lease.
_writers = set()


def _drop_writers():
    for writer in _writers:
        writer.close()
    _writers.clear()


os.register_at_fork(after_in_child=_drop_writers)


def _stopped(proc, base, temp):
    try:
        status = proc.wait(timeout=120)
    except sp.TimeoutExpired:
        # Never kill the manager on uncertainty or search for another PG.
        raise RuntimeError("UNKNOWN manager teardown") from None
    _require(status == 0 and _identity(WORK) == base and (temp is None or _absent(temp)),
             "UNKNOWN manager teardown")


@contextmanager
def managed(build):
    """EOF releases the PG on regular exit, exceptions and abrupt worker loss."""
    base = _identity(WORK)
    path = Path(__file__)
    _require(path.is_file() and not path.is_symlink(), "invalid private manager")
    proc = sp.Popen([sys.executable, "-ISB", path], cwd=WORK, close_fds=True, start_new_session=True,
                    env=dict(PATH="/bin:/usr/bin", HOME=str(WORK), TMPDIR=str(WORK)),
                    stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL, bufsize=0)
    temp = None
    _writers.add(proc.stdin)
    try:
        name, token = _read(proc.stdout, 15)
        _require(re.fullmatch(r"n[0-9a-f]{4}", name) and _identity(WORK) == base
                 and _identity(WORK / name) == token, "unbound test workspace")
        temp = WORK / name
        binary, info = build(temp)
        _require(proc.stdin.write(b"+") == 1, "manager unavailable")
        env, version = _read(proc.stdout, 210)
        sock = temp / (".s.PGSQL." + _isolate().PORT)
        _require(_identity(temp) == token and sock.is_socket() and env["PGHOST"] == str(temp)
                 and version.startswith("16"), "unbound manager reply")
        yield temp, binary, info, sock, env, version
    finally:
        _writers.discard(proc.stdin)
        proc.stdin.close()
        proc.stdout.close()
        _stopped(proc, base, temp)


if __name__ == "__main__":
    _serve()
