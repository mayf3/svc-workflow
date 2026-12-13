"""Autonomous local coordinator. No stdin, remote service or continuation from its initiator."""
import os
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import challenge  # noqa: E402
import host  # noqa: E402
from ledger import (Journal, Permit, Refused, authorize, initialize, need, read,  # noqa: E402
                    release_file, seal, store)


# These are the only observable interruption codes for which the pinned
# native bridge can first inquire by original key on the next invocation.
RECONCILE = {"upgrade": {79}, "take": {73}, "continue": {74, 78}}


def native_until_readback(mode, invoke):
    available = set(RECONCILE.get(mode, ()))
    observed = []
    while True:
        fact = invoke(mode)
        code = fact["status"]
        need(type(code) is int and fact["mode"] == mode, "wrong native receipt")
        observed.append(fact)
        if code == 0:
            return observed
        # Key, custody state and native receipts are checked inside the
        # original bridge. No reissue on an unknown or repeated interruption.
        need(code in available, "unknown effect, retain pending intent")
        available.remove(code)


class Custodian:
    def __init__(self, run, binding, old):
        self.run = run
        self.binding = binding
        self.folder = run / "ledger"
        self.folder.mkdir(mode=0o700)
        self.grant = self.observe()
        self.head = initialize(self.folder, self.grant, old)
        self.steps = []

    def observe(self):
        plan = host.authority(self.run)
        binding = read(self.run / "binding")
        root = read(self.run / "native/exercise/root.json")
        need(seal(root) == binding["root"] and binding == self.binding, "original changed")
        return Permit(seal(plan), seal(binding), root["domain"], root["owner"], plan["expires"])

    def state(self, event=None, ref=None, **proof):
        # Each caller reopens the persisted state. The host retains an
        # independent expected head and never initializes on a missing journal.
        s = Journal(self.folder, self.grant, self.observe).access(self.head, event, ref, **proof)
        if event:
            self.steps.append(dict(event=event, ref=ref, proof=proof, before=self.head, after=seal(s)))
            store(self.run / f"receipt-{s['seq']}", self.steps[-1])
            self.head = seal(s)
        return s

    def begin(self, operation):
        ref = seal([self.binding, operation])
        self.state("reserve", ref)
        return ref

    def finish(self, ref, result):
        self.state("settle", ref, observed=True, evidence=seal(result))

    def business(self, goal, modes):
        intent = self.begin(goal)

        def inspect(mode):
            need(self.state()["pending"] == intent, "detached effect")
            return host.native(self.run, mode)

        facts = []
        for mode in modes:
            facts.extend(native_until_readback(mode, inspect))
        self.finish(intent, facts)

    def develop(self, task, gap):
        run = self.run
        home = run / "ac"
        work = home / "workspace/developer"
        work.mkdir(mode=0o700, parents=True)
        builtins = home / ".zcode/v2"
        builtins.mkdir(mode=0o700, parents=True)
        store(builtins / "zcode-builtin.json", {})
        discovery = dict(gap=seal(gap), task=seal(task), baseline=seal(read(run / "baseline.exit")),
                         at=time.time_ns())
        store(run / "discovery", discovery)
        intent = self.begin(["development", seal(discovery)])
        request = dict(intent=intent, examples=challenge.examples(task["layout"]),
                       until=self.grant.expires)
        store(work / "request", request)
        need(not (work / "decode.py").exists(), "pre-existing patch")
        death = host.ac_run(run, "start")
        start = read(home / "started")
        claim = start["claim"]
        clock = host.identity(run, claim["pid"])
        # A control-plane crash can leave the developer alive. The second
        # controller may only observe the same session, never issue another job.
        self.state("attach", intent, dead=death["code"] == -9 and death["pid"] == start["controller"],
                   bound=claim["request"] == seal(request) and claim["claim"] == intent,
                   same_writer=claim["pid"] == death["writer"] and clock == death["identity"],
                   live=True, committed=False, absent=False)
        store(run / "succession", dict(before=death["identity"], after=clock, at=time.time_ns()))
        successor = host.ac_run(run, "attach")
        attached = read(home / "attached")
        released = read(home / "released")
        need(successor["pid"] == attached["controller"] == released["controller"]
             and successor["pid"] != death["pid"] and claim == attached["claim"] == released["claim"]
             and claim["pid"] == read(work / "developed")["writer"], "lost development binding")
        # Require the whole observed sequence even before staging a release.
        from post import controller
        raw, attempts = controller(run, request, read(run / "native/exercise/trace.json"))
        self.finish(intent, released)
        checked = challenge.check_source(raw, task["layout"], task["seed"])
        store(run / "exam", dict(checked=checked, attempts=attempts))
        return raw

    def upgrade(self, code, old, before, task):
        run = self.run
        folder = run / "releases"
        p, history = challenge.repair()
        store(run / "optimization", history)
        need(all(p[k] != challenge.stock.broken()[k] for k in challenge.stock.LAYERS), "unchanged slots")
        candidate = challenge.materialize(folder, p, code)
        s = self.state()
        check = host.probe(run, "screen", "stage", candidate, s["high"])
        need(check["evidence"]["source"] == read(run / "exam")["checked"]["source"], "code drift")
        staged = self.state("trial", candidate, checked=check["evidence"]["digest"], prior=old)
        stale = self.head
        failure = host.probe(run, "interrupted", "interrupt", candidate, staged["high"])
        need("optimizer" not in failure["members"], "expected partial read")
        # Restore the actual previous consumer, not only its filename.
        previous = host.probe(run, "rollback", "previous", old, staged["high"])
        need(previous == before, "changed rollback contract")
        restored = self.state("restore", old, compatible=previous["compatible"])
        need(restored["high"] > staged["high"] and restored["spends"] == staged["spends"]
             and restored["pending"] == staged["pending"] and restored["active"] == old, "history lost")
        try:
            Journal(self.folder, self.grant, self.observe).access(
                stale, "publish", candidate, verified=candidate, generation=staged["high"])
        except Refused as exc:
            need(str(exc) == "stale head", "wrong rejection")
        else:
            raise Refused("old writer survived")
        # The failed process has exited. New independent probes must re-read
        # the full exact image successfully before it can become deliverable.
        fresh = host.probe(run, "fresh", "stage", candidate, restored["high"])
        need(fresh == check, "probe disagreement")
        trial = self.state("trial", candidate, checked=fresh["evidence"]["digest"], prior=old)
        current = host.probe(run, "current", "trial", candidate, trial["high"])
        need(current == fresh and trial["high"] > restored["high"], "incomplete trial")
        live = self.state("publish", candidate, verified=current["evidence"]["digest"],
                          generation=trial["high"])
        need(live["stage"] == "active" and live["high"] > trial["high"], "no active version")
        store(run / "upgrade", dict(previous=old, active=candidate, staleRejected=True,
                                    generations=[x["high"] for x in (staged, restored, trial, live)]))
        served = host.probe(run, "consumer", "serve", live["active"], live["high"])
        need(served["evidence"] == current["evidence"] and self.state() == live and
             served["evidence"]["actual"] == seal(served["output"]) and
             served["evidence"]["ablation"] != seal(served["output"]) and
             task == read(run / "challenge"), "inconsistent delivery")
        return served["output"]


