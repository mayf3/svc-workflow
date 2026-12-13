"""Compare Owner gates, first-use evidence and committed prefixes independently."""
from copy import deepcopy
from dataclasses import replace
from itertools import product

from bindings import S, birth_and_actions, e
from partition import PAST
from sources import require


def flag(value):
    require(type(value) is bool, "untyped control")
    return str(value).lower()


def offer(birth, opt_in, owner, active, resolve, escalate, guard):
    cls = {e.Birth.UNKNOWN: "none", e.Birth.LEGACY: "some false", e.Birth.MANAGED: "some true"}
    return "⟨" + ",".join([cls[birth], *map(flag, (opt_in, owner, active, resolve, escalate, guard))]) + "⟩"


def local_vectors():
    from continuity.test_decisions import CaseTests, k

    fixture = CaseTests()
    fixture.setUp()
    # The domain enrollment switch today is not a Case fact and cannot be
    # used by this component. The model covers every setting by theorem.
    for birth in e.Birth:
        for owner, active, resolve, escalate, guard in product((False, True), repeat=5):
            record = replace(
                fixture.open, birth=birth, active=active,
                owner=fixture.principal if owner else k(899),
                actions=tuple(a for a, shown in ((e.Action.RESOLVE, resolve), (e.Action.ESCALATE, escalate))
                              if shown),
                escalation_guard=guard,
            )
            result = fixture.decide(record)
            arg = offer(birth, True, owner, active, resolve, escalate, guard)
            yield "history-resolve", "History.resolve " + arg, e.Action.RESOLVE in result.owner_actions
            yield "history-escalate", "History.escalate " + arg, e.Action.ESCALATE in result.owner_actions
        for closed, delivered, settled, consumed in product((False, True), repeat=4):
            case = replace(fixture.case if closed else fixture.open, birth=birth)
            work = replace(fixture.run, delivered=delivered, unconsumed=not consumed)
            ending = fixture.end if settled else replace(fixture.end, state=e.End.EVICTED, receipt=None)
            actual = fixture.decide(
                case, execution=fixture.proof(S.EXECUTION, work), ending=fixture.proof(S.TERMINATION, ending)
            )
            args = " ".join(map(flag, (closed, delivered, settled, consumed)))
            yield "history-review", "History.review " + args, actual.resume


def _rejected(check, batch):
    try:
        check(batch)
    except (RuntimeError, ValueError):
        return True
    return False


def origin_probes(batch, denied):
    from native.history import verify_history

    def verify(doc):
        require(verify_history(doc) is (doc["scenario"] in PAST), "history omitted or transplanted")

    verify(batch)

    # An absent record and a positive legacy record need separate provenance.
    for i, row in enumerate(batch["opened"]):
        op = next(y for y in row["owner_actions"] if y["operation"] == "resolve_assistance")
        for key, changed in (
            ("birth", "legacy" if row["birth"] == "unproven" else "unproven"),
            ("owner_actions", [op, *row["owner_actions"]]),
            ("readonly", "AVAILABLE"),
            ("managed", True),
        ):
            forged = {**row, key: changed}
            denied(f"case-{i}-{key}", lambda forged=forged: birth_and_actions(forged))
        foreign = deepcopy(row)
        action = next(y for y in foreign["owner_actions"] if y["operation"] == "resolve_assistance")
        action["assistance_case_id"] = batch["opened"][(i+1) % 4]["case"]
        denied(f"case-{i}-foreign", lambda foreign=foreign: birth_and_actions(foreign))

    if batch["scenario"] not in PAST:
        return
    counterfeit = deepcopy(batch)
    del counterfeit["build"]["historical"]
    denied("missing-history", lambda: verify(counterfeit))
    for key in ("old", "partial", "new", "held", "retry41", "refusal44", "retry44"):
        fake = deepcopy(batch)
        stage = fake["build"]["historical"][key]
        stage["migrations"][0][1] = "0" * 96
        denied("history-digest-" + key, lambda fake=fake: verify(fake))

    for name, field, wrong in (
        ("fault", "code", "00000"),
        ("fault", "durable", 42),
        ("fault", "blocked", 41),
        ("old41", "tip", 44),
        ("old44", "denied", "OK"),
        ("partial", "clearance", True),
        ("retry41", "cut", True),
        ("held", "birth", 4),
        ("held", "questions", 1),
    ):
        fake = deepcopy(batch)
        entry = fake["build"]["historical"][name]
        require(field in entry and entry[field] != wrong, "empty failure injection")
        entry[field] = wrong
        denied("history-" + name + "-" + field, lambda fake=fake: verify(fake))

    for name in ("after", "still"):
        fake = deepcopy(batch)
        h = fake["build"]["historical"]
        h[name][0]["owner_actions"] = h["before"][0]["owner_actions"]
        denied("history-action-" + name, lambda fake=fake: verify(fake))
    fake = deepcopy(batch)
    fake["build"]["historical"]["controls"][0]["escalation"] = ["ok", 200]
    denied("history-escalated", lambda: verify(fake))


