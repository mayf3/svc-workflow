"""One launch. A detached witness starts the supervisor and checks it only after exit."""
import json
import os
from pathlib import Path
import socket
import subprocess as sp
import sys
import tempfile
import time
import traceback

sys.path.insert(0, str(Path(__file__).resolve().parent))
import host  # noqa: E402
from ledger import need, read, safe_dir, seal, store  # noqa: E402
from prepare import (CONTROL, HERE, IMAGES, INPUT, MODEL, ROOT, SERVICE,  # noqa: E402
                     build, digest, inventory)
import isolate  # noqa: E402
import witness  # noqa: E402

LAB = ROOT / "target"
DURATION = 900
WEIGHT = "LAB_WEIGHT"
ENGINE = "LAB_MODEL_BINARY"


def files():
    inputs = inventory(INPUT)
    manifest = json.loads((INPUT / "manifest.json").read_bytes())
    fingerprint = inputs.pop("manifest.json")
    # Exact original controller and source archives, independent of the mutable
    # build output inventory. Image digests are bound by the admitted builder.
    need(seal(inputs) == "f39d4bd8487ca04966a278d216f8430fb2e26153cc39125f27e81635af332885",
         "unrecognized controller or service sources")
    need(manifest["sources"] == inputs and manifest["controller"] == CONTROL and
         manifest["current"] == SERVICE and manifest["previous"] == build.BASE, "dependency drift")
    images = {}
    for name in ("ad43", "ad44"):
        path = IMAGES / f"{name}_{build.ADH}"
        need(path.resolve(strict=True) == path and path.stat().st_nlink == 1, "indirect binary")
        images[name] = digest(path)
    need(images == manifest["images"], "unverified native binary")
    model = Path(os.environ[WEIGHT])
    cli = Path(os.environ[ENGINE])
    need(model == model.resolve(strict=True) and cli == cli.resolve(strict=True)
         and model.is_file() and cli == Path("/opt/homebrew/bin/llama-completion").resolve(strict=True),
         "model provider")
    weight = digest(model)
    need(weight == MODEL, "wrong offline model")
    bridge = {n: digest(HERE.parent / "unattended" / n)
              for n in ("exercise.py", "isolate.py", "witness.py", "build_local.py")}
    system = {name: digest(isolate.PG / name) for name in ("postgres", "pg_ctl", "psql", "initdb")}
    return dict(service=SERVICE, previous=build.BASE, control=CONTROL, model=weight, engine=digest(cli),
                python=digest(Path(sys.executable)), manifest=fingerprint, images=images,
                lab=inventory(HERE), bridge=bridge, database=system)


def launch(weight):
    safe_dir(LAB)
    need(sys.platform == "darwin" and (3, 11) <= sys.version_info[:2] < (3, 12), "macOS fixture, Python 3.11")
    need(not build.git("status", "--porcelain", "--untracked-files=all"), "commit and freeze first")
    rev = build.git("rev-parse", "HEAD").decode().strip()
    build.git("merge-base", "--is-ancestor", SERVICE, rev)
    os.environ[WEIGHT] = str(Path(weight).resolve(strict=True))
    os.environ[ENGINE] = str(Path("/opt/homebrew/bin/llama-completion").resolve(strict=True))
    stamped = files()
    tracked = {Path(s.decode()).relative_to("formal/development").as_posix()
               for s in build.git("ls-files", "-z", "--", "formal/development").split(b"\0") if s}
    need(set(stamped["lab"]) == tracked, "unfrozen inputs")
    run = Path(tempfile.mkdtemp(prefix="ad-", dir=LAB))
    now = time.time_ns()
    plan = dict(created=now, expires=now + DURATION * 10**9, origin=os.getpid(),
                rootCount=1, permission="isolated-only", revision=rev, frozen=stamped,
                images=stamped["images"], goal="one original native delivery after a catalog miss",
                faults=["ddl", "custody-ack", "controller-kill-during-inference",
                        "partial-trial", "resolution-ack", "submission-ack"], maxGenerations=4)
    store(run / "plan", plan)
    env = host.environment(run)
    env.update({k: os.environ[k] for k in (WEIGHT, ENGINE)})
    with (run / "witness.log").open("xb") as out:
        child = sp.Popen([sys.executable, "-ISB", __file__, "observe", run, seal(plan)],
                         stdin=sp.DEVNULL, stdout=out, stderr=out, close_fds=True,
                         env=env, start_new_session=True, cwd=ROOT)
    print(json.dumps(dict(folder=run.name, observer=child.pid, head=rev, plan=seal(plan))), flush=True)


