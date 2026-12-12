"""Native controls and exact dependency dispositions, using disposable keys."""

from dataclasses import replace
from itertools import product

from archive import stage
from bindings import S, e
from sources import HERE, NODE, PINS, encode, native, require, scratch, sha


def run():
    script = HERE / "pressure.mjs"
    paths = [
        "packages/agent-router/src/reconciliation/store.js",
        "packages/workflow-execution/src/owner-assistance-resume-engine.js",
    ]
    with scratch() as folder:
        pins = {key: stage(folder, key, paths) for key in PINS}
        (folder / script.name).write_bytes(script.read_bytes())
        rows = native(folder, [NODE, script.name])
    return dict(rows=rows, modules=pins, script=sha(script.read_bytes()), runtime=sha(NODE.read_bytes()))


def bits(*values):
    require(all(type(v) is bool for v in values), "untyped disposition")
    return " ".join(str(v).lower() for v in values)


def disposition(valid, dependent, risk, extra, released, transferred):
    value = "none" if risk is None else "some " + bits(risk)
    fields = [bits(valid), bits(dependent), value, bits(extra), bits(released), bits(transferred)]
    return "Disposition.allowed ⟨" + ",".join(fields) + "⟩"


def local_vectors():
    from continuity.test_decisions import VersionTests, k

    item = VersionTests()
    item.setUp()
    original = item.before
    attempt = item.attempt
    end = e.Termination(attempt, e.End.SETTLED, k(140))
    release = e.Release(attempt, (k(142),), (k(142),), (k(143),), True)
    for valid, dependent, extra, released in product((False, True), repeat=4):
        item.before = replace(original, dependencies=(attempt,) if dependent else ())
        releases = (item.proof(S.SETTLEMENT, release),) if released else ()
        for risk in (None, False, True):
            for sample, transfer, independent in (
                ("exact", end, True),
                ("missing", None, True),
                ("claimed", end, False),
                ("changed", replace(end, receipt=k(141)), True),
                ("evicted", replace(end, state=e.End.EVICTED, receipt=None), True),
            ):
                evidence = () if transfer is None else (item.proof(S.TERMINATION, transfer),)
                reader = replace(
                    item.reader, recovered=item.before, restarted=valid, would_discard=risk,
                    independent_transfer=independent, pre_restart=(end,),
                )
                actual = item.compatible(
                    reader, transferred=evidence, releases=releases, deletes_evidence=extra
                )
                model = disposition(valid, dependent, risk, extra, released, sample == "exact")
                yield "reader-" + sample, model, actual


def native_vectors(sealed):
    from continuity.test_decisions import CaseTests, VersionTests

    # Recreate the isolated histories. The exact statuses and both native
    # classifiers must replay, including the order in which the readers open.
    require(encode(run()) == encode(sealed), "non-reproducible pressure evidence")
    schedule = [(False, n) for n in (0, 254, 255, 256, 257)] + [(True, n) for n in (0, 1, 2, 8)]
    for (groups, n), obs in zip(schedule, sealed["rows"], strict=True):
        high = 16 + n if groups else 1
        hot = groups or n < 256
        compact = groups and n > 0
        size = high if groups else min(n + 1, 256)
        require(
            obs["generations"] is groups and type(obs["n"]) is int and obs["n"] == n
            and type(obs["copies"]) is int and obs["copies"] == int(compact),
            "pressure case or physical count changed",
        )
        for path in ("hot", "direct", "first", "second", "restored"):
            applied = path in ("first", "second", "restored")
            lost = compact and applied
            visible = hot and not lost
            expected = dict(
                primary="settled" if visible else "evicted",
                secondary="settled" if visible else "never_existed",
                eligible=[visible, visible], sameKey=visible,
                count=8 if lost else size, high=high,
            )
            require(encode(expected) == encode(obs[path]), "query or restart drift")
            if groups:
                expr = f"Disposition.restart {high} {7+n} {bits(applied)}"
            else:
                expr = f"Disposition.retained {n}"
            yield "pressure-" + path, expr, obs[path]["eligible"][0]

            # The fixture supplies all OTHER re-entry conditions. Never
            # promote a missing lookup or an archive to a trusted read.
            case = CaseTests()
            case.setUp()
            first = case.end if visible else replace(case.end, state=e.End.EVICTED, receipt=None)
            second = case.end if visible else replace(case.end, state=e.End.NEVER, receipt=None)
            args = dict(ending=case.proof(S.TERMINATION, first), alternate=case.proof(S.ALTERNATE, second))
            yield "pressure-closed", expr, case.decide(**args).resume
            yield "pressure-open", f"Assurance.rejoin false ({expr}) true true", case.decide(
                case.open, **args
            ).resume

            if path == "hot":
                continue
            # Challenge the candidate as a possible displacer even where a
            # separate high-water checker claims it will not discard records.
            # Synthetic continuity coordinates hold every other gate constant.
            item = VersionTests()
            item.setUp()
            require(item.attempt == case.attempt, "different original attempt")
            item.before = replace(
                item.before, high_water=high, issued=tuple(range(1, high + 1)), archived=()
            )
            for risk, explicit in ((None, False), (True, False), (False, True)):
                reader = replace(
                    item.reader, recovered=item.before, would_discard=risk, independent_transfer=True,
                    pre_restart=(case.end,),
                )
                proof = item.proof(S.TERMINATION, first)
                result = item.compatible(reader, transferred=(proof,), deletes_evidence=explicit)
                yield "pressure-recheck", disposition(True, True, risk, explicit, False, visible), result
                require(result is visible, "independent restart control failed")
