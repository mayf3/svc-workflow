"""Offline counterfactuals. All slots and proofs are synthetic, never production input."""
from dataclasses import replace
from itertools import product
from pathlib import Path
from tempfile import TemporaryDirectory

from continuity import decisions as decision
from continuity.evidence import Source
from continuity.test_decisions import Fixture as Facts
from continuity.test_engine import BASE, Bundle, Engine, Fixture, Root, digest, install, raw

MODES = ("writer", "joint")


def require(p, reason):
    if not p:
        raise ValueError(reason)


def decode(code):
    return tuple((code >> (4 * i)) & 15 for i in range(3))


def choose_first(masks, joint):
    readers = range(4) if joint else range(1)
    return next((i for i, m in enumerate(masks, 1)
                 if all(m & (1 << r) for r in readers)), 0)


def encoded():
    return [choose_first(decode(i), False) + 4 * choose_first(decode(i), True)
            for i in range(4096)]


def roots():
    return tuple(Root(digest("root", r), digest("promise", r), digest("owner", r), 3)
                 for r in range(4))


def bundles():
    return tuple(Bundle(*(f"trial-{i}-slot-{j}".encode("ascii") for j in range(4)))
                 for i in range(1, 4))


class LocalHost(Fixture):
    """One repair owner. Everything else is a material consumer in one lab domain."""

    def __init__(self, plan, masks, mode, fault):
        super().__init__(plan)
        self.masks = masks
        self.mode = mode
        self.fault = fault
        self.materials = Facts()
        self.materials.setUp()
        for index, root in enumerate(plan.roots):
            self.facts[root.key] = replace(
                self.facts[root.key], eligible=index == 0,
                prerequisite=digest("fixed-material", masks, root.promise))
        self.queries = 0
        self.fired = False

    def consumer(self, index, slot, withdraw):
        self.queries += 1
        root = self.plan.roots[index]
        req = replace(self.materials.material, visit=self.facts[root.key].visit,
                      workbench=digest("bench", slot), receiver=digest("endpoint", index),
                      point=digest("reader", slot, index), asset=digest("asset", index))
        present = bool(self.masks[slot-1] & (1 << index))
        ev = replace(self.materials.delivery(req), consumed=present,
                     authorized=not (withdraw and index == 3))
        receipt = self.materials.proof(Source.RECEIVER, ev, root=root.key)
        return decision.materials(self.materials.ctx, root.key, (req,), (receipt,)).ok

    def check(self, probe, bundle):
        base = super().check(probe, bundle)
        require(probe.root == self.plan.roots[0].key, "unexpected writer")
        if probe.phase in {"BASE", "RESTORE_PRE", "RESTORE_POST"}:
            return replace(base, accepted=bundle == BASE)
        require(probe.phase in {"PRE", "POST"}, "unrecognized inspection")
        slot = self.plan.catalog.index(bundle) + 1
        revoke = (self.fault == "withdraw" and slot == 1 and probe.phase == "POST")
        if self.fault in ("unreadable", "lost-once") and probe.phase == "POST":
            if self.fault == "unreadable" or not self.fired:
                self.fired = True
                return None
        verdicts = [self.consumer(i, slot, revoke) for i in
                    (range(4) if self.mode == "joint" else range(1))]
        return replace(base, accepted=all(verdicts))


def run(masks, mode, fault="none", *, parent=None):
    require(len(masks) == 3 and all(0 <= m < 16 for m in masks), "bad masks")
    require(mode in MODES, "bad policy")
    with TemporaryDirectory(dir=parent) as temp:
        p = install(Path(temp), roots=roots(), catalog=bundles(), checker=digest("check", mode))
        host = LocalHost(p, masks, mode, fault)
        require(Engine(p, host).enroll().status == "ENROLLED", "enrollment")
        host.grant = replace(host.grant, first=False)
        events = []
        for tick in range(12):
            report = Engine(p, host).step()
            item = (report.status, report.reason, report.remaining)
            if report.status == "HOLD":
                require(Engine(p, host).read() is None, "unverified version exposed")
                require(report.reason == "POST_UNKNOWN", "unknown local hold reason")
            if report.intent or report.status == "HOLD":
                events.append(item)
            if report.status == "REPAIRED":
                require(Engine(p, host).lookup(report.intent) == report, "lost local result")
                break
        state, audit = raw(p)
        phases = [row[1] for row in audit]
        require(set(state["roots"]) == {r.key for r in p.roots}, "lost root")
        held = state["pending"] is not None
        reading = Engine(p, host).read()
        require(held == (reading is None), "reader visibility")
        slot = None if held else (BASE, *p.catalog).index(reading)
        spent = [r.budget - state["roots"][r.key]["remaining"] for r in p.roots]
        require(spent[1:] == [0, 0, 0] and spent[0] == phases.count("RESERVE"), "spend")
        require(state["generation"] == phases.count("ROLLBACK") + phases.count("SWITCH"),
                "generation regression")
        # Fresh original-root bounds calculated from the external exercise truth table.
        usable = 0 if not slot else masks[slot-1]
        if fault == "withdraw" and slot == 1:
            usable &= 7
        if fault == "none":
            require(slot == choose_first(masks, mode == "joint"), "unexpected choice")
            require(spent[0] == (slot or 3), "unexpected number of attempts")
        require((phases.count("ACCEPT") == 1) == bool(slot), "acceptance mismatch")
        return dict(selection=slot, mask=usable, installedForAll=usable == 15, lost=held,
                    spend=spent[0], inspections=host.queries, generation=state["generation"],
                    events=events, phases=phases)


def study(parent=None):
    # One representative of every three-way classification for each slot,
    # followed by each single missing receiver at each possible position.
    matrix = set(product((0, 1, 15), repeat=3))
    for i, j in product(range(4), range(3)):
        row = [15 if k > j else 0 for k in range(3)]
        row[j] = 15 ^ (1 << i)
        matrix.add(tuple(row))
    rows = []
    for masks in sorted(matrix):
        v = {mode: run(masks, mode, parent=parent) for mode in MODES}
        rows.append({"inputs": masks, **v})
    controls = {
        name: run((15, 1, 15), "joint", name, parent=parent)
        for name in ("withdraw", "lost-once", "unreadable")
    }
    revoke = controls["withdraw"]
    require((revoke["selection"], revoke["generation"], revoke["spend"]) == (3, 3, 3),
            "wrong restoration")
    require("RESTORE" in revoke["phases"], "no restoration")
    require(controls["lost-once"]["selection"] == 1 and controls["lost-once"]["spend"] == 1,
            "lost receipt duplicated the attempt")
    require(controls["unreadable"]["lost"] and controls["unreadable"]["spend"] == 1,
            "unobserved result released or duplicated")
    return {"tested": rows, "faults": controls}
