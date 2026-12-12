"""Witness ownership negative controls. Never point these at a non-laboratory directory."""

from __future__ import annotations
from dataclasses import replace
import json
import shutil

from sources import encode, require, scratch, sha
import bindings  # noqa: F401 -- local checkout on sys.path
from continuity.engine import Engine
from continuity.test_engine import Fixture, install


def rewind(work, *, both):
    isolated = work / "private"
    plan = install(isolated)
    host = Fixture(plan)
    engine = Engine(plan, host)
    require(engine.enroll().status == "ENROLLED", "new test install failed")
    host.grant = replace(host.grant, first=False)
    previous = work / "checkpoint"
    shutil.copytree(isolated, previous)
    first = engine.step()
    require(
        first.status == "REPAIRED" and first.remaining == 2 and first.generation == 1, "missing debit"
    )
    # Replace the candidate store alone, then both stores in a separate example.
    # The latter deliberately violates the independent witness assumption.
    for local in [plan.workspace] + ([plan.authority] if both else []):
        require(local.parent == isolated and not local.is_symlink(), "not a fixture")
        old = local.with_suffix(".written")
        old.mkdir()
        for item in list(local.iterdir()):
            item.rename(old / item.name)
        shutil.copytree(previous / local.name, local, dirs_exist_ok=True)
    next_engine = Engine(plan, host)
    status = next_engine.status()
    retry = next_engine.step()
    if both:
        require(
            status.status == "READY" and retry.status == "REPAIRED" and retry.remaining == 2,
            "double rollback is now distinguishable, revisit limitation",
        )
    else:
        require(
            status.status == retry.status == "UNKNOWN" and next_engine.read() is None,
            "single rollback escaped independent custody",
        )
    return dict(
        both=both,
        first=first.status,
        observed=status.status,
        second=retry.status,
        firstLeft=first.remaining,
        nextLeft=retry.remaining,
        sameIntent=retry.intent == first.intent,
    )


def main():
    examples = []
    for both in (False, True):
        with scratch() as work:
            examples.append(rewind(work, both=both))
    print(json.dumps(dict(cases=examples, sha256=sha(encode(examples))), indent=2))


if __name__ == "__main__":
    main()
