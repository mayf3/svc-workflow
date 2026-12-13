"""Run only the no-delivery re-request control in a private historical cluster."""
from copy import deepcopy
import json
import os

from . import _require, laboratory
from .build import HERE, digest
from .check import TestAuthority
from .reentry import _inspect, query, verify_reentry
from .upgrade import _sign


def capture():
    grant = TestAuthority()
    with laboratory(grant, split=True, historical=True) as lab:
        rows = lab.open()
        opening = dict(build=lab.provenance, opened=rows)
        grant.register("resolve", rows[0])
        bridge = lab.resolve(0)
        _require(bridge["resume"] and lab.advance(0) == bridge, "advance without a predecessor")
        missing, = lab._run("reentry-missing")
        _require(lab.read() == [bridge, *rows[1:]], "failed submission moved the case")
        request, = lab._run("reentry-request")
        # The original four-case reader deliberately cannot admit a fifth
        # case. Use the separately scoped observer only from this point.
        lab._queries["reentry-sql"] = query()
        before = lab._run("reentry-sql")
        views, = lab._run("reentry-read")
        controls, = lab._run("reentry-control")
        after = lab._run("reentry-sql")
        reread, = lab._run("reentry-read")
        end = lab._run("reentry-sql")
        steps = lab.provenance["processes"][len(opening["build"]["processes"]):]
    return dict(opening=opening, resolved=bridge, missing=missing, request=request, before=before,
                views=views, controls=controls, after=after, reread=reread, end=end, steps=steps,
                sources={name: digest(HERE / name) for name in ("check_reentry.py", "reentry.py", "reentry.sql")})


