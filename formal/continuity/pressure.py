"""Native controls and exact dependency dispositions, using disposable keys."""

from dataclasses import replace
from itertools import product

from archive import stage
from bindings import S, d, e, ref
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
        helper = HERE / "receipt.mjs"
        (folder / helper.name).write_bytes(helper.read_bytes())
        result = native(folder, [NODE, script.name])
    return dict(**result, modules=pins, script=sha(script.read_bytes()), helper=sha(helper.read_bytes()),
                runtime=sha(NODE.read_bytes()))


def bits(*values):
    require(all(type(v) is bool for v in values), "untyped disposition")
    return " ".join(str(v).lower() for v in values)


def disposition(valid, dependent, risk, extra, released, consistent, transferred):
    value = "none" if risk is None else "some " + bits(risk)
    fields = [bits(valid), bits(dependent), value, bits(extra), bits(consistent),
              bits(released), bits(transferred)]
    return "Disposition.allowed ⟨" + ",".join(fields) + "⟩"


def timing_vectors():
    from continuity.test_decisions import VersionTests, k

    item = VersionTests()
    item.setUp()
    epoch = e.Restart(k(37), k(101), 8)
    end = e.Termination(item.attempt, e.End.SETTLED, k(140))
    other = replace(epoch, token=k(102))
    doc = replace(item.reader, restart=epoch, pre_restart=(end,), independent_transfer=True)
    for checked, observed, variant in product((7, 8, 9), (7, 8, 10), range(9)):
        expected = other if variant == 1 else epoch
        checker = other if variant in (2, 8) else epoch
        read = other if variant in (3, 8) else epoch
        if variant == 4:
            read = replace(epoch, candidate=k(38))
        if variant == 5:
            read = replace(epoch, at=7)
        state = replace(end, receipt=k(141)) if variant == 6 else end
        if variant == 7:
            state = replace(end, state=e.End.PENDING)
        proof = item.proof(S.TERMINATION, e.RestartRead(read, state), observed=observed)
        reader = item.proof(S.CHECKER, replace(doc, restart=checker), observed=checked)
        result = d.compatible(item.ctx, item.root, k(37), item.before, reader, (proof,),
                              expected_restart=expected)

        def stamp(s):
            return f"⟨{37 if s.candidate == k(37) else 38},{101 if s.token == k(101) else 102},{s.at}⟩"

        value = 141 if variant == 6 else 140
        closed = bits(variant != 7)
        predicate = (f"Disposition.joins {stamp(expected)} 37 {stamp(checker)} {checked} 42 140 true "
                     f"⟨{stamp(read)},{observed},42,{value},{closed}⟩")
        yield "restart-identity", predicate, result


def local_vectors():
    from continuity.test_decisions import VersionTests, k

    yield from timing_vectors()
    item = VersionTests()
    item.setUp()
    epoch = e.Restart(k(37), k(101), 8)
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
                evidence = () if transfer is None else (
                    item.proof(S.TERMINATION, e.RestartRead(epoch, transfer)),
                )
                reader = replace(
                    item.reader, recovered=item.before, restarted=valid, would_discard=risk,
                    independent_transfer=independent, pre_restart=(end,), restart=epoch,
                )
                actual = item.compatible(
                    reader, transferred=evidence, releases=releases, deletes_evidence=extra,
                    expected_restart=epoch,
                )
                consistent = sample not in ("changed", "evicted")
                model = disposition(valid, dependent, risk, extra, released, consistent, sample == "exact")
                yield "reader-" + sample, model, actual


def native_vectors(sealed):
    from continuity.test_decisions import CaseTests, VersionTests, k

    # Recreate the isolated histories. The exact statuses and both native
    # classifiers must replay, including the order in which the readers open.
    require(encode(run()) == encode(sealed), "non-reproducible pressure evidence")
    fork = sealed["fork"]
    require(e.is_ref(fork["ok"]) and e.is_ref(fork["fail"]) and fork["ok"] != fork["fail"],
            "same status hid a different terminal result")
    item = VersionTests()
    item.setUp()
    epoch = e.Restart(k(37), k(101), 8)
    end = e.Termination(item.attempt, e.End.SETTLED, fork["ok"])
    for name, risk in product(("ok", "fail"), (None, False, True)):
        reader = replace(item.reader, restart=epoch, would_discard=risk,
                         pre_restart=(end,), independent_transfer=True)
        fact = e.RestartRead(epoch, replace(end, receipt=fork[name]))
        accepted = item.compatible(reader, transferred=(item.proof(S.TERMINATION, fact),),
                                   expected_restart=epoch)
        result = name == "ok"
        yield "same-status", disposition(True, True, risk, False, False, result, result), accepted
        require(accepted is result, "outcome substitution")
    schedule = [(False, n) for n in (0, 254, 255, 256, 257)] + [(True, n) for n in (0, 1, 2, 8)]
    for (groups, n), obs in zip(schedule, sealed["rows"], strict=True):
        high = 16 + n if groups else 1
        hot = groups or n < 256
        compact = groups and n > 0
        size = high if groups else min(n + 1, 256)
        require(
            e.is_ref(obs["original"]) and obs["generations"] is groups and type(obs["n"]) is int and obs["n"] == n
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
                result=obs['original'] if visible else None,
                count=8 if lost else size, high=high,
            )
            require(encode(expected) == encode(obs[path]), "query or restart drift")
            if groups:
                expr = f"Disposition.restart {high} {7+n} {bits(path == 'first')}"
                if path in ("second", "restored"):
                    expr = (f"Disposition.reopen (Disposition.restart {high} {7+n} true) "
                            f"{high} {7+n} false")
                if path == "restored":
                    expr = f"Disposition.reopen ({expr}) {8 if compact else high} 7 true"
            else:
                expr = f"Disposition.retained {n}"
            yield "pressure-" + path, expr, obs[path]["eligible"][0]

            # The fixture supplies all OTHER re-entry conditions. Never
            # promote a missing lookup or an archive to a trusted read.
            case = CaseTests()
            case.setUp()
            case.end = replace(case.end, receipt=obs["original"])
            first = replace(case.end, state=e.End(obs[path]["primary"]), receipt=obs[path]["result"])
            second = first if obs[path]["sameKey"] else replace(first, state=e.End.NEVER, receipt=None)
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
            epoch = e.Restart(k(37), ref("test-restart", groups, n, path), 8)
            for risk, explicit in product((None, True, False), (False, True)):
                reader = replace(
                    item.reader, recovered=item.before, would_discard=risk, independent_transfer=True,
                    pre_restart=(case.end,), restart=epoch,
                )
                proof = item.proof(S.TERMINATION, e.RestartRead(epoch, first))
                result = item.compatible(reader, transferred=(proof,), deletes_evidence=explicit,
                                         expected_restart=epoch)
                yield "pressure-recheck", disposition(
                    True, True, risk, explicit, False, visible, visible
                ), result
                require(result is visible, "independent restart control failed")
