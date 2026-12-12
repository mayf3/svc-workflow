"""Per-original native Router and execution state, reopened at every observation."""

import shutil
import subprocess as sp
from schedules import read_event
from sources import sandbox, env
import archive
from sources import HERE, NODE, encode, native, require, sha


class Core:
    def __init__(self, private, label="installed"):
        self.folder = private / label
        inputs = [
            "packages/workflow-execution/src/" + n + ".js"
            for n in ("engine", "judgment", "ledger", "owner-assistance-resume-engine")
        ]
        inputs.append("packages/agent-router/src/reconciliation/store.js")
        self.modules = archive.stage(private, label, inputs)
        shutil.copyfile(HERE / "ledger.mjs", self.folder / "ledger.mjs")
        shutil.copyfile(HERE / "receipt.mjs", self.folder / "receipt.mjs")
        self.calls = [[] for _ in range(4)]
        self.originals = {}

    def poll(self, row, phase, invoke=None):
        i = row["slot"]
        history = self.calls[i]
        first = self.originals.get(i)
        info = {
            k: row[k]
            for k in (
                "slot",
                "attempt",
                "root",
                "intent",
                "baseline",
                "visit",
                "version",
                "due",
                "detail",
                "assignee",
            )
        }
        info["resume"] = row.get("resume")
        request = {
            "row": info,
            "phase": phase,
            "step": len(history),
            "identity": first,
            "archive": phase == "pressure",
        }
        if invoke is None:
            fact = native(self.folder, [NODE, "ledger.mjs"], encode(request) + b"\n")
        else:
            request["interactive"] = True
            with sp.Popen(
                sandbox(self.folder, NODE, "ledger.mjs"),
                env=env(self.folder),
                cwd=self.folder,
                stdin=sp.PIPE,
                stdout=sp.PIPE,
            ) as child:
                try:
                    child.stdin.write(encode(request) + b"\n")
                    child.stdin.flush()
                    run = read_event(child)
                    require(
                        run.get("phase") == "invoke"
                        and run["root"] == row["root"]
                        and run["visit"] == row["visit"]
                        and run["actualBaseline"] == row["version"],
                        "unbound native call",
                    )
                    receipt = invoke(run)
                    child.stdin.write(encode(dict(request=run["request"], receipt=receipt)) + b"\n")
                    child.stdin.close()
                    fact = read_event(child)
                    require(
                        child.wait(timeout=10) == 0 and len(fact["sends"]) == 1, "no resume admission"
                    )
                finally:
                    if child.poll() is None:
                        child.kill()
                    child.wait(timeout=10)
        history.append(fact)
        return fact

    def deliver(self, row):
        info = self.poll(row, "planned")
        (identity,) = info["sends"]
        require(
            identity["request"] == row["attempt"] and identity["baseline"] == row["version"],
            "missing native pre-delivery proof",
        )
        self.originals[row["slot"]] = identity
        return sha(encode(info))
