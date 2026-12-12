"""A deterministic, private recovery exercise. The host owns checks and pre-set faults."""

from __future__ import annotations

from dataclasses import dataclass, replace
import json
import multiprocessing as mp
import os
import signal

from bindings import (
    attempt_key,
    bind,
    collected,
    context,
    d,
    e,
    manifest_reads,
    materials_for,
    material_key,
    manifests,
    ref,
    root_key,
    S,
)
from continuity.engine import Bundle, Engine, Fact, Grant, Installation, Root, Verification
from material import transport
from registry import registry
import reopen
from sources import HERE, PINS, encode, require, sha


def catalog(inventory):
    """Compile fixed reference and reader choices from the pinned native inputs."""
    definitions = (HERE.parent / "unattended/commitments/definitions.json").read_bytes()
    require(
        sha(definitions) == "f3c630fc845226b77d064cf34af53985110064fbdb84197bc858fa5835678fef",
        "frozen definition mismatch",
    )
    graphs = json.loads(definitions)
    old = sha(encode(graphs["article9"]))
    new = sha(encode(graphs["article10"]))
    require(old != new, "indistinguishable upgrade")
    prior = Bundle(
        encode([dict(project=i["project"], pin=i["declared"]) for i in inventory["entries"]]),
        encode(dict(reader="installed", exchange="sender-only")),
        encode(dict(definition=old, review="reference")),
        encode(dict(avoidRegression=False, allReceivers=False)),
    )
    bindings = encode(
        [
            dict(
                project=i["project"],
                pin=i["candidate"],
                path=i["path"],
                blob=i["objectId"],
                raw=i["fileSha256"],
                canonical=i["canonicalSha256"],
            )
            for i in inventory["entries"]
        ]
    )
    future = encode(dict(definition=new, review="local-envelope", control="reference-only"))
    # Every option is closed data. No code or model text is loaded from a candidate.
    choices = []
    for reader, adapter in (
        ("upstream", "single-grant"),
        ("installed", "single-grant"),
        ("installed", "per-receiver"),
    ):
        choices.append(
            Bundle(
                bindings,
                encode(dict(reader=reader, revision=PINS[reader][1], exchange=adapter)),
                future,
                encode(
                    dict(avoidRegression=reader == "installed", allReceivers=adapter == "per-receiver")
                ),
            )
        )
    return prior, tuple(choices)


def optimize(policy, choices, diff):
    """Run the closed optimizer on another identical input after the update."""
    rules = json.loads(policy)
    before = diff["old"]["high"]
    selected = []
    for b in choices:
        config = json.loads(b.infrastructure)
        candidate = diff["main" if config["reader"] == "upstream" else "old"]
        if rules["avoidRegression"] and candidate["high"] < before:
            continue
        if rules["allReceivers"] and config["exchange"] != "per-receiver":
            continue
        selected.append(b)
    return tuple(selected)


@dataclass(frozen=True)
class Record:
    plan: Installation
    roster: e.Roster
    rows: tuple
    inventory: dict
    originals: tuple
    diff: dict
    retained: tuple
    first: bool = False


def install(folder, roster, rows, inventory, core, diff):
    ctx = context(rows)
    base, choices = catalog(inventory)
    current = optimize(base.optimizer, choices, diff)
    require(current == choices and len(current) == 3, "initial catalog drift")
    work = folder / "space"
    anchor = folder / "custodian"
    work.mkdir(mode=0o700)
    anchor.mkdir(mode=0o700)
    roots = tuple(
        Root(p.root, ref("promise", p), ref("duty", r["owner"]), 3)
        for p, r in zip(roster.promises, rows, strict=True)
    )
    plan = Installation(
        work,
        anchor,
        ctx.scope.installation,
        ctx.scope.domain,
        ctx.scope.principal,
        ref("source", "native"),
        ref("checker", "lab-v1"),
        roster.cutoff,
        roots,
        base,
        current,
        ctx.now + 300,
        enabled=True,
    )
    return Record(
        plan, roster, tuple(rows), inventory, tuple(core.originals[row["slot"]] for row in rows), diff,
        reopen.save(folder, core, rows[0]),
    )


def exchange(rows, inventory, *, withdrawn):
    row = next((r for r in rows if r["slot"] == 1), rows[0])
    edge = row["submissions"][row["before_submissions"] - 1]
    workbench = manifests(inventory)[1 if row["slot"] == 0 else 0].workbench
    binding = material_key(context(rows), root_key(row), materials_for(row, workbench))
    return transport(
        b"fixture note",
        row["root"],
        edge["source_visit"],
        row["definition_version"],
        withdrawn=withdrawn,
        binding=binding,
    )


