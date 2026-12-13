"""Trusted offline host. Distinct, non-nested OS profiles for each untrusted boundary."""
import json
import os
from pathlib import Path
import signal
import subprocess as sp
import sys
import time

from ledger import need, pack, read, read_bytes, safe_dir, seal, sha, store
from prepare import HERE, INPUT, IMAGES, build, digest


def environment(home):
    return dict(HOME=str(home), TMPDIR=str(home), LC_ALL="C", LANG="C", PATH="/usr/bin:/bin:/usr/sbin:/sbin",
                GIT_CEILING_DIRECTORIES=str(home), GIT_ALLOW_PROTOCOL="", GIT_CONFIG_GLOBAL="/dev/null",
                GIT_CONFIG_NOSYSTEM="1", GIT_NO_LAZY_FETCH="1", GIT_TERMINAL_PROMPT="0",
                PYTHONDONTWRITEBYTECODE="1", PYTHONNOUSERSITE="1")


def service_ports(values):
    need(type(values) is list and len(values) == 2 and
         all(type(p) is int and 49152 <= p <= 65535 and p != 55439 for p in values)
         and values[0] != values[1], "both native fixture services need distinct ports")
    return {f"M503B_STUB_PORT_{i}": str(p) for i, p in enumerate(values, start=2)}


def profile(home, readable, *, socket=None, ports=None, write=True):
    safe_dir(home)
    q = json.dumps
    roots = ["/System", "/Library/Apple", "/Library/Developer/CommandLineTools",
             "/private/etc", "/dev", "/usr/lib", "/usr/bin", "/bin", "/usr/share",
             "/opt/homebrew/Cellar", "/opt/homebrew/opt", "/usr/local/Cellar",
             "/usr/local/opt", "/usr/local/Frameworks", "/Library/Frameworks", str(home)]
    perms = ["(version 1)", "(allow default)", "(deny network*)", "(deny file-read* file-write*)",
             '(allow file-read* (literal "/") (literal "/opt") (literal "/opt/homebrew") (literal "/usr/local"))']
    for parent in sorted({p for a in [*roots, *readable] for p in Path(a).parents}):
        perms.append(f"(allow file-read-metadata (literal {q(str(parent))}))")
    for directory in (HERE, HERE.parent / "unattended"):
        perms.append(f"(allow file-read* (literal {q(str(directory))}))")
    for name in [*roots, *map(str, readable)]:
        perms.append(f"(allow file-read* (subpath {q(name)}))")
    perms.append('(allow file-write* (literal "/dev/null"))')
    if write:
        perms.append(f"(allow file-write* (subpath {q(str(home))}))")
    if socket is not None:
        need(socket.is_socket() and socket.parent == home.parent, "private service channel")
        perms += [f"(allow network-outbound (literal {q(str(socket))}))",
                  f"(allow file-read* (literal {q(str(socket.parent))}) (literal {q(str(socket))}))"]
        for port in service_ports(ports).values():
            perms += [f'(allow network-bind network-inbound (local tcp "localhost:{port}"))',
                      f'(allow network-outbound (remote tcp "localhost:{port}"))']
    return "\n".join(perms)


def sandbox(policy, *args):
    return ["/usr/bin/sandbox-exec", "-p", policy, *args]


def authority(run):
    plan = read(run / "plan")
    need(plan["created"] <= time.time_ns() < plan["expires"] and plan["permission"] == "isolated-only",
         "invalid scoped authorization")
    return plan


