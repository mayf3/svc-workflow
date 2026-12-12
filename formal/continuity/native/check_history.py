"""Run only the private old-case controls. No Core or business acceptance is implied."""
from copy import deepcopy
import json
import os

from . import BASE, _require, laboratory
from .canary import run_canary, verify_canary
from .check import TestAuthority, _hash, _reject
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
    return dict(held=held, completed=completed, canary=canary, rejected=changes)


if __name__ == "__main__":
    os.umask(0o077)
    print(json.dumps(run(), sort_keys=True, indent=2))
