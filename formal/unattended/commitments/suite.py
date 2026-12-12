"""Run the isolated investigation once, in order. No live database input."""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
WORK = ROOT / "target"
PLAN = [
    ("proof", "check.py"),
    ("service-v3", "svc_probe.py", "--suites"),
    ("paths", "cohort_input.py"),
    ("resume", "resume_check.py"),
    ("retention", "retention_check.py"),
    ("duplicates", "duplicates_check.py"),
    ("scheduler", "scheduler_check.py"),
    ("exchange-test", "exchange_check.py"),
    ("runtime", "runtime_check.py"),
    ("exercise", "exercise_check.py"),
    ("comparison", "verify.py", ".", "--reprove"),
]


def run():
    os.umask(0o077)
    if WORK.is_symlink() or not (WORK / "cargo/registry").is_dir():
        raise RuntimeError("Requires a project-local offline Cargo cache in target/cargo.")
    if sys.platform != "darwin" or not Path("/usr/bin/sandbox-exec").is_file():
        raise RuntimeError("The native probes require the macOS test sandbox.")
    folder = Path(tempfile.mkdtemp(prefix="assurance-", dir=WORK))
    print(folder, flush=True)
    env = {k:v for k,v in os.environ.items() if k in (
        "HOME","PATH","TMPDIR","LEAN_FOUNDATION","LEAN_BIN","LEAN_SNAPSHOT",
        "CORE_INSTALL","CORE_NODE","CORE_SOURCE","WORKBENCH_SOURCE","RUSTUP_HOME")}
    env.update(GIT_ALLOW_PROTOCOL="",GIT_TERMINAL_PROMPT="0",GIT_NO_LAZY_FETCH="1",GIT_OPTIONAL_LOCKS="0")
    trace = []
    for name,script,*args in PLAN:
        started = time.monotonic()
        result = subprocess.run([sys.executable,"-IB",HERE/script,*args],
                                env=env, cwd=folder, stdout=subprocess.PIPE, check=True)
        json.loads(result.stdout)
        (folder/(name+".json")).write_bytes(result.stdout)
        record = dict(step=name,sha256=hashlib.sha256(result.stdout).hexdigest(),
                      seconds=round(time.monotonic()-started,3),end=datetime.now(timezone.utc).isoformat())
        trace.append(record)
        print(record, flush=True)
    (folder/"run.json").write_text(json.dumps(trace,indent=2)+"\n")


if __name__ == "__main__":
    run()