def native(run, mode):
    plan = authority(run)
    label = "ad43" if mode in ("start", "legacy") else "ad44"
    image = IMAGES / f"{label}_{build.ADH}"
    base = INPUT / label
    image_hash = plan["images"][label]
    need(digest(image) == image_hash, "service input")
    home = run / "native"
    folder = home / "exercise"
    env = {k: os.environ[k] for k in ("PGHOST", "PGPORT", "PGSSLMODE", "PGUSER", "PGDATABASE",
                                         "PGCONNECT_TIMEOUT", "TEST_DATABASE_URL", "DATABASE_URL")}
    need(Path(env["PGHOST"]) == run and env["PGUSER"] == "unattended_fixture", "wrong database")
    socket = run / (".s.PGSQL." + env["PGPORT"])
    ports = read(run / "fixture")["ports"]
    policy = profile(home, [image, base], socket=socket, ports=ports)
    env.update(environment(home), UNATTENDED_LOCAL_DIR=str(folder), UNATTENDED_LOCAL_STEP=mode,
               **service_ports(ports), CARGO_TARGET_DIR=str(home), AA_RESULT_DIR=str(home))
    cmd = sandbox(policy, image, "--exact", "custody::mission::worker", "--ignored",
                  "--nocapture", "--test-threads=1")
    with sp.Popen(cmd, stdin=sp.DEVNULL, stdout=sp.PIPE, stderr=sp.STDOUT,
                  cwd=base, env=env) as child:
        try:
            out = child.communicate(timeout=90)[0]
        except sp.TimeoutExpired:
            child.kill()
            child.wait()
            raise
    log = folder / "trace.json"
    history = read(log) if log.exists() else []
    store(run / f"native-{len(history)}", out)
    need(child.returncode != 0 or b"1 passed; 0 failed" in out, "missing native test")
    need(digest(image) == image_hash, "service image changed")
    authority(run)
    event = dict(mode=mode, pid=child.pid, status=child.returncode, image=image_hash,
                 evidence=sha(out), policy=sha(policy.encode()), time=time.time_ns())
    store(log, [*history, event], replace=True)
    return event


def ac_profile(home, env):
    return profile(home, [INPUT / "controller", env["LAB_WEIGHT"], env["LAB_MODEL_BINARY"],
                          *(HERE / name for name in ("claim.py", "developer.py", "prepare.py",
                                                    "pure.py", "ledger.py")),
                          HERE.parent / "unattended/build_local.py"])


def identity(run, pid):
    need(type(pid) is int and pid > 1 and os.getpgid(pid) == pid, "missing developer session")
    data = sp.check_output(["/bin/ps", "-p", str(pid), "-o", "lstart=,pgid=,comm="],
                           env=environment(run), timeout=3)
    need(data.strip(), "missing process clock")
    return sha(data)


def ac_run(run, mode, *, timeout=420):
    plan = authority(run)
    home = run / "ac"
    work = home / "workspace/developer"
    env = environment(home)
    env.update(LAB_WEIGHT=os.environ["LAB_WEIGHT"], LAB_MODEL_BINARY=os.environ["LAB_MODEL_BINARY"])
    policy = ac_profile(home, env)
    need(mode in ("start", "attach"), "unknown role")
    cmd = sandbox(policy, Path(sys.executable).resolve(), "-ISB", HERE / "claim.py", mode)
    with (run / f"controller-{mode}.log").open("xb") as log:
        with sp.Popen(cmd, env=env, cwd=home, stdin=sp.DEVNULL, stdout=log, stderr=sp.STDOUT) as proc:
            try:
                if mode == "start":
                    end = time.monotonic() + 22
                    while proc.poll() is None and time.monotonic() < end:
                        if (work / "engine0").exists():
                            started = read(home / "started")
                            engine = read(work / "engine0")
                            need(started["controller"] == proc.pid and
                                 engine["writer"] == started["claim"]["pid"], "unbound engine")
                            # Verify the actual OS process tree immediately before the fault.
                            ps = sp.check_output(["/bin/ps", "-p", str(engine["pid"]), "-o", "ppid="],
                                                 env=environment(run), timeout=3)
                            need(int(ps) == engine["writer"], "inference is not running under the writer")
                            identity_before = identity(run, engine["writer"])
                            proc.kill()
                            break
                        time.sleep(.02)
                code = proc.wait(timeout=timeout)
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait()
    need(code == (-signal.SIGKILL if mode == "start" else 0), f"controller {mode} code {code}")
    need(authority(run) == plan, "plan changed")
    record = dict(pid=proc.pid, code=code, policy=sha(policy.encode()), time=time.time_ns())
    if mode == "start":
        record.update(writer=engine["writer"], engine=engine["pid"], state=seal(started),
                      identity=identity_before)
    store(run / f"controller-{mode}", record)
    return record


