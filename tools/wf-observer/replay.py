"""Replay only multi-generation Visit histories with the pinned, offline Core reducer."""

import hashlib
import json
import os
from collections import Counter
from pathlib import Path
import subprocess
import tempfile

# Closed import graph of applyLedgerEvent at the revision documented in README.
MODULES = (
    "ledger-events",
    "owner-assistance-resume",
    "attempt-identity",
    "recovery/automatic-ledger",
    "recovery/readback-ledger",
    "recovery/admission-evidence",
    "recovery/restart/origin",
    "recovery/review",
    "recovery/continuation",
    "recovery/original-evidence",
)
DIGEST = "4c71022efd92b92a94055ec439febcdbe3965527675a463ed8e2432027551543"


class ReplayUnavailable(ValueError):
    """No trusted local implementation to check these retries."""


def _prepare(folder):
    # Never import from a mutable checkout. Only fixed code is copied, never the WAL.
    root = os.environ.get("WF_CORE_ROOT")
    if not root:
        raise ReplayUnavailable()
    source = Path(root) / "packages/workflow-execution/src"
    digest = hashlib.sha256()
    for module in MODULES:
        target = folder / (module + ".js")
        content = (source / (module + ".js")).read_bytes()
        digest.update(module.encode() + b"\0" + hashlib.sha256(content).digest())
        target.parent.mkdir(exist_ok=True, parents=True)
        target.write_bytes(content)
    if digest.hexdigest() != DIGEST:
        raise ReplayUnavailable()
    (folder / "package.json").write_text('{"type":"module"}')
    (folder / "replay.mjs").write_bytes(Path(__file__).with_suffix(".mjs").read_bytes())


def verify_retries(events):
    counts = Counter(e["nodeVisitId"] for e in events if e["kind"] == "attempt_planned")
    if not any(c > 1 for c in counts.values()):
        return
    # The subprocess receives in-memory metadata only. Never log native errors with IDs.
    selected = [e for e in events if counts[e["nodeVisitId"]] > 1]
    try:
        with tempfile.TemporaryDirectory() as tmp:
            _prepare(Path(tmp))
            p = subprocess.run(
                ["node", "replay.mjs"],
                cwd=tmp,
                env={"PATH": os.environ["PATH"]},
                input=json.dumps(selected, allow_nan=False).encode(),
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                timeout=45,
            )
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise ReplayUnavailable() from exc
    if p.returncode != 0 or p.stdout != b"OK":
        raise ValueError("RETRY_REPLAY")