def run_once(run):
    start = host.authority(run)
    fixture = read(run / "fixture")
    native = run / "native/exercise"
    native.mkdir(mode=0o700, parents=True)
    store(native / "seed.json", fixture["seed"])
    # Sole trusted enrollment. No task selection based on its results.
    genesis, = native_until_readback("start", lambda mode: host.native(run, mode))
    root = read(native / "root.json")
    binding = dict(root=seal(root), source=seal(genesis), plan=seal(start),
                   visit=root["visit"], draft=seal(read(native / "prior-wait.json")))
    store(run / "binding", binding)
    releases = run / "releases"
    releases.mkdir(mode=0o700)
    old = challenge.materialize(releases, challenge.stock.broken(), b"")
    host_state = Custodian(run, binding, old)
    host_state.business("migration", ["upgrade"])
    host_state.business("custody", ["take", "legacy", "observe"])
    raw = read(native / "inbox.json")
    layout = challenge.schema(fixture["seed"])
    task = dict(rows=[challenge.encode(layout, row) for row in raw],
                layout=layout, seed=fixture["seed"])
    store(run / "challenge", task)
    goal = [dict(case=root["case"], visit=root["visit"], owner=root["owner"],
                 revision=raw[0]["decisionRevision"])]
    before = host.probe(run, "baseline", "previous", old, 0)
    report = challenge.prove_gap(task["rows"], goal)
    challenge.miss(report, task["rows"], goal)
    store(run / "gap", report)
    code = host_state.develop(task, report)
    output = host_state.upgrade(code, old, before, task)
    need(output == goal, "original consumer mismatch")
    authorize(host_state.grant, time.time_ns(), host_state.observe())
    store(native / "delivery.json", output)
    host_state.business("original", ["continue"])
    final = host_state.state()
    need(final["pending"] is None and final["stage"] == "active" and
         release_file(releases, final["active"])["source"].encode() == code, "not current")
    store(run / "end", dict(ledger=host_state.head, root=binding["root"], active=final["active"],
                            pid=os.getpid(), receipt=seal(read(native / "audit.json")),
                            at=time.time_ns()))


def block_network(event, args):
    if event in ("socket.connect", "socket.bind", "socket.getaddrinfo", "socket.sendto"):
        raise PermissionError("no network in coordinating process")


if __name__ == "__main__":
    os.umask(0o077)
    sys.addaudithook(block_network)
    need(len(sys.argv) == 2 and not sys.stdin.buffer.read(1), "no steering")
    run_once(Path(sys.argv[1]))