def native_vectors(batch):
    from native.history import verify_history

    past = batch["scenario"] in PAST
    require(verify_history(batch) is past, "wrong authorization profile")
    for i, row in enumerate(batch["opened"]):
        birth, actions = birth_and_actions(row)
        # Hypothetically offer either remedy. Compare the scoped list
        # exposed by the native checker under the two birth profiles.
        arg = offer(birth, past, True, True, True, True, False)
        for op, action in (("resolve", e.Action.RESOLVE), ("escalate", e.Action.ESCALATE)):
            yield "native-offer", f"History.{op} " + arg, action in actions
        if (resolved := batch["resolved"].get(str(i))) is not None:
            # This vector compares the Svc visit projection only. Delivery,
            # settlement and consumption belong to separate Core evidence.
            def visit(v):
                fields = [flag(v["status"] == "OWNER_PENDING")]
                for field in ("version", "event_count", "origin_submissions"):
                    n = v[field]
                    require(type(n) is int and n >= 0, "untyped count")
                    fields.append(str(n))
                return "⟨" + ",".join(fields) + ",false,false,false⟩"

            require(resolved["status"] == "RESOLVED" and resolved["original_due"] is True,
                    "resolution did not restore the native intent")
            yield "native-resolution", f"History.resolveStep {visit(row)} == {visit(resolved)}", True
        if past:
            h = batch["build"]["historical"]
            for phase, now in (("after", False), ("still", True)):
                listed = {a["operation"] for a in h[phase][i]["owner_actions"]}
                arg = offer(birth, now, True, True, True, True, False)
                yield "native-change", "History.escalate " + arg, e.Action.ESCALATE in listed
                yield "native-change", "History.resolve " + arg, e.Action.RESOLVE in listed
            refusal = h["controls"][i]["escalation"]
            yield "native-escalation", f"History.atWrite {arg} true true", refusal[1] < 300
    if not past:
        return
    history = batch["build"]["historical"]
    for key in ("old41", "old44"):
        report = history[key]
        tip = report["tip"]
        accepted = report["denied"] != "VersionMissing"
        yield "native-downgrade", f"History.usable ⟨0,0,35⟩ ⟨0,0,{tip}⟩ 35 true", accepted
    # Natural numbers here encode identity equality, not abbreviated UUIDs.
    for change in ("intact", "hole", "database", "root", "visit", "case", "prefix"):
        sample = deepcopy(batch)
        record = sample["build"]["historical"]
        target = record["retry44"]
        if change == "hole":
            del target["migrations"][16]
        elif change == "database":
            target["database"] += 1
        elif change == "prefix":
            record["retry44"] = target = deepcopy(record["partial"])
        elif change in ("root", "visit", "case"):
            target["roots"][0][change] = target["roots"][1][change]
        tip = target["migrations"][-1][0]
        gapless = [m[0] for m in target["migrations"]] == list(range(1, tip + 1))
        db = int(record["old"]["database"] != target["database"])
        keys = int(record["old"]["roots"] != target["roots"])
        ok = not _rejected(verify_history, sample)
        require(ok == (change == "intact"), "history readback did not discriminate")
        yield "native-prefix", f"History.usable ⟨0,0,35⟩ ⟨{db},{keys},{tip}⟩ 44 {flag(gapless)}", ok