class PrivateHost:
    def __init__(self, record):
        self.record = record
        self.ctx = context(record.rows)
        self.probes = []

    def admit(self, purpose):
        p = self.record.plan
        require(purpose in {"ENROLL", "READ", "WRITE", "RECOVER", "PUBLISH"}, "unrecognized scope")
        require(
            tuple(root_key(x) for x in self.record.rows) == tuple(r.key for r in p.roots)
            and all(
                row["status"] == "OWNER_PENDING" and row["owner_resolve"] for row in self.record.rows
            ),
            "case jurisdiction drift",
        )
        # This hook authorizes only the private candidate operation and records
        # its local audit. The service independently enforces every native call.
        with (p.authority.parent / "local-audit").open("ab") as f:
            f.write(encode([purpose, p.binding, self.ctx.now]) + b"\n")
            f.flush()
            os.fsync(f.fileno())
        return Grant(
            p.installation,
            p.domain,
            p.principal,
            p.source,
            p.checker,
            p.cutoff,
            p.roots,
            1,
            self.ctx.now,
            self.ctx.now + 120,
            audited=True,
            first=self.record.first,
            restore=True,
            binding=p.binding,
        )

    def observe(self, root):
        index = self.record.plan.roots.index(root)
        row = self.record.rows[index]
        p = self.record.roster.promises[index]
        source = self.record.plan.source
        require(root.promise == ref("promise", p), "changed commitment")
        issued = attempt_key(row, self.record.originals[index])
        return Fact(
            root.key,
            source,
            ref("visit", row["visit"]),
            ref("case", row["case"]),
            1,
            ref("prerequisite", p.root, sha(encode(self.record.inventory)), p.revision),
            ref("point", p.root, row["visit"], row["version"]),
            row["version"],
            self.ctx.now,
            self.ctx.now + 120,
            # The first root owns the repair. The remaining roots may
            # consume it, but lack authority to update the same bundle.
            eligible=index == 0,
            dependencies=(ref("dependency", self.ctx.scope.domain, issued),),
            effects=tuple(ref("operation", p.root, x) for x in p.operations),
        )

    def check(self, probe, bundle):
        p = self.record.plan
        require(bundle.key == probe.bundle and probe.checker == p.checker, "wrong bundle")
        evidence = {}
        if bundle == p.initial:
            # A recoverable degraded state is allowed, never counted delivered.
            allowed = probe.phase in ("BASE", "RESTORE_PRE", "RESTORE_POST")
            reason = "degraded-checkpoint"
        else:
            inventory = registry()
            base, closed = catalog(inventory)
            require(
                inventory == self.record.inventory and bundle in closed and base == p.initial,
                "unexpected repair proposal",
            )
            config = json.loads(bundle.infrastructure)
            r = self.record
            data = r.diff["main" if config["reader"] == "upstream" else "old"]
            baseline = r.diff["old"]
            require(baseline["high"] == 2 and r.diff["archived"] == 1, "missing real reader control")
            # Issuance compatibility is one test. End proofs are verified again
            # from the actual four attempts, separately from this probe.
            before = e.Continuity(
                probe.checkpoint,
                probe.ledger,
                baseline["high"],
                (1, 2),
                (2,),
                (),
                ref("progress", probe.scope),
                ref("unknown-effects", probe.scope),
                p.catalog.index(bundle) + 1,
                p.deadline,
                p.binding,
                p.checker,
            )
            seen = replace(before, high_water=data["high"])
            doc = e.Reader(bundle.key, seen, True, "blocked" not in data, False)
            compatible = d.compatible(
                self.ctx, probe.root, bundle.key, before, bind(self.ctx, S.CHECKER, probe.root, doc)
            )
            # Inject one loss of consumer authority at post-check, chosen before
            # launch. The native exchange must reject the second consumer.
            lost = probe.phase == "POST" and config["exchange"] == "single-grant"
            raw = exchange(r.rows, inventory, withdrawn=lost)
            # A one-root repair runs a local receiver capability control.
            # This does not import the article or evidence from another domain.
            local = next((p for p in r.roster.promises if p.materials), None)
            if local is None:
                require(len(r.rows) == 1 and r.rows[0]["slot"] == 0, "wrong transport fixture")
                local = replace(
                    r.roster.promises[0],
                    materials=materials_for(r.rows[0], manifests(inventory)[1].workbench),
                )
            promise = local
            received = collected(self.ctx, promise, raw)
            checked = d.materials(
                self.ctx,
                promise.root,
                promise.materials,
                received,
                manifests(inventory),
                manifest_reads(self.ctx, promise.root, inventory),
            )
            allowed = compatible and checked.ok
            reason = (
                "incompatible-reader"
                if not compatible
                else ("incomplete-consumption" if not checked.ok else "verified")
            )
            evidence = dict(
                reader=config["reader"],
                high=data["high"],
                old=baseline["high"],
                exchange=sha(encode(raw)),
                material=raw["binding"],
                coordinate=raw["coordinate"],
                receivers=len(raw["readers"]),
                grants=not lost,
                compatible=compatible,
            )
        evidence["turn"] = reopen.check(self.ctx, self.record, bundle, probe)
        event = [probe.phase, reason, probe.generation]
        self.probes.append(event)
        # A worker killed after the verifier returns cannot report via its pipe.
        # This diagnostic stream persists separately and never drives recovery.
        with (p.authority.parent / "verify-audit").open("ab") as out:
            out.write(
                encode(
                    dict(
                        event=event,
                        root=probe.root,
                        intent=probe.intent,
                        ledger=probe.ledger,
                        scope=probe.scope,
                        epoch=probe.epoch,
                        checker=probe.checker,
                        predecessor=probe.predecessor,
                        target=probe.bundle,
                        checkpoint=probe.checkpoint,
                        allowed=allowed,
                        **evidence,
                    )
                )
                + b"\n"
            )
            out.flush()
            os.fsync(out.fileno())
        return Verification(probe, p.checker, self.ctx.now, self.ctx.now + 120, allowed)


