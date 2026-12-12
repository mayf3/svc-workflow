"""Negative controls on detached copies. The worker and its files are never changed."""

from copy import deepcopy

from bindings import context, e
from contract import promise_set
from evaluation import check_configuration, check_publication, version_proofs
from partition import ABSENT, SPLIT, partitions
from dispatch import proof_of_test, valid_run
from readback import check_trace
from receivers import compare_delivery
from sources import encode, require, sha


def substitutions(row):
    for key in ("allowed", "compatible", "grants"):
        yield key, False
    yield "receivers", 1
    yield "high", 1
    for key in (
        "intent",
        "checkpoint",
        "ledger",
        "root",
        "scope",
        "checker",
        "target",
        "exchange",
        "material",
        "coordinate",
        "predecessor",
    ):
        yield key, sha(encode(["other", row[key]]))
    yield "event", ["POST", "verified", 2]
    yield "epoch", 2


def rejects(action):
    try:
        action()
    except (RuntimeError, ValueError):
        return True
    return False


def probe(facts, inventory, diff, witness):
    groups = partitions(facts["opened"], facts["scenario"])
    blocked = facts["scenario"] in ABSENT
    original = facts["material"]
    bound = compare_delivery(original, groups[-1], inventory, blocked)
    checks = {}

    def denied(tag, action):
        require(tag not in checks and rejects(action), "unrejected origin counterexample")
        checks[tag] = True

    from history_check import origin_probes

    origin_probes(facts, denied)
    version = facts["release"]
    check_publication(version, facts["opened"], inventory, witness)
    for field in (version or {}):
        # Include fields whose change leaves the public digest invariant.
        changed = {**version, field: None}
        require(encode(changed) != encode(version), "ineffective version substitution")
        denied("release-" + field, lambda changed=changed: check_publication(
            changed, facts["opened"], inventory, witness
        ))
    denied("release-existence", lambda: check_publication(
        {} if version is None else None, facts["opened"], inventory, witness
    ))

    for k in ("binding", "control", "coordinate", "receipt", "consumer", "preflight", "consumed"):
        bad = deepcopy(original)
        bad["readers"][0][k] = False if k in ("preflight", "consumed") else sha(encode(["other", k]))
        denied(
            "invalid-reader-" + k, lambda bad=bad: compare_delivery(bad, groups[-1], inventory, blocked)
        )
    if facts["scenario"] in SPLIT:
        denied(
            "same-content-other-domain",
            lambda: compare_delivery(original, groups[0], inventory, blocked),
        )
    if facts["schedule"]["phase"] == "withheld":
        require(facts["trial"] is None, "test without permission")
    else:
        expected = proof_of_test(facts, inventory)
        for key, value in (
            ("queued", 0),
            ("attempted", 1),
            ("instances", 2),
            ("sent", 1),
            ("execution_class", "BUSINESS"),
            ("goal", "sourcing"),
        ):
            bad = deepcopy(facts)
            bad["trial"]["raw"]["article"][key] = value
            denied("trial-" + key, lambda bad=bad: proof_of_test(bad, inventory))
        changed = deepcopy(facts)
        changed["planned"]["run"] += "x"
        denied("different-trial", lambda: proof_of_test(changed, inventory))
        for key, value in (
            ("occurrences", 2),
            ("version", 9),
            ("jobRevision", 1),
            ("artifactSha256", sha(b"wrong")),
        ):
            altered = deepcopy(facts["schedule"])
            altered["durable"][key] = value
            denied(
                "durable-" + key,
                lambda altered=altered: valid_run(
                    altered, facts["planned"], expected, facts["scenario"]
                ),
            )
        for key, value in (
            ("deliveryAttempts", 2),
            ("deliveryTarget", {}),
            ("deliveryStatus", "unknown"),
            ("deliveries", 2),
            ("accepted", sha(b"substituted")),
        ):
            altered = deepcopy(facts["schedule"])
            altered[key] = value
            denied(
                "job-" + key,
                lambda altered=altered: valid_run(
                    altered, facts["planned"], expected, facts["scenario"]
                ),
            )
    if blocked:
        return checks
    for i, group in enumerate(groups):
        key = "recovery" if i == 0 else "secondary"
        report = facts[key]
        last = report["audit"][-1]
        require(
            e.is_ref(last["material"]) and (last["material"] == bound) == (group is groups[-1]),
            "misbound consumer check",
        )
        check_trace(report, inventory, diff, facts, group)
        for field, v in substitutions(last):
            other = deepcopy(report)
            other["audit"][-1][field] = v
            denied(
                key + "-" + field,
                lambda other=other, group=group: check_trace(other, inventory, diff, facts, group),
            )
        for field in ("nonce", "token", "image", "result", "version"):
            other = deepcopy(report)
            other["audit"][-1]["turn"][field] = sha(encode(["foreign", field]))
            denied(
                key + "-turn-" + field,
                lambda other=other, group=group: check_trace(other, inventory, diff, facts, group),
            )
        repeated = deepcopy(report)
        repeated["audit"][-1]["turn"] = deepcopy(repeated["audit"][-2]["turn"])
        denied(
            key + "-turn-reuse",
            lambda repeated=repeated, group=group: check_trace(repeated, inventory, diff, facts, group),
        )
        for n in range(7):
            other = deepcopy(report)
            other["audit"][n]["allowed"] = not other["audit"][n]["allowed"]
            denied(
                f"{key}-prior-{n}",
                lambda other=other, group=group: check_trace(other, inventory, diff, facts, group),
            )
    if len(groups) == 2:
        remixed = deepcopy(facts)
        remixed["recovery"], remixed["secondary"] = remixed["secondary"], remixed["recovery"]
        denied(
            "whole-domain-swap",
            lambda: check_configuration(remixed, remixed["opened"], inventory, diff, witness),
        )
        if facts["scenario"] == "split":
            host = context(groups[0])
            first = promise_set(groups[0], inventory, facts["planned"]).promises[0]

            def infrastructure(batch):
                version = version_proofs(host, first, batch, inventory)["versions"]
                return version.configuration.fact.infrastructure_verified

            bad = deepcopy(facts)
            bad["recovery"]["audit"][-1].update(allowed=False, compatible=False, receivers=0)
            denied("foreign-success-no-local-post", lambda: infrastructure(bad))
            require(infrastructure(facts) is True, "positive POST not observed")
            independent = deepcopy(facts)
            del independent["material"]
            del independent["secondary"]
            require(infrastructure(independent) is True, "depends on foreign infrastructure proof")
            checks["positive-local-without-foreign-proof"] = True
    return checks
