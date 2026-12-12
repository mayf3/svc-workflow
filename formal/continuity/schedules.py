"""A private scheduler invokes the laboratory, which returns the original receipt digest."""

import json
import selectors
import shutil
import subprocess as sp
from sources import HERE, INSTALL, NODE, PINS, scratch, stage, sha, sandbox, env, encode, require


def read_event(child):
    with selectors.DefaultSelector() as sel:
        sel.register(child.stdout, selectors.EVENT_READ)
        require(sel.select(timeout=25), "scheduler hung without a receipt")
        data = child.stdout.readline()
    if not data:
        raise RuntimeError("scheduler closed early")
    return json.loads(data)


def scheduled(installation, start, receiver, *, admit):
    with scratch() as root:
        seen = stage(root, installation, ["packages/scheduler/src", "packages/scheduler/package.json"])
        for rel in ("package.json", "dist/croner.js"):
            f = INSTALL / "node_modules" / "croner" / rel
            contents = f.read_bytes()
            if rel == "package.json":
                require(json.loads(contents)["version"] == "10.0.1", "test dependency moved")
            target = root / "node_modules" / "croner" / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(contents)
            seen["croner/" + rel] = sha(contents)
        shutil.copyfile(HERE / "schedule.mjs", root / "schedule.mjs")
        with sp.Popen(
            sandbox(root, NODE, "schedule.mjs"),
            env=env(root),
            cwd=root,
            stdin=sp.PIPE,
            stdout=sp.PIPE,
            stderr=sp.PIPE,
        ) as child:

            def send(row):
                child.stdin.write(encode(row) + b"\n")
                child.stdin.flush()

            try:
                send(start)
                planned = read_event(child)
                require(planned["phase"] == "projected", "missing roster coordinates")
                consent = admit(planned["call"])
                require(type(consent) is bool, "missing native lab decision")
                send(dict(occurrence=planned["call"]["occurrence"], authorized=consent))
                opened = read_event(child)
                if not consent:
                    child.stdin.close()
                    require(
                        opened == dict(phase="withheld", oldRevision=planned["previous"], count=0)
                        and child.wait(timeout=10) == 0,
                        "unexpected scheduler activity",
                    )
                    return opened
                require(opened["call"] == planned["call"], "late run substitution")
                require(
                    opened["phase"] == "entered" and opened["message"] == {**start, "v": 10},
                    "unrelated occurrence",
                )
                call = opened["call"]
                require(
                    call["revision"] == opened["revisions"][-1]
                    and call["request"] == call["idempotency"],
                    "identity drift",
                )
                receipt = receiver(call)
                send(dict(run=call["run"], receipt=receipt))
                child.stdin.close()
                complete = read_event(child)
                require(child.wait(timeout=15) == 0, "abnormal scheduler close")
                require(
                    complete["phase"] == "complete"
                    and complete["call"] == call
                    and complete["accepted"] == receipt,
                    "unrelated business receipt",
                )
            finally:
                if child.poll() is None:
                    child.kill()
                child.wait(timeout=8)
                if child.returncode:
                    # This subprocess has only generated IDs and digests.
                    import sys

                    sys.stderr.write(child.stderr.read().decode(errors="replace")[-950:])
        return {
            "commit": PINS[installation][1],
            "files": len(seen),
            "moduleDigest": sha(encode(seen)),
            "revisions": opened["revisions"],
            **complete,
        }


if __name__ == "__main__":
    test = {k: sha(k.encode()) for k in ("original", "candidate", "target")}
    for name in PINS:
        print(json.dumps(scheduled(name, test, lambda c: sha(encode(c)), admit=lambda _: True)))