def engine_record(engine, receipt, *, previous, until, writer, prompt, argv, output, diagnostic):
    begin, finish = engine["time"], receipt["at"]
    need(type(begin) is int and type(finish) is int and previous < begin < finish < until,
         "engine interval")
    expected = dict(pid=engine["pid"], writer=writer, time=begin,
                    input=sha(prompt), command=seal(argv))
    result = dict(code=0, hash=sha(output), log=sha(diagnostic), at=finish)
    need(pack(engine) == pack(expected) and pack(receipt) == pack(result), "engine drift")
    return finish


def verify_inference(home, req):
    """Reconstruct public prompts, source, and each rejected attempt from the engine transcript."""
    import developer
    import pure
    from ledger import Refused
    work = home / "workspace/developer"
    result = read(work / "developed")
    need(type(result["attempt"]) is int and 0 <= result["attempt"] < developer.BUDGET, "spend")
    reason, outputs = "", []
    need(type(result["writer"]) is int and result["writer"] > 1, "missing writer")
    engines, previous = {result["writer"]}, 0
    members = {"accepted", "request", "challenge", "developed", "decode.py"}
    for i in range(result["attempt"] + 1):
        prompt = developer.question(req["examples"], i, reason)
        engine = read(work / f"engine{i}")
        output = read_bytes(work / f"output{i}")
        receipt = read(work / f"exit{i}")
        argv = developer.command(os.environ["LAB_MODEL_BINARY"], os.environ["LAB_WEIGHT"], prompt, i)
        diagnostic = read_bytes(work / f"stderr{i}", 500_000)
        members.update(f"{name}{i}" for name in ("engine", "output", "prompt", "stderr", "exit"))
        need(type(engine["pid"]) is int and engine["pid"] > 1 and engine["pid"] not in engines,
             "engine identity")
        engines.add(engine["pid"])
        need(prompt.encode() == read_bytes(work / f"prompt{i}") and 0 < len(output) <= 16384,
             "model transcript")
        previous = engine_record(engine, receipt, previous=previous, until=req["until"],
                                 writer=result["writer"], prompt=prompt.encode(), argv=argv,
                                 output=output, diagnostic=diagnostic)
        outputs.append(sha(output))
        try:
            raw = developer.source(output)
            adapter = pure.verify(raw)
            need(all(adapter.apply(r["input"]) == r["output"] for r in req["examples"]),
                 "public sample mismatch")
        except (Refused, UnicodeError) as exc:
            reason = str(exc) if isinstance(exc, Refused) else "non-ASCII output"
            members.add(f"declined{i}")
            need(i < result["attempt"] and read(work / f"declined{i}") == reason, "unverified patch")
        else:
            need(i == result["attempt"] and read_bytes(work / "decode.py") == raw
                 and sha(raw) == result["source"] and sha(output) == result["output"], "source substituted")
    need(result["intent"] == req["intent"] and result["request"] == seal(req)
         and {path.name for path in work.iterdir()} == members, "developer lineage")
    return raw, outputs


def probe(run, name, mode, address, generation):
    plan = authority(run)
    out = run / name
    out.mkdir(mode=0o700)
    # The probe can read the immutable image and local task only. It cannot
    # read the developer, expected delivery, witness, journal or database.
    policy = profile(out, [HERE, HERE.parent / "unattended", run / "challenge", run / "releases"])
    cmd = sandbox(policy, Path(sys.executable).resolve(), "-ISB", HERE / "probe.py", mode, address,
                  str(generation))
    with (run / (name + ".log")).open("xb") as log:
        with sp.Popen(cmd, env=environment(out), cwd=out, stdin=sp.DEVNULL, stdout=log,
                      stderr=sp.STDOUT) as proc:
            try:
                code = proc.wait(timeout=25)
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait()
    need(code == (76 if mode == "interrupt" else 0), f"probe {name} returned {code}")
    need(authority(run) == plan, "changed probe mandate")
    store(run / (name + ".exit"), dict(pid=proc.pid, code=code, policy=sha(policy.encode()),
                                        time=time.time_ns()))
    if code == 76:
        need(not (out / "ack").exists(), "partial activation")
        pending = read(out / "incomplete")
        need(pending["address"] == address and pending["version"] == generation, "wrong trial")
        return pending
    ack = read(out / "ack")
    need(ack["mode"] == mode and ack["address"] == address and ack["version"] == generation,
         "wrong consumer generation")
    return ack["result"]