def probes(report):
    """Replay with one contradiction at a time, always against a private copy."""
    original = _sign(report)
    summary = verify_reentry(report)
    rejected = []

    def substitute(path, value):
        changed = deepcopy(report)
        # When a repeated fact changes, alter all its copies and re-digest
        # the SQL/Rust observations. A matching digest cannot confer a role.
        sides = {"snapshot": ("before", "after", "end"), "post": ("after", "end"),
                 "authority": ("views", "reread")}
        for side in sides.get(path[0], (path[0],)):
            target = changed
            for field in (side, *path[1:-1]):
                target = target[field]
            _require(_sign(target[path[-1]]) != _sign(value), "ineffective reentry substitution")
            target[path[-1]] = value
        for step, label in zip(changed["steps"][-6:], ("before", "views", "controls", "after", "reread", "end"),
                               strict=True):
            step["result_sha256"] = _sign(changed[label] if step["phase"] == "reentry-sql" else [changed[label]])
        return changed

    def reject(name, path, value):
        changed = substitute(path, value)
        try:
            verify_reentry(changed)
        except RuntimeError:
            rejected.append(name)
        else:
            raise RuntimeError("unexpectedly accepted reentry substitution: " + name)

    first, other = report["opening"]["opened"][:2]
    for field, wrong in (
        ("assistance_case_id", first["case"]), ("domain_id", other["domain"]),
        ("workflow_instance_id", other["root"]), ("node_visit_id", other["visit"]),
        ("initial_owner_id", other["owner"]), ("request_command_id", first["request"]["command"]),
        ("managed", False), ("source", "SYSTEM_EXECUTION_ESCALATION"), ("rule_version", True),
    ):
        reject("birth-"+field, ("snapshot", "cases", 1, "birth", field), wrong)
    for field, wrong in (
        ("roots", 5), ("cases", 4), ("unresolved", 3), ("managed", 1), ("intakes", 1),
        ("submissions", 6), ("delivered", 1), ("questions", 1), ("custody", 1),
    ):
        reject("count-"+field, ("snapshot", "counts", field), wrong)
    for name, path, value in (
        ("old-birth", ("snapshot", "cases", 0, "birth"), report["after"]["cases"][1]["birth"]),
        ("other-case", ("snapshot", "cases", 3, "status"), "RESOLVED"),
        ("missing-birth", ("snapshot", "cases", 1, "birth"), None),
        ("stock-intake", ("snapshot", "cases", 1, "intakes"), 1),
        ("replaced-visit", ("snapshot", "originals", 0, "current_visit"), other["visit"]),
        ("new-work", ("snapshot", "originals", 0, "origin_submissions"), 1),
        ("different-pg", ("snapshot", "database"), report["after"]["database"] + 1),
        ("sent-wake", ("snapshot", "queued", 1, "attempts"), 1),
        ("wrong-wake", ("snapshot", "queued", 1, "payload", "assistanceCaseId"), first["case"]),
        ("old-command", ("snapshot", "commands", 2, "idempotency_sha256"), first["request"]["idempotency_sha256"]),
        ("old-event", ("snapshot", "commands", 2, "event", "id"), first["request"]["event"]),
        ("no-refusal", ("snapshot", "commands", 1, "response"), 200),
        ("old-reply", ("controls", "old_reply", "assistanceCaseId"), summary["new_case"]),
        ("guard", ("controls", "escalation"), ["ok", 200]),
        ("hidden-stale", ("controls", "stale"), ["ok", 200]),
        ("retry", ("request", "retry_replayed"), False),
        ("ghost-resolution", ("resolved", "resolution", "test_receipt"), "0"*64),
        ("stale-read", ("end", "observed"), report["before"]["observed"]),
        ("old-scope", ("authority", "owner_detail", "detail", "authorized_actions"), first["owner_actions"]),
        ("row-version", ("authority", "cases", 0, "version"), summary["resolved_version"]),
        ("unauthorized", ("authority", "readonly_actions"), first["owner_actions"]),
        ("resumed", ("authority", "old_resume", "evidence"), report["resolved"]["resume"]),
        ("still-due", ("authority", "due"), [report["resolved"]["due"]]),
        ("missing-fault", ("opening", "build", "historical", "fault", "durable"), 42),
        ("wrong-process", ("steps", -1, "phase"), "read"),
        ("stale-reader", ("steps", -2, "binary_sha256"), "0"*64),
        ("wrong-credit", ("summary", "residual"), 3),
    ):
        reject(name, path, value)
    # The new request event occurs in all three snapshots. The stale
    # refusal appears only in the last two. Keep every copy consistent.
    event = ("snapshot", "commands", 2, "event", "id")
    command = ("post", "commands", 3, "command")
    build = report["opening"]["build"]
    for i, row in enumerate(report["opening"]["opened"]):
        reject(f"request-command-{i}", command, row["request"]["command"])
        if i:  # slot zero's original request is already the old-event control
            reject(f"request-event-{i}", event, row["request"]["event"])
        for field in ("blocked_command", "adoption_command"):
            reject(f"{field}-{i}", command, row[field])
        reject(f"foreign-{i}", command, build["cross_domain"]["denials"][i]["command"])
        reject(f"late-{i}", command, build["historical"]["held"]["denials"][i][1])
        for j, edge in enumerate(row["submissions"]):
            reject(f"prior-command-{i}-{j}", command, edge["command"])
            reject(f"prior-event-{i}-{j}", event, edge["event"])
    for i, record in enumerate(report["after"]["commands"]):
        if i != 3:
            reject(f"reentry-command-{i}", command, record["command"])
    reject("resolution-event", event, report["resolved"]["resolution"]["event"])
    # A UUID may identify one command and one event in different tables.
    for path, other_id in ((event, first["blocked_command"]), (command, first["request"]["event"])):
        _require(verify_reentry(substitute(path, other_id)) == summary, "mixed identity namespaces")
    _require(_sign(report) == original and len(rejected) == len(set(rejected)), "probe altered its source")
    return rejected


def run():
    report = capture()
    report["summary"] = _inspect(report)
    probes(report)
    return report


if __name__ == "__main__":
    os.umask(0o077)
    print(json.dumps(run(), sort_keys=True, separators=(",", ":"), ensure_ascii=False))
