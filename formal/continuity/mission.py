"""One bounded laboratory run. stdin is closed. The parent only observes and verifies."""

from __future__ import annotations

from dataclasses import asdict
import os
import sys

from attest import COMMIT, URL, attest
from bindings import assistance, collected, context, d, e, manifest_reads, native_run, ref, root_key
from contract import outcome, promise_set, signed_step, start, verify_source
from ledger import Core
from native import laboratory
from provider import Effects
from recovery import catalog, exchange, install, recover
from registry import registry
from schedules import scheduled
from sources import encode, require, scratch, sha
import archive

SCENARIOS = {
    "held": "installed",
    "partial": "installed",
    "installed": "installed",
    "upstream": "upstream",
}


class Mission:
    def __init__(self, scenario, folder):
        self.scenario = scenario
        self.folder = folder
        self.tests = attest()
        self.inventory = registry()
        self.diff = archive.run()
        self.core = Core(folder, SCENARIOS[scenario])
        self.recovery = None
        self.release = None
        self.material = None
        self.call = None
        self.decisions = []
        self.resolved = {}
        self.completed = {}
        self.traces = {}
        self.admissions = {}
        self.invoked = {}
        self.results = {}

    def inspect(self, row, phase):
        state = self.core.poll(row, phase)
        decision = assistance(self.ctx, row, self.core, state)
        self.decisions.append(
            dict(
                slot=row["slot"],
                phase=phase,
                result=asdict(decision),
                case=row["case"],
                version=row["version"],
                state=sha(encode(state)),
            )
        )
        return decision

    def run(self, lab):
        self.lab = lab
        lab.bind_source(COMMIT, URL, sha(encode(self.tests)))
        self.before = lab.open(deliver=self.core.deliver)
        self.ctx = context(self.before)
        verify_source(self.before[0], self.tests)
        for i, row in enumerate(self.before):
            decision = self.inspect(row, "open")
            require(
                decision.open
                and not decision.resume
                and decision.intake is None
                and e.Action.RESOLVE in decision.owner_actions
                and decision.termination == e.End.SETTLED,
                "failed to recognize the existing legacy Owner remedy",
            )
            if i >= 2 and self.scenario in ("held", "partial"):
                closed = self.inspect(row, "pressure")
                require(
                    closed.termination == e.End.EVICTED
                    and not closed.resume
                    and self.core.calls[i][-1]["alternate"] == "never_existed",
                    "eviction control did not reproduce",
                )
        run = scheduled(
            SCENARIOS[self.scenario], start(self.before, self.inventory), self.receive, admit=self.admit
        )
        after = lab.read()
        require(
            after == lab.read()
            and self.provider.count() == len(self.results)
            and self.release == lab.upgrade_read(),
            "unstable final read",
        )
        return dict(
            scenario=self.scenario,
            source=self.tests,
            inventory=self.inventory,
            compatibility=self.diff,
            build=lab.provenance,
            modules=self.core.modules,
            opened=self.before,
            decisions=self.decisions,
            planned=self.planned,
            terms=ref("roster", self.roster),
            admission=self.basis,
            schedule=run,
            release=self.release,
            recovery=self.recovery,
            material=self.material,
            calls=self.core.calls,
            requests=self.invoked,
            verified=self.traces,
            resolved=self.resolved,
            after=after,
            effects=self.results,
            provider=self.provider.observe(),
        )

    def admit(self, call):
        require(self.lab.upgrade_read() is None, "preexisting publication")
        self.planned = call
        self.roster = promise_set(self.before, self.inventory, call)
        self.provider = Effects(
            self.folder, self.ctx, self.roster, fixture_grants=self.scenario in ("installed", "upstream")
        )
        self.basis = dict(
            repairGrant=self.scenario != "held",
            transportInstalled=False,
            missingPins=[x["declared"] for x in self.inventory["entries"]],
            initialGrants=self.provider.observe(),
        )
        if not self.basis["repairGrant"]:
            # There is no authority to install a local candidate in this control.
            # Also withhold the second material grant and both provider grants.
            self.material = exchange(self.before, withdrawn=True)
            for i, row in enumerate(self.before):
                require(self.lab.resolve(i) == row, "unearned closing action")
            return False
        installation = install(
            self.folder, self.roster, self.before, self.inventory, self.core, self.diff["scenarios"][0]
        )
        self.active, self.recovery = recover(installation)
        require(
            self.active == catalog(self.inventory)[1][-1] and self.lab.read() == self.before,
            "recovery changed the obligations",
        )
        # This publication is an isolated host action after bundle acceptance.
        self.release = self.lab.publish_upgrade()
        require(
            self.release and self.release == self.lab.upgrade_read() and self.lab.read() == self.before,
            "definition not published or originals switched",
        )
        self.material = exchange(self.before, withdrawn=False)
        return True

    def reason(self, i):
        promise = self.roster.promises[i]
        if i == 0:
            if self.recovery is None or self.release is None or self.call != self.planned:
                return None
            inventory = registry()
            reads = manifest_reads(self.ctx, promise.root, inventory)
            require(
                inventory == self.inventory
                and d.materials(self.ctx, promise.root, (), (), promise.manifests, reads).ok
                and self.lab.upgrade_read() == self.release,
                "unverified configuration",
            )
            verify_source(self.before[0], self.tests)
            return [
                self.recovery["active"],
                sha(encode(self.release)),
                sha(encode(self.call)),
                sha(encode(self.tests)),
                sha(encode(inventory)),
            ]
        if i == 1:
            if len(self.material["readers"]) != len(promise.materials):
                return None
            goods = collected(self.ctx, promise, self.material)
            require(
                d.materials(self.ctx, promise.root, promise.materials, goods).ok,
                "receiver prerequisite missing",
            )
            return [sha(encode(self.material))]
        status, _ = self.provider.read(promise)
        if status.native_check or status.effect == e.Outcome.APPLIED:
            return [ref("operation", promise.root, promise.operations[0]), status.effect.value]
        require(
            status.question is None
            and status.authority == e.Authority.UNKNOWN
            and status.effect == e.Outcome.UNKNOWN,
            "grant control changed",
        )
        return None

    def verify(self, i, phase, row):
        require(
            phase in ("resolve", "advance") and (i, phase) not in self.completed, "repeat host action"
        )
        self.completed[i, phase] = True
        before = self.before[i]
        require(
            root_key(row) == self.roster.promises[i].root
            and row == (before if phase == "resolve" else self.resolved[str(i)]),
            "unexpected original",
        )
        # Admission has consumed the old marker by the time the new turn
        # starts. Reuse its once-only decision and check the actual new request.
        decision = self.inspect(row, "inspect") if phase == "resolve" else self.admissions.pop(i)
        basis = self.reason(i)
        if basis is None:
            require(phase == "resolve" and decision.open and not decision.resume, "unknown state")
            self.traces[f"{i}-{phase}"] = None
            return None
        require(decision.termination == e.End.SETTLED and self.call == self.planned, "stale call")
        if phase == "resolve":
            require(
                decision.open and not decision.resume and e.Action.RESOLVE in decision.owner_actions,
                "no ordinary Owner path",
            )
        else:
            request = self.invoked[str(i)]
            require(
                decision.resume
                and request["root"] == row["root"]
                and request["visit"] == row["visit"]
                and request["actualBaseline"] == row["version"],
                "missing native execution link",
            )
            if i >= 2:
                require(basis[1] == e.Outcome.APPLIED.value, "no independent operation result")
            basis.append(sha(encode(request)))
        digest = signed_step(before, row, phase, basis)
        self.traces[f"{i}-{phase}"] = dict(basis=basis, digest=digest)
        return digest

    def perform(self, i, request):
        require(str(i) not in self.invoked, "second native delivery")
        self.invoked[str(i)] = request
        if i >= 2:
            promise = self.roster.promises[i]
            before, _ = self.provider.read(promise)
            require(
                before.native_check
                and before.effect == e.Outcome.ABSENT
                and self.provider.apply_once(promise),
                "unknown or denied provider effect",
            )
            # Suppress the second attempt via an original-key reread.
            after, _ = self.provider.read(promise)
            require(
                not after.native_check
                and after.effect == e.Outcome.APPLIED
                and not self.provider.apply_once(promise),
                "duplicate effect",
            )
            self.results[str(i)] = [asdict(before), asdict(after)]
        final = self.lab.advance(i)
        require(final["node"] == final["goal"] and final["origin_submissions"] == 1, "no business event")
        return sha(encode(final))

    def receive(self, call):
        require(
            self.call is None
            and call == self.planned
            and self.roster.promises[0].versions.chain == (native_run(call),),
            "unexpected scheduler run",
        )
        self.call = call
        for i, row in enumerate(self.before):
            answer = self.lab.resolve(i)
            if answer == row:
                require(self.reason(i) is None, "abandoned an available path")
                continue
            self.resolved[str(i)] = answer
            decision = self.inspect(answer, "inspect")
            require(decision.resume and not decision.open, "not eligible for native review")
            self.admissions[i] = decision
            resumed = self.core.poll(
                answer, "rejoin", invoke=lambda request, i=i: self.perform(i, request)
            )
            require(
                i not in self.admissions
                and resumed["admissions"] == ["admitted"]
                and resumed["consumed"] == [row["case"]],
                "no single native admission",
            )
            done = self.lab.read()[i]
            final = self.core.poll(done, "left")
            require(
                final["judgment"] == "business_commitment_observed"
                and final["state"] == "SETTLED"
                and final["generation"] == 2
                and not final["sends"],
                "lost execution receipt",
            )
        return outcome(self.lab.read())


def main():
    os.umask(0o077)
    require(
        len(sys.argv) == 2
        and sys.argv[1] in SCENARIOS
        and not sys.stdin.isatty()
        and sys.stdin.buffer.read(1) == b"",
        "closed input required",
    )
    with scratch() as tmp:
        worker = Mission(sys.argv[1], tmp)
        with laboratory(worker.verify) as lab:
            facts = worker.run(lab)
    sys.stdout.buffer.write(encode(facts) + b"\n")


if __name__ == "__main__":
    main()
