"""One bounded laboratory run. stdin is closed. The parent only observes and verifies."""

from __future__ import annotations

from dataclasses import asdict
import os
from pathlib import Path
import stat
import sys

from attest import COMMIT, URL, attest
from bindings import assistance, collected, context, d, e, manifest_reads, native_run, ref, root_key
from contract import promise_set, signed_step, start, verify_source
from dispatch import FAIL, LOST, delivery_case, operation, trial_result, valid_run
from ledger import Core
from native import laboratory
from provider import Effects
from partition import PAST, SPLIT, ABSENT, NO_PLATFORM, partitions, publication
from recovery import catalog, exchange, install, recover
from registry import registry
from schedules import scheduled
from sources import ROOT, encode, require, scratch, sha
import archive

SCENARIOS = {
    "held": "installed",
    "partial": "installed",
    FAIL: "installed",
    LOST: "upstream",
    "installed": "installed",
    "upstream": "upstream",
    **{name: "installed" for name in sorted(SPLIT)},
}


class Mission:
    def __init__(self, scenario, folder):
        self.scenario = scenario
        # The supervisor allocates a fresh directory for readback after exit.
        self.archive = Path.cwd()
        info = self.archive.lstat()
        require(
            self.archive.parent.parent == ROOT / "target"
            and self.archive.parent.name.startswith("joined-")
            and self.archive.name == "local-" + scenario
            and info.st_uid == os.geteuid()
            and stat.S_IMODE(info.st_mode) == 0o700
            and not any(self.archive.iterdir()),
            "missing private observer directory",
        )
        self.divided = scenario in SPLIT
        self.public = None
        self.secondary = None
        self.folder = folder
        self.tests = attest()
        self.inventory = registry()
        self.diff = archive.run()
        self.core = Core(folder, SCENARIOS[scenario])
        self.recovery = None
        self.release = None
        self.material = None
        self.call = None
        self.trial = None
        self.verified_run = None
        self.decisions = []
        self.resolved = {}
        self.completed = {}
        self.traces = {}
        self.admissions = {}
        self.invoked = {}
        self.results = {}

    def inspect(self, row, phase):
        state = self.core.poll(row, phase)
        decision = assistance(self.ctx[row["slot"]], row, self.core, state)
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
        missing, prior = lab.upgrade_snapshot()
        require(missing is None, "upgrade already present in test input")
        self.groups = partitions(self.before, self.scenario)
        self.hosts = [context(g) for g in self.groups]
        self.ctx = {x["slot"]: host for host, g in zip(self.hosts, self.groups, strict=True) for x in g}
        verify_source(self.before[0], self.tests)
        for i, row in enumerate(self.before):
            decision = self.inspect(row, "open")
            require(
                decision.open
                and not decision.resume
                and decision.intake is None
                and e.Action.RESOLVE in decision.owner_actions
                and decision.termination == e.End.SETTLED,
                "failed to recognize the existing Owner remedy",
            )
            if i >= 2 and self.scenario in NO_PLATFORM:
                closed = self.inspect(row, "pressure")
                require(
                    closed.termination == e.End.EVICTED
                    and not closed.resume
                    and self.core.calls[i][-1]["alternate"] == "never_existed",
                    "eviction control did not reproduce",
                )
        if self.divided:
            # In this topology the article version is already published when
            # the scheduler owner encounters the stale job. Only its own Owner
            # can perform the isolated preparation. Original v9 is untouched.
            self.release = lab.publish_upgrade()
            require(lab.read() == self.before, "preparation changed the originals")
        run = scheduled(
            SCENARIOS[self.scenario],
            start(self.groups[0], self.inventory),
            self.receive,
            admit=self.admit,
            delivery_case=delivery_case(self.scenario),
            evidence=self.archive / "scheduler",
        )
        if self.call is not None:
            key = operation(self.groups[0], self.inventory, self.call, self.public)
            receipt = trial_result(self.trial, key, self.public)
            if valid_run(run, self.call, receipt, self.scenario):
                self.verified_run = sha(encode(run))
            # The test transaction and private delivery are over before
            # considering any request to resolve the original repair.
            self.consume(self.groups[0])
        after = lab.read()
        require(
            after == lab.read()
            and self.provider.count() == len(self.results)
            and self.release == lab.upgrade_read(),
            "unstable final read",
        )
        observed, final = lab.upgrade_snapshot()
        require(encode(observed) == encode(self.release), "changed publication")
        # Private verifier only. The release consumer never sees raw SQL.
        with (self.archive / "publication.json").open("xb") as archive_file:
            archive_file.write(encode(dict(before=prior, after=final)))
            archive_file.flush()
            os.fsync(archive_file.fileno())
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
            terms=[ref("roster", r) for r in self.rosters],
            public=self.public,
            secondary=self.secondary,
            admission=self.basis,
            schedule=run,
            trial=self.trial,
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
            probed=list(self.provider.probed),
        )

    def local_recovery(self, index):
        group = self.groups[index]
        work = self.archive / f"site-{index}"
        work.mkdir(mode=0o700)
        installation = install(
            work, self.rosters[index], group, self.inventory, self.core, self.diff["scenarios"][0]
        )
        active, ledger = recover(installation)
        require(
            active == catalog(self.inventory)[1][-1] and self.lab.read() == self.before,
            "recovery changed the obligations",
        )
        return ledger

    def confirm_publication(self):
        return publication(
            self.inventory,
            self.lab.upgrade_read,
            self.before[0],
            self.planned,
            read_authority=self.basis["releaseCheckGrant"],
        )

    def admit(self, call):
        require(self.lab.upgrade_read() == self.release, "publication changed")
        self.planned = call
        self.rosters = [
            promise_set(g, self.inventory, call if i == 0 else None) for i, g in enumerate(self.groups)
        ]
        self.promises = {
            row["slot"]: p
            for group, roster in zip(self.groups, self.rosters, strict=True)
            for row, p in zip(group, roster.promises, strict=True)
        }
        self.provider = Effects(
            self.archive,
            self.hosts[-1],
            self.rosters[-1],
            fixture_grants=self.scenario not in NO_PLATFORM,
        )
        self.basis = dict(
            repairGrant=self.scenario not in ABSENT,
            releaseCheckGrant=self.scenario not in (*ABSENT, "split-no-read"),
            transportInstalled=False,
            missingPins=[x["declared"] for x in self.inventory["entries"]],
            initialGrants=self.provider.observe(),
        )
        if not self.basis["repairGrant"]:
            self.material = exchange(self.groups[-1], self.inventory, withdrawn=True)
            for i, row in enumerate(self.before):
                require(self.lab.resolve(i) == row, "unearned closing action")
            return False
        self.recovery = self.local_recovery(0)
        if self.divided:
            self.secondary = self.local_recovery(1)
        else:
            self.release = self.lab.publish_upgrade()
        require(
            self.release and self.release == self.lab.upgrade_read() and self.lab.read() == self.before,
            "definition not published or originals switched",
        )
        self.public = self.confirm_publication()
        self.material = exchange(self.groups[-1], self.inventory, withdrawn=False)
        if self.divided:
            # A local run in the second domain never needs an admission,
            # role, release receipt or job key from the first domain.
            self.consume(self.groups[-1])
        if not self.public:
            require(self.lab.resolve(0) == self.before[0], "unverified version escaped")
            return False
        return True

    def reason(self, i):
        promise = self.promises[i]
        if i == 0:
            if (
                self.recovery is None
                or self.public is None
                or self.call != self.planned
                or self.verified_run is None
            ):
                return None
            inventory = registry()
            reads = manifest_reads(self.ctx[i], promise.root, inventory)
            require(
                inventory == self.inventory
                and d.materials(self.ctx[i], promise.root, (), (), promise.manifests, reads).ok
                and self.confirm_publication() == self.public,
                "unverified configuration",
            )
            verify_source(self.before[0], self.tests)
            return [
                self.recovery["active"],
                sha(encode(self.recovery["audit"][-1])),
                sha(encode(self.public)),
                sha(encode(self.call)),
                self.verified_run,
                sha(encode(self.tests)),
                sha(encode(inventory)),
            ]
        if i == 1:
            if len(self.material["readers"]) != len(promise.materials):
                return None
            goods = collected(self.ctx[i], promise, self.material)
            require(
                d.materials(self.ctx[i], promise.root, promise.materials, goods).ok,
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
            root_key(row) == self.promises[i].root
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
        require(
            decision.termination == e.End.SETTLED
            and (self.divided and i > 0 or self.call == self.planned),
            "stale call",
        )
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
            promise = self.promises[i]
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
        require(
            final["node"] == final["goal"] and final["origin_submissions"] == 1, "no business event"
        )
        return sha(encode(final))

    def receive(self, call):
        require(
            self.call is None
            and call == self.planned
            and self.promises[0].versions.chain == (native_run(call),),
            "unexpected scheduler run",
        )
        from native.canary import run_canary

        self.call = call
        key = operation(self.groups[0], self.inventory, call, self.public)
        before = self.lab.read()
        self.trial = run_canary(key)
        receipt = trial_result(self.trial, key, self.public)
        require(
            self.lab.read() == before and self.lab.upgrade_read() == self.release,
            "version trial touched original cohort",
        )
        return receipt

    def consume(self, group):
        for row in group:
            i = row["slot"]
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
        with laboratory(worker.verify, split=worker.divided, historical=worker.scenario in PAST) as lab:
            facts = worker.run(lab)
    sys.stdout.buffer.write(encode(facts) + b"\n")


if __name__ == "__main__":
    main()
