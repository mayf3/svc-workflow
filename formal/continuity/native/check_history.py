"""Run only the private old-case controls. No Core or business acceptance is implied."""
from copy import deepcopy
import json
import os

from . import BASE, _require, laboratory
from .canary import run_canary, verify_canary
from .check import TestAuthority, _hash, _reject, identity_probes
from .history import verify_history


def _batch(held, receipt):
    authorities = {}

    def deliver(row):
        key = row["domain"], row["owner"]
        return authorities.setdefault(key, TestAuthority()).deliver(row)

    def verify(index, phase, row):
        return authorities[row["domain"], row["owner"]](index, phase, row)

    with laboratory(verify, split=True, historical=True) as lab:
        if receipt:
            lab.bind_source(BASE, "https://github.com/mayf3/svc-workflow/pull/161", receipt)
        opened = lab.open(deliver=deliver)
        _require(len(authorities) == 2 and lab.upgrade_read() is None, "wrong original topology")
        release = lab.publish_upgrade()
        _require(lab.read() == opened, "publication changed the old cohort")
        resolved = {}
        for i, row in enumerate(opened):
            # Even a valid post-upgrade Owner cannot bypass the host check.
            _require(lab.resolve(i) == row, "unauthorized action")
            if held:
                continue
            authority = authorities[row["domain"], row["owner"]]
            authority.register("resolve", row)
            active = lab.resolve(i)
            resolved[str(i)] = active
            _require(active["resume"] and active["visit"] == active["current_visit"]
                     and active["origin_submissions"] == 0, "wrong recovery point")
            authority.register("advance", active)
            done = lab.advance(i)
            _require(done["node"] == row["goal"] and done["origin_submissions"] == 1,
                     "original visit did not reach its own target")
        after = lab.read()
        _require(lab.read() == after and (after == opened) is held, "unstable historical result")
        result = dict(scenario="past-held" if held else "past", build=lab.provenance, opened=opened,
                      after=after, resolved=resolved, release=release)
    _require(verify_history(result), "uncorroborated pre-upgrade state")
    return result


def _substitutions(held, completed):
    # Use the same captured cohort. Both dispatch copies can agree and still
    # belong to a different root. The platform pair even shares its Owner,
    # graph, authorized transitions and current node.
    rejected = []

    def reject(label, batch):
        _reject(lambda: verify_history(batch))
        rejected.append(label)

    for i, j in (("0", "1"), ("2", "3")):
        for group in (("due", "current_due"), ("detail", "current_detail", "owner_actions")):
            batch = deepcopy(completed)
            source, target = batch["resolved"][j], batch["resolved"][i]
            for key in group:
                target[key] = source[key]
            reject("mixed-" + i + "-" + group[0], batch)
    for key in completed["resolved"]["0"]["due"]:
        batch = deepcopy(completed)
        row = batch["resolved"]["0"]
        for field in ("due", "current_due"):
            row[field][key] = batch["resolved"]["1"][field][key]
        reject("stale-" + key, batch)

    def replace(label, path, value):
        batch = deepcopy(completed)
        target = batch
        for field in path[:-1]:
            target = target[field]
        _require(target[path[-1]] != value, "ineffective fixture mutation")
        target[path[-1]] = value
        reject(label, batch)

    original = completed["opened"][1]
    for label, path, value in (
        ("visit", ("current_node_visit_id",), original["visit"]),
        ("actor", ("current_visit", "assignee_principal_id"), original["assignee"]),
        ("root", ("current_visit", "workflow_instance_id"), completed["opened"][0]["root"]),
        ("scope", ("authorized_actions_status",), "MISSING_EXECUTE_SCOPE"),
        ("version", ("instance", "workflow_state_version"), original["version"]),
        ("eligibility", ("current_visit", "eligibility", "classification"), "UNAVAILABLE"),
        ("actions", ("authorized_actions",), original["owner_actions"]),
    ):
        replace("successor-" + label, ("after", 1, "current_detail", "detail", *path), value)
    replace("successor-dispatch", ("after", 1, "current_due"), completed["resolved"]["1"]["due"])
    replace("historic-view", ("after", 1, "detail"), completed["after"][1]["current_detail"])
    replace("terminal-due", ("after", 0, "current_due"), {})
    replace("terminal-actor", ("after", 2, "detail"), completed["after"][3]["detail"])
    replace("wrong-author", ("after", 0, "submissions", 1, "actor"), original["assignee"])
    replace("wrong-command", ("after", 2, "submissions", 1, "test_receipt"),
            completed["after"][3]["submissions"][1]["test_receipt"])
    replace("shifted-bridge", ("resolved", "0"), completed["after"][0])
    replace("premature", ("resolved", "2"), completed["opened"][2])
    replace("stale-plan", ("build", "historical", "plan", 1, "current_detail"), original["current_detail"])
    steps = completed["build"]["processes"]
    a, b = [i for i, step in enumerate(steps) if step["phase"] == "resolve"][:2]
    replace("missing-commands", ("build", "processes"),
            [step for step in steps if step["phase"] not in ("advance", "resolve")])
    swapped = list(steps)
    swapped[a], swapped[b] = steps[b], steps[a]
    replace("swapped-commands", ("build", "processes"), swapped)
    for key in ("slot", "expected", "test_receipt"):
        replace("mixed-" + key, ("build", "processes", a, key), steps[b][key])
    for key in ("svc", "binary_sha256"):
        replace("old-" + key, ("build", "processes", a, key), steps[0][key])
    replace("missing-read", ("build", "processes"), steps[:-2])
    replace("unknown-read", ("build", "processes", -1, "phase"), "other")
    replace("different-output", ("build", "processes", -1, "result_sha256"), "0" * 64)
    for phase in ("resolve", "advance"):
        batch = deepcopy(held)
        batch["build"]["processes"].append(next(step for step in steps if step["phase"] == phase))
        reject("held-" + phase, batch)
    return rejected


def run():
    def invalid():
        with laboratory(lambda *_: None, historical=True):
            raise AssertionError("a single-domain historical run was admitted")

    _reject(invalid)
    held = _batch(True, None)
    completed = _batch(False, _hash(held))
    call = _hash(completed["release"])
    canary = run_canary(call)
    _require(verify_canary(canary, call)
             and canary["provenance"]["binary_sha256"] == completed["build"]["binary_sha256"],
             "canary did not run the same current Svc")
    changes = ("reader", "clock", "denial", "other", "request", "resolution", "generation")
    for change in changes:
        batch = deepcopy(completed)
        h = batch["build"]["historical"]
        if change == "reader":
            h["prior"]["binary_sha256"] = h["current"]["binary_sha256"]
        elif change == "clock":
            h["retry41"], h["partial"] = h["partial"], h["retry41"]
        elif change == "denial":
            h["held"]["denials"][0][5] = h["held"]["denials"][1][5]
        elif change == "other":
            batch["build"]["historical"] = held["build"]["historical"]
        elif change == "request":
            batch["opened"][0]["request"]["command"] = batch["opened"][1]["request"]["command"]
        elif change == "resolution":
            batch["resolved"]["2"]["owner_actions"] = batch["opened"][2]["owner_actions"]
        else:
            h["old44"]["version"] = 42
        _reject(lambda batch=batch: verify_history(batch))
    return dict(held=held, completed=completed, canary=canary, rejected=changes,
                identities=dict(held=identity_probes(held), completed=identity_probes(completed)),
                substitutions=_substitutions(held, completed))


if __name__ == "__main__":
    os.umask(0o077)
    print(json.dumps(run(), sort_keys=True, indent=2))
