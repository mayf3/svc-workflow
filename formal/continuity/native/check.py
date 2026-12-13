"""Offline Svc controls. Test receipts here exercise gates only, without a Core or platform claim."""
from copy import deepcopy
from datetime import UTC, datetime
from hashlib import sha256
import json
import os
import signal
import sys

from . import BASE, _checked_source, _correlate, _require, controls, laboratory
from .build import HERE, digest
from .upgrade import _sign, verify_upgrade


def _hash(obj):
    return sha256(json.dumps(obj, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def _coordinate(row, phase):
    return [phase, *(row[k] for k in ("domain", "root", "intent", "visit", "case", "version",
                                     "current_visit", "owner", "assignee", "delivery_sha256", "source_binding"))]


class TestAuthority:
    """A closed fixture provider with independent, pre-registered per-command receipts."""
    def __init__(self):
        self.expected = {}
        self.delivered = {}

    def deliver(self, row):
        due = row["due"]
        inst = row["detail"]["detail"]["instance"]
        _require(due == row["current_due"] and len(due) == 7 and due["dispatchIntentId"] == row["intent"]
                 and due["workflowInstanceId"] == row["root"] and due["nodeVisitId"] == row["visit"]
                 and due["ownerPrincipalId"] == row["assignee"] and row["version"] == row["baseline"]
                 and inst["workflow_state_version"] == row["baseline"], "unbound synthetic delivery")
        receipt = _hash(["controlled test delivery", row])
        self.delivered[row["root"]] = receipt
        return receipt

    def register(self, phase, row):
        _require(phase == "resolve" and row["status"] == "OWNER_PENDING" or
                 phase == "advance" and row["resume"] and row["resume"]["nodeVisitId"] == row["visit"],
                 "invalid synthetic authority request")
        bound = _coordinate(row, phase)
        self.expected[row["slot"], phase] = (bound, _hash(["test authorization", bound]))

    def __call__(self, i, phase, row):
        bound, receipt = self.expected.get((i, phase), (None, None))
        if self.delivered.get(row["root"]) != row["delivery_sha256"]:
            return None
        return receipt if bound == _coordinate(row, phase) else None


def _interrupt(lab, phase, operation):
    # This client is the only process killed. Its Rust child has already
    # completed and exited. The independent observer owns the original PG.
    pid = os.fork()
    if pid == 0:
        try:
            run = lab._run

            def interrupt(operation, *args):
                result = run(operation, *args)
                if operation == phase:
                    os.kill(os.getpid(), signal.SIGKILL)
                return result

            lab._run = interrupt
            operation()
        finally:
            os._exit(91)
    _, status = os.waitpid(pid, 0)
    result = os.waitstatus_to_exitcode(status)
    _require(result == -signal.SIGKILL, "lost-reply control did not reach the commit")
    return result


def _lose_reply(lab, phase, index):
    result = _interrupt(lab, phase, lambda: getattr(lab, phase)(index))
    actual = lab.read()[index]
    _require(getattr(lab, phase)(index) == actual, "duplicate native command after lost reply")
    return actual, {"phase": phase, "slot": index, "exit": result, "post_state": _hash(actual)}


def identity_probes(batch):
    """Change one independent fact and refresh every affected process digest."""
    from .history import verify_history
    from .runs import _Journal, verify_runs

    original = _sign(batch)
    build = batch["build"]
    divided, past = "cross_domain" in build, "historical" in build
    control = build.get("loss_control")
    release = control["publication"] if control else batch["release"]
    rejected = []

    def reject(label, field, other, stage="prior"):
        trial = deepcopy(batch)
        full = trial
        if control:
            loss = trial["build"]["loss_control"]
            full = dict(trial, release=loss["publication"],
                        resolved={str(i): r for i, r in enumerate(loss["bridges"])})
        # Slot 2 never carries a killed client's independent post-state hash.
        bridge = full["resolved"].get("2")
        final = full["after"][2]
        if stage == "prior":
            for row in (full["opened"][2], bridge, final):
                if row is not None:
                    row["submissions"][0][field] = other
        elif stage == "resolution":
            bridge["resolution"][field] = final["resolution"][field] = other
        else:
            final["submissions"][-1][field] = other
        journal = _Journal(full)
        journal.start(divided, past)
        if control:
            journal.lost_control(divided)
        else:
            journal.exercise(full["scenario"], standalone=set(full) == {
                "opened", "after", "build", "scenario", "resolved", "release"})
        trial["build"]["processes"] = journal.steps
        verify_runs(full, False)
        _reject(lambda: verify_history(trial))
        rejected.append(label)

    first = batch["opened"][0]
    for field in ("command", "event"):
        reject("request-" + field, field, first["request"][field])
        reject("original-" + field, field, first["submissions"][0][field])
        if batch["after"][2]["resolution"]:
            reject("decision-" + field, field, first["request"][field], "resolution")
            reject("advance-" + field, field, batch["after"][2]["resolution"][field], "advance")
    for key in ("blocked_command", "adoption_command"):
        reject(key, "command", first[key])
    if divided:
        reject("foreign-refusal", "command", build["cross_domain"]["denials"][0]["command"])
    if past:
        reject("late-refusal", "command", build["historical"]["held"]["denials"][0][1])
    if release:
        for key in ("draft_command", "graph_command", "publish_command", "foreign_publish_command"):
            if key in release:
                reject(key, "command", release[key])
    reject("nil-event", "event", "00000000-0000-0000-0000-000000000000")
    reject("malformed-command", "command", False)
    _require(_sign(batch) == original, "identity probes changed original evidence")
    return rejected


def _loss_control(lab, original, resolved, final, interruptions, publication=None):
    from .history import verify_history

    # A killed test client cannot add a successful process record to its
    # parent's journal. Preserve the wait status and subsequent original-key
    # readback specifically for this standalone negative control.
    proof = lab.provenance
    proof["loss_control"] = dict(interruptions=interruptions, bridges=resolved, publication=publication)
    batch = dict(opened=original, after=final, build=proof)
    _require(verify_history(batch) is False, "wrong control profile")
    identity_probes(batch)
    forged = deepcopy(batch)
    forged["build"]["loss_control"]["interruptions"][0]["exit"] = 0
    _reject(lambda: verify_history(forged))
    forged = deepcopy(batch)
    records = forged["build"]["loss_control"]["bridges"]
    records[0]["due"] = records[0]["current_due"] = records[1]["current_due"]
    _reject(lambda: verify_history(forged))
    forged = deepcopy(batch)
    records = forged["build"]["loss_control"]["bridges"]
    for field in ("detail", "current_detail", "owner_actions"):
        records[2][field] = records[3][field]
    _reject(lambda: verify_history(forged))
    forged = deepcopy(batch)
    steps = forged["build"]["processes"]
    steps.remove(next(s for s in steps if s["phase"] == "advance"))
    _reject(lambda: verify_history(forged))
    return proof


def positive():
    auth = TestAuthority()
    with laboratory(auth) as lab:
        original = lab.open(deliver=auth.deliver)
        _require(lab.read() == original, "observer mismatch")
        for row in original:
            auth.register("resolve", row)
        # Cross-root proof substitution must not cause any write.
        saved = auth.expected[0, "resolve"]
        auth.expected[0, "resolve"] = auth.expected[1, "resolve"]
        _require(lab.resolve(0) == original[0] and lab.read() == original, "borrowed resolution")
        auth.expected[0, "resolve"] = saved
        lost, resolved = [], []
        for i in range(4):
            if i == 0:
                row, exit_info = _lose_reply(lab, "resolve", i)
                lost.append(exit_info)
            else:
                row = lab.resolve(i)
            _require(row["resume"] and row["resolution"]["test_receipt"] == auth.expected[i, "resolve"][1]
                     and row["current_visit"] == original[i]["visit"], "wrong resolved case")
            resolved.append(row)
        _require(lab.advance(0) == resolved[0] and lab.read() == resolved, "advance without its own receipt")
        for row in resolved:
            auth.register("advance", row)
        for i in range(4):
            if i == 1:
                row, exit_info = _lose_reply(lab, "advance", i)
                lost.append(exit_info)
            else:
                row = lab.advance(i)
            trail = row["submissions"][row["before_submissions"]:]
            _require(trail and all(e["test_receipt"] == auth.expected[i, "advance"][1] for e in trail)
                     and row["origin_submissions"] == 1 and row["current_visit"] != row["visit"]
                     and row["node"] == row["goal"] and not row["resume"], "missing native goal evidence")
        final = lab.read()
        _require([r["version"] for r in final] == [6, 9, 7, 7] and
                 [r["terminal"] for r in final] == [True, False, True, True], "wrong graph endpoints")
        return dict(original=original, resolved=resolved, final=final, lost_replies=lost,
                    provenance=_loss_control(lab, original, resolved, final, lost))


def held():
    auth = TestAuthority()
    with laboratory(auth) as lab:
        original = lab.open()
        for i, row in enumerate(original):
            _require(lab.resolve(i) == row and lab.advance(i) == row, "changed without receipt")
        final = lab.read()
        _require(final == original and all(r["status"] == "OWNER_PENDING" and r["delivery_sha256"] is None
                                           and not r["origin_submissions"] for r in final),
                 "unproven original dropped")
        before, after = _hash(original), _hash(final)
        return dict(before=before, after=after, unchanged=True, original=original, provenance=lab.provenance)


def remedy_without_predecessor():
    auth = TestAuthority()
    with laboratory(auth) as lab:
        original = lab.open()
        auth.register("resolve", original[0])
        control = lab.resolve(0)
        _require(control["resume"] and control["delivery_sha256"] is None, "ordinary remedy lost")
        auth.register("advance", control)
        _require(lab.advance(0) == control, "missing predecessor accepted")
        return dict(owner_control=control, no_delivery_no_advance=True,
                    provenance=lab.provenance)


def missing_delivery():
    auth = TestAuthority()
    with laboratory(auth) as lab:
        try:
            lab.open(deliver=lambda row: auth.deliver(row) if row["slot"] != 2 else None)
        except RuntimeError as exc:
            _require(str(exc) == "missing or duplicate isolated delivery", "unexpected block")
        else:
            raise RuntimeError("incomplete delivery opened an assistance case")
        planned = lab.planned()
        _require(len(planned) == 4 and len(auth.delivered) == 2 and
                 not any(e["phase"] == "open" for e in lab.provenance["processes"]), "unexpected case")
        return dict(planned_sha256=_hash(planned), confirmed_callbacks=2, assistance_cases=0,
                    provenance=lab.provenance)


def _reject(f):
    try:
        f()
    except RuntimeError:
        return
    raise RuntimeError("invalid fixture evidence accepted")


def source_control(positive_run):
    # The isolated Svc under test was archived from the local #160 merge.
    # Hash the exact positive-run JSON held in this same report. Parent runs
    # separately establish the actual candidate/remote/receipt relation.
    url = "https://github.com/mayf3/svc-workflow/pull/160"
    receipt = _hash(positive_run)
    for invalid in (("1" * 40, url, receipt), (BASE[:-1], url, receipt),
                    ("9ab148357917d2bf41f1903ee3c763d09e1b4659", url, receipt),
                    (BASE, url.replace("svc-workflow", "other"), receipt),
                    (BASE, url + "?alternate", receipt), (BASE, url, receipt[:-1])):
        _reject(lambda invalid=invalid: _checked_source(*invalid))
    auth = TestAuthority()
    with laboratory(auth) as lab:
        binding = lab.bind_source(BASE, url, receipt)
        _reject(lambda: lab.bind_source(BASE, url, receipt))
        original = lab.open(deliver=auth.deliver)
        _reject(lambda: lab.bind_source(BASE, url, receipt))
        _require(original[0]["source_binding"] == binding and all(
            r["source_binding"] is None for r in original[1:]), "scope leaked")
        auth.register("resolve", original[0])
        resolved = lab.resolve(0)
        auth.register("advance", resolved)
        after = lab.advance(0)
        checked = lab.read()
        _require(checked[0] == after and checked[1:] == original[1:] and after["node"] == "done",
                 "source-bound path changed another root")
        edges = after["submissions"][1:]
        _require([e["source"] for e in edges] == ["step_2", "step_3"] and
                 all(e["source_binding"] == binding and e["evidence_ref"]["sha256"] == receipt
                     and e["evidence_ref"]["version"] == BASE for e in edges), "source proof absent")
        for index in (1, 2):
            tampered = deepcopy(after)
            tampered["submissions"][index]["evidence_ref"]["rootVisitId"] = original[1]["visit"]
            native = {k: after[k] for k in ("root", "case", "version", "current_visit")}
            _reject(lambda tampered=tampered, native=native: _correlate(0, tampered, native))
        return dict(binding=binding, before=original[0], resolved=resolved, after=after, provenance=lab.provenance,
                    rejected_coordinates=6, rejected_substitutions=2, receipt_object="positive")


def upgrade_control():
    auth = TestAuthority()
    with laboratory(auth) as lab:
        _reject(lab.upgrade_read)
        _reject(lab.publish_upgrade)
        original = lab.open(deliver=auth.deliver)
        _require(lab.upgrade_read() is None, "upgrade appeared before publication")
        # The original test supervisor does not retain the publisher's reply.
        exit_code = _interrupt(lab, "upgrade", lab.publish_upgrade)
        observed = lab.upgrade_read()
        _require(observed and original == lab.read(), "publication affected the cohort")
        # Replay all three native commands using their original identifiers.
        published = lab.publish_upgrade()
        reread = lab.read()
        _require(published == observed == lab.upgrade_read() == lab.publish_upgrade() and reread == original,
                 "publication retry changed a receipt, root or graph")
        raw = lab._run("upgrade-sql")
        rejected = []
        for change in ("original", "owner", "instances", "v10_root", "unpublished", "trigger",
                       "schema", "actor", "publish_receipt", "missing_command"):
            forged = deepcopy(raw)
            v9, v10 = forged["versions"]
            if change == "original":
                forged["article"]["original_definition_version"] = v10["id"]
            elif change == "owner":
                forged["article"]["owner"] = original[1]["assignee"]
            elif change == "instances":
                forged["article"]["instances"] += 1
            elif change == "v10_root":
                v10["roots"] = 1
            elif change == "unpublished":
                v10["status"] = "DRAFT"
            elif change == "trigger":
                forged["article"]["immutable"] = False
            elif change == "schema":
                v10["doc"]["context_schema"] = v9["doc"]["context_schema"]
                v10["native_digest"] = _sign(v10["doc"])
            elif change == "actor":
                v10["doc"]["nodes"][0]["fixed_principal_id"] = original[1]["owner"]
                v10["native_digest"] = _sign(v10["doc"])
            elif change == "publish_receipt":
                next(r for r in forged["receipts"] if r["command_type"] == "DEFINITION_PUBLISH")[
                    "request_hash"] = forged["receipts"][0]["request_hash"]
            else:
                forged["receipts"].pop()
            _reject(lambda forged=forged: verify_upgrade(forged, original[1]))
            rejected.append(change)
        auth.register("resolve", original[1])
        resolved = lab.resolve(1)
        auth.register("advance", resolved)
        advanced = lab.advance(1)
        final = lab.read()
        _require(advanced["node"] == "approval" and advanced["definition_version"] == original[1]["definition_version"]
                 and final == [original[0], advanced, *original[2:]] and lab.upgrade_read() == observed,
                 "v10 superseded the original instance")
        return dict(before=_hash(original), after=_hash(reread), lost_reply_exit=exit_code,
                    observed=observed, replay=published, rejected=rejected, original=original[1],
                    resolved=resolved, advanced=advanced, provenance=lab.provenance)


def split_control(positive_run):
    # The outer test supervisor can compare all four. Each authority only
    # sees its own deliveries, registrations and current-row checks.
    authorities = {}

    def deliver(row):
        key = row["domain"], row["owner"]
        return authorities.setdefault(key, TestAuthority()).deliver(row)

    def verify(index, phase, row):
        return authorities[row["domain"], row["owner"]](index, phase, row)

    with laboratory(verify, split=True) as lab:
        binding = lab.bind_source(BASE, "https://github.com/mayf3/svc-workflow/pull/160", _hash(positive_run))
        original = lab.open(deliver=deliver)
        authority = [authorities[r["domain"], r["owner"]] for r in original]
        _require(len(authorities) == 2 and authority[0] is not authority[1] and
                 authority[1] is authority[2] is authority[3] and
                 [len(a.delivered) for a in authorities.values()] == [1, 3], "wrong Owner partition")
        cross = lab.provenance["cross_domain"]
        _require(cross["before"] == cross["after"] and cross["added_receipts"] == 4
                 and all(d["actor"] != d["owner"] and d["actor_domain"] != d["domain"]
                         and d["response"] == 403 and d["case_response"] == 404 for d in cross["denials"]),
                 "unverified foreign Owner check")
        _require(lab.upgrade_read() is None, "premature split publication")
        lost = _interrupt(lab, "upgrade", lab.publish_upgrade)
        observed = lab.upgrade_read()
        published = lab.publish_upgrade()
        _require(published == observed and published["article_enrolled"] == 3 and published["enrolled"] == 4
                 and published["owner"] == original[1]["owner"] and published["domain"] == original[1]["domain"]
                 and published["foreign_publish_response"] == 404
                 and published["foreign_publish_command"] != published["publish_command"]
                 and lab.read() == original, "foreign publication succeeded or article cohort changed")
        # Keep one group blocked while the other completes, then issue an
        # independent grant for each of the three remaining original cases.
        resolved = []
        for i, row in enumerate(original):
            authority[i].register("resolve", row)
            resolution = lab.resolve(i)
            resolved.append(resolution)
            _require(resolution["resolution"]["actor"] == row["owner"], "wrong Owner resolved case")
            authority[i].register("advance", resolution)
            result = lab.advance(i)
            _require(result["node"] == row["goal"] and result["origin_submissions"] == 1
                     and result["definition_version"] == row["definition_version"], "wrong split endpoint")
            if i == 0:
                _require(result["source_binding"] == binding and lab.read()[1:] == original[1:]
                         and not authority[1].expected, "repair admission crossed into article domain")
        final = lab.read()
        _require(lab.upgrade_read() == observed, "second domain version changed")
        interrupted = [dict(phase="upgrade", exit=lost, post_state=_hash(observed))]
        return dict(original=original, final=final, published=published, lost_reply_exit=lost,
                    provenance=_loss_control(lab, original, resolved, final, interrupted, published))


def run():
    started = datetime.now(UTC).isoformat()
    positive_run = positive()
    result = dict(scope="isolated_native_svc_with_synthetic_authority", started=started,
                  python=sys.version.split()[0], check_sha256=digest(HERE / "check.py"),
                  build_sha256=digest(HERE / "build.py"), positive=positive_run,
                  source_control=source_control(positive_run), upgrade_control=upgrade_control(),
                  split_control=split_control(positive_run),
                  held=held(), remedy_without_predecessor=remedy_without_predecessor(),
                  missing_delivery=missing_delivery(), duplicates=controls(),
                  finished=datetime.now(UTC).isoformat())
    raw = json.dumps(result, sort_keys=True)
    _require(not any(s in raw for s in ("/Users/", "fixture only", "fixture.invalid", "owned-test-token",
                                        "postgres://", "idempotency_key", "supportingPayload")), "raw content exposed")
    return result


if __name__ == "__main__":
    os.umask(0o077)
    print(json.dumps(run(), sort_keys=True, indent=2))