def attempt(record, fail_at, channel):
    """An independent local process, with failure points fixed by the launcher."""

    def cut(stage):
        if stage == fail_at:
            os.kill(os.getpid(), signal.SIGKILL)

    host = PrivateHost(record)
    engine = Engine(record.plan, host, checkpoint=cut)
    report = engine.step()
    channel.send((report, host.probes))
    channel.close()


def recover(record):
    p = record.plan
    host = PrivateHost(replace(record, first=True))
    started = Engine(p, host).enroll()
    require(started.status == "ENROLLED", "failed first enrollment")
    host = PrivateHost(record)
    current = Engine(p, host)
    ctx = mp.get_context("spawn")
    faults = ["RESERVE:prepare", "SWITCH:seal", "ROLLBACK:commit", "ACCEPT:seal"]
    events = []
    checks = []
    exits = []
    repaired = False
    for _ in range(len(p.roots) * (len(p.catalog) + 2) + len(faults)):
        boundary = faults[0] if faults else None
        read, write = ctx.Pipe(duplex=False)
        with read, write:
            child = ctx.Process(target=attempt, args=(record, boundary, write))
            child.start()
            write.close()
            child.join(35)
            if child.is_alive():
                child.kill()
                child.join()
                raise RuntimeError("worker exceeded bounded slot")
            exits.append(child.exitcode)
            if boundary and child.exitcode == -signal.SIGKILL:
                # Process loss is not a result. Read only the original intent.
                faults.pop(0)
                last = current.latest()
                events.append([boundary, last.status, last.generation, last.remaining])
                if last.status == "REPAIRED":
                    require(last == current.lookup(last.intent), "lost result was replaced")
                    repaired = True
                    break
                continue
            require(child.exitcode == 0 and read.poll(1), "local recovery failed")
            row, probes = read.recv()
        events.append([row.status, row.reason, row.generation, row.remaining])
        checks.extend(probes)
        require(
            row.status not in ("DENIED", "UNKNOWN", "EXPIRED", "EXHAUSTED"),
            "incomplete recovery " + row.status,
        )
        if row.status == "RESTORED":
            require(
                current.read() == p.initial and row.generation == 2 and row.remaining == 1,
                "rollback reset or hid state",
            )
        if row.status == "REPAIRED":
            repaired = True
            break
    active = current.read()
    require(repaired and not faults and active == p.catalog[-1], "not fully recovered")
    require(
        any(r[0] == "RESTORED" for r in events) and any(r[0] == "REJECTED" for r in events),
        "lost rejection or rollback",
    )
    require(
        current.latest().remaining == 0 and current.latest().generation == 3, "spend/generation drift"
    )
    # Exercise a second identical optimization request using the newly active
    # policy and the unchanged external verifier. No extra mutation is issued.
    next_options = optimize(active.optimizer, p.catalog, record.diff)
    require(next_options == (active,), "optimizer repeats the failed alternatives")
    require(
        all(a != b for a, b in zip(active.hashes, p.initial.hashes, strict=True)),
        "unchanged candidate slot",
    )
    audit = [
        json.loads(line) for line in (p.authority.parent / "verify-audit").read_bytes().splitlines()
    ]
    entries = [x["event"] for x in audit]
    require(all(x in entries for x in checks), "lost worker audit")
    require(
        any(
            x["event"][:2] == ["PRE", "incompatible-reader"]
            and not x["allowed"]
            and x["high"] < x["old"]
            and x["target"] == p.catalog[0].key
            for x in audit
        ),
        "missing archive regression",
    )
    require(
        any(
            x["event"][:2] == ["POST", "incomplete-consumption"]
            and not x["allowed"]
            and x["receivers"] == 1
            and x["target"] == p.catalog[1].key
            for x in audit
        ),
        "missing late consumer failure",
    )
    phases = [t[0] for t in entries]
    require(
        phases.index("RESTORE_PRE") < phases.index("RESTORE_POST") < len(entries) - 1
        and entries[-1][:2] == ["POST", "verified"]
        and audit[-1]["target"] == active.key,
        "invalid post-recovery validation",
    )
    return active, dict(
        install=p.binding,
        events=events,
        checks=entries,
        audit=audit,
        workerExit=exits,
        pre=p.initial.hashes,
        post=active.hashes,
        active=active.key,
        spent=3,
        initialOptions=len(p.catalog),
        nextOptions=len(next_options),
        generation=current.latest().generation,
    )
