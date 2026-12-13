"""Controller CLI adapter. The sole source of the function body is the offline model."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ledger import Refused, need, pack, read, seal, sha, store  # noqa: E402
import pure  # noqa: E402

HEADER = "def decode(row):\n"
BUDGET = 4


def question(examples, attempt, reason):
    goal = ("# Python 3. Implement decode(row) for any row of the same shape.\n"
            "# Copy values by key, even if None. Preserve the exact six output keys.\n"
            "# Body: a single return of a dict literal. Each value uses row with literal\n"
            "# bracket indexing only. No .get, variables, comments, loops or examples in the code.\n")
    # The controller serializes this nested map on disk. Use the same
    # normal form in the writer and every verifier, including after restart.
    examples = json.loads(pack(examples))
    samples = [f"# Input: {v['input']!r}\n# Required output: {v['output']!r}\n"
               for v in examples]
    if attempt:
        goal += f"# Rejected: {reason}. Recheck the field addresses against both samples.\n"
    if attempt % 2:
        samples.reverse()
    return goal + "".join(samples) + HEADER


def source(completion):
    """Remove display framing. No editing, selection among bodies or filling holes."""
    tail = completion.decode("ascii").split("[end of text]")[0].split("\n\n")[0].rstrip()
    return (HEADER + tail + "\n").encode("ascii")


def command(binary, model, prompt, attempt):
    return [binary, "-m", model, "-ngl", "0", "-no-cnv", "--no-display-prompt",
            "--no-warmup", "--no-perf", "--color", "off", "-c", "2048", "-n", "260",
            "-t", "6", "--temp", ("0", "0.15", "0.3", "0.45")[attempt],
            "--seed", str(437 + attempt), "-r", "\n\n", "-p", prompt]


def complete(root, request, attempt, reason):
    need(time.time_ns() < request["until"], "expired attempt")
    prompt = question(request["examples"], attempt, reason)
    store(root / f"prompt{attempt}", prompt.encode())
    argv = command(os.environ["LAB_MODEL_BINARY"], os.environ["LAB_WEIGHT"], prompt, attempt)
    # Only allow the trusted local engine to see a text prompt. No tools or
    # retrieval API. The inherited OS isolation denies network and native data.
    env = dict(PATH="/usr/bin:/bin", HOME=str(root), TMPDIR=str(root), LC_ALL="C")
    with subprocess.Popen(argv, env=env, stdin=subprocess.DEVNULL, cwd=root,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as engine:
        store(root / f"engine{attempt}", dict(pid=engine.pid, writer=os.getpid(), time=time.time_ns(),
                                             input=sha(prompt.encode()), command=seal(argv)))
        try:
            output, log = engine.communicate(timeout=85)
        except subprocess.TimeoutExpired:
            engine.kill()
            engine.communicate()
            raise
    need(len(output) <= 16384 and len(log) <= 500_000, "engine limits")
    store(root / f"output{attempt}", output)
    # Private diagnostics are part of the local transcript only.
    store(root / f"stderr{attempt}", log)
    store(root / f"exit{attempt}", dict(code=engine.returncode, hash=sha(output), log=sha(log),
                                      at=time.time_ns()))
    need(engine.returncode == 0, "engine failed")
    return output


def develop(root, request):
    reason = ""
    for attempt in range(BUDGET):
        output = complete(root, request, attempt, reason)
        try:
            code = source(output)
            adapter = pure.verify(code)
            need(all(adapter.apply(r["input"]) == r["output"] for r in request["examples"]),
                 "public sample mismatch")
        except (Refused, UnicodeError) as exc:
            reason = str(exc) if isinstance(exc, Refused) else "non-ASCII output"
            store(root / f"declined{attempt}", reason)
            continue
        need(time.time_ns() < request["until"], "expired developer")
        store(root / "decode.py", code)
        return dict(intent=request["intent"], request=seal(request), source=sha(code),
                    writer=os.getpid(), attempt=attempt, output=sha(output))
    raise Refused("model budget exhausted")


def main():
    os.umask(0o077)
    root = Path.cwd()
    request = read(root / "request")
    need(Path(sys.argv[sys.argv.index("--cwd") + 1]) == root and
         sys.argv[sys.argv.index("--prompt") + 1] == seal(request), "unbound task")
    sid = "sess_" + request["intent"]
    fields = dict(sessionId=sid, taskId=request["intent"], turnId=seal(request))
    print(json.dumps(dict(type="turn.started", timestamp=time.time_ns() // 1_000_000, **fields)),
          flush=True)
    # Wait for the controller's real recorded handshake, never a chat signal.
    deadline = time.monotonic() + 22
    while not (root / "accepted").exists() and time.monotonic() < deadline:
        time.sleep(0.025)
    need(read(root / "accepted") == dict(writer=os.getpid(), request=seal(request)), "wrong launch")
    result = develop(root, request)
    end = time.monotonic() + 22
    while not (root / "challenge").exists() and time.monotonic() < end:
        time.sleep(.04)
    challenge = read(root / "challenge")
    need(challenge["claim"] == request["intent"] and challenge["writer"] == os.getpid(),
         "unrelated recovery")
    result["answer"] = seal([challenge, os.getpid(), result["source"]])
    store(root / "developed", result)
    print(json.dumps(dict(type="result", eventCount=2, response=seal(result), **fields)), flush=True)


if __name__ == "__main__":
    main()