def observe(run, pin):
    safe_dir(run)
    plan = read(run / "plan")
    need(seal(plan) == pin, "plan substitution")
    end = time.monotonic() + 10
    while os.getppid() == plan["origin"] and time.monotonic() < end:
        time.sleep(.035)
    need(os.getppid() == 1 and os.getsid(0) == os.getpgrp() == os.getpid()
         and not os.isatty(0) and not sys.stdin.buffer.read(1), "not independent")
    absence = dict(origin=plan["origin"], witness=os.getpid(), parent=os.getppid(),
                   session=os.getsid(0), at=time.time_ns(), plan=pin)
    store(run / "absent", absence)
    need(files() == plan["frozen"], "changed setup")
    # Acquire both loopback ports concurrently. Never silently select port
    # zero when the original admission dependency is missing.
    with socket.socket() as keys, socket.socket() as admission:
        for lease in (keys, admission):
            lease.bind(("127.0.0.1", 0))
        ports = [s.getsockname()[1] for s in (keys, admission)]
        host.service_ports(ports)
    fixture = dict(ports=ports, seed=int.from_bytes(os.urandom(8), "big"))
    store(run / "fixture", fixture)
    with isolate.database(run) as (sock, env, version):
        store(run / "service.version", dict(postgres=version, plan=pin))
        env.update(host.environment(run), **{k: os.environ[k] for k in (WEIGHT, ENGINE)})
        with (run / "worker.log").open("xb") as out:
            cmd = [sys.executable, "-ISB", HERE / "mission.py", run]
            with sp.Popen(cmd, env=env, cwd=run, stdin=sp.DEVNULL, stdout=out, stderr=out,
                          close_fds=True, start_new_session=True) as worker:
                try:
                    code = worker.wait(timeout=DURATION - 100)
                finally:
                    if worker.poll() is None:
                        worker.kill()
                        worker.wait()
        record = dict(pid=worker.pid, code=code, time=time.time_ns(), parent=os.getpid())
        store(run / "worker.exit", record)
        need(code == 0, "supervisor did not finish")
        # Original authority: derive the unique request from DB receipts, never
        # use a worker-supplied query, case id, connection string or success bit.
        raw = witness.post_exit(isolate.PG, sock, isolate.ROLE, isolate.DB, isolate.PORT,
                                run / "native", fixture["seed"])
        store(run / "database", raw)
    need(not sock.exists() and not (run / "pg/postmaster.pid").exists(), "private DB still live")
    import post
    import controls
    need(os.getpid() == absence["witness"] and os.getppid() == 1, "observer changed")

    def validate():
        return post.verify(run, raw, plan, fixture, record, absence=absence)

    result = validate()
    controls_result = controls.check(run, validate)
    store(run / "negative", controls_result)
    need(plan == read(run / "plan") and seal(plan) == pin and files() == plan["frozen"]
         and read(run / "fixture") == fixture and read(run / "worker.exit") == record, "inputs changed")
    at = time.time_ns()
    need(at < plan["expires"] and read(run / "service.version") == dict(postgres=version, plan=pin),
         "time or private database identity")
    store(run / "complete", dict(result=result, version=version, at=at, plan=pin,
                                 elapsedNs=at - plan["created"], workerExit=code,
                                 disposition="ISOLATED_NATIVE_ACCEPTANCE"))


def main():
    os.umask(0o077)
    need(sys.flags.isolated and sys.flags.no_site and sys.dont_write_bytecode and __debug__,
         "use Python -ISB")
    if len(sys.argv) == 3 and sys.argv[1] == "launch":
        launch(sys.argv[2])
        return
    need(len(sys.argv) == 4 and sys.argv[1] == "observe", "launch with pinned offline weight")
    run = Path(sys.argv[2])
    need(run.parent == LAB and run.name.startswith("ad-") and
         not (run / "absent").exists() and not (run / "failed").exists(), "no resumption")
    try:
        observe(run, sys.argv[3])
    except BaseException as exc:
        traceback.print_exc()
        store(run / "failed", dict(at=time.time_ns(), cause=type(exc).__name__, plan=sys.argv[3]))
        raise


if __name__ == "__main__":
    main()
