"""Independent expected receipts for typed, complete post-run comparison."""
from datetime import datetime, timezone
import os
from uuid import UUID
from ledger import Refused, decode, digest_id, need, pack, seal, sha, read_bytes
import host
import pure
from challenge import stock, encode, projection


def exact(record, expected, kind):
    # bool is a subclass of int. Never accept False for OS status zero.
    need(pack(record) == pack(expected), kind)


def pid(value):
    need(type(value) is int and value > 1, "invalid process")
    return value


def ordered(times):
    need(all(type(x) is int and x > 0 for x in times)
         and all(x < y for x, y in zip(times, times[1:], strict=False)), "invalid time order")


def native_payload(root, trace, db, target, seed):
    strict = dict(readonly="on", schema_version=44, claims=1, requests=1, submissions=1, cards=0,
                  escalations=0, version=4, state="RESOLVED", node_kind="TERMINAL", revision=2,
                  event_order=True, receipts=["COMPLETED"] * 3)
    exact(db["facts"], strict, "native receipt facts")
    need(db["trace_sha256"] == seal(trace) and db["seed"] == seed
         and db["delivery_sha256"] == seal(target)
         and db["submission_sha256"] == seal(dict(rows=target, sha256=seal(target))), "SQL lineage")
    return dict(terminal=True, submissions=1, original_visit=True, version=4, claims=1,
                human_escalations=0, cards=0, answers=0, resolved=True, delivery_sha256=seal(target),
                same_payload=True, resolution_receipt="COMPLETED", submission_receipt="COMPLETED",
                root_sha256=sha(UUID(root["instance"]).bytes))


def process_run(run, times, record, code, policy):
    exact(record["code"], code, "process status")
    need(set(record) == {"code", "pid", "time", "policy"}
         and record["policy"] == sha(policy.encode()), "unobserved consumer or changed isolation")
    times.append(record["time"])
    return pid(record["pid"])


def recompute(p, code, task, native, goal):
    """Independent of the probe's choice, results, check reports and visit counts."""
    adapter = pure.verify(code)
    rows = [adapter.apply(x) for x in task["rows"]]
    exact(rows, projection(native), "input round trip")
    mode, costs = stock.optimizer(p, stock.CALIBRATION)
    need(mode and costs[mode][0] and costs[mode][1] == min(x[1] for x in costs.values() if x[0]),
         "wrong engine")
    for i in range(64):
        source, expected = stock.fixtures(task["seed"] + i, 3 + i % 23)
        decoded = [adapter.apply(encode(task["layout"], r)) for r in source]
        exact(decoded, projection(source), "blind data")
        exact(stock.workflow(p, decoded, mode)[0], expected, "blind output")
    actual, visits = stock.workflow(p, rows, mode)
    without, _ = stock.workflow(p, task["rows"], mode)
    exact(actual, goal, "consumer output")
    need(without != goal, "program was not needed")
    active = {**p, "source": code.decode("ascii")}
    old = {**stock.broken(), "source": ""}
    flat = [dict(id="legacy", node="waiting", owner="reviewer", rev=1,
                 classification="PERSONAL_DECISION", custodyState="WAITING")]
    original = [dict(case="legacy", visit="waiting", owner="reviewer", revision=1)]
    former, _ = stock.optimizer(old, [(flat, original)])
    need(former and stock.workflow(old, flat, former)[0] == original, "rollback incompatibility")
    previous = dict(compatible=seal(old), old=seal(original), members={k: seal(v) for k, v in old.items()})
    ev = dict(reads=visits, members={k: seal(v) for k, v in active.items()}, actual=seal(actual),
              mode=mode, source=sha(code), ablation=seal(without), digest=seal(active))
    return previous, ev


def probe_policy(run, name):
    return host.profile(run / name,
                        [host.HERE, host.HERE.parent / "unattended", run / "challenge", run / "releases"])


def ac_policy(run):
    return sha(host.ac_profile(run / "ac", os.environ).encode())


def actual_result(work, task, claim, result):
    path = work.parent.parent / ".local/share/chatgpt-local-controller/tasks/5102.log"
    need(task["log_path"] == str(path) and task["log_start"] == 0, "wrong writer stream")
    lines = [decode(line) for line in read_bytes(path).splitlines()]
    common = dict(sessionId=claim["session"], taskId=claim["claim"], turnId=claim["request"])
    need(len(lines) == 2 and type(lines[0].get("timestamp")) is int, "writer events")
    exact(lines, [dict(type="turn.started", timestamp=lines[0]["timestamp"], **common),
                  dict(type="result", response=seal(result), eventCount=2, **common)], "writer stream")
    return lines[0]["timestamp"]


def window(stamp, scale=1):
    need(type(stamp) is int and stamp > 0 and scale in (1, 1000, 1_000_000), "invalid clock")
    return (stamp * scale, (stamp + 1) * scale)


def controller_time(text):
    need(type(text) is str, "controller clock")
    try:
        date = datetime.fromisoformat(text)
    except ValueError as exc:
        raise Refused("unrecognized controller time") from exc
    need(date.tzinfo == timezone.utc and date.isoformat() == text, "noncanonical controller clock")
    delta = date - datetime(1970, 1, 1, tzinfo=timezone.utc)
    # Integer arithmetic preserves the entire microsecond; no float conversion.
    return window((delta.days * 86400 + delta.seconds) * 10**6 + delta.microseconds, 1000)


def ordered_windows(events):
    need(len(events) >= 2 and all(type(v) is int and v > 0 for e in events for v in e)
         and all(lo < hi for lo, hi in events)
         and all(a[1] <= b[0] for a, b in zip(events, events[1:], strict=False)),
         "overlapping, reversed or missing event windows")


def handover(first, second, engine, proof, started, attached, released, takeover):
    exact([first["code"], second["code"]], [-9, 0], "unexpected controller status")
    exact([started["controller"], attached["controller"], released["controller"],
           takeover["controller"], takeover["writer"], engine["writer"], engine["pid"]],
          [pid(first["pid"]), pid(second["pid"]), second["pid"], second["pid"],
           pid(first["writer"]), first["writer"], pid(first["engine"])], "wrong handover identity")
    need(digest_id(first["identity"]) and digest_id(takeover["nonce"]), "identity evidence")
    ordered([engine["time"], first["time"], proof["at"], takeover["time"],
             attached["time"], second["time"]])


def lifecycle(observed, baseline, discovered, start, turn_ms, final, engines, first, proof,
              takeover, attached, second):
    need(engines and start["started_at"] == final["started_at"]
         and start["running_at"] == final["running_at"], "not the same execution")
    # A raw millisecond denotes the entire half-open millisecond. Require
    # strict precedence for every instant consistent with each measurement.
    spans = [window(observed), window(baseline), window(discovered),
             controller_time(start["started_at"]), window(turn_ms, 1_000_000),
             controller_time(start["handshake_at"]), controller_time(start["running_at"]),
             window(engines[0][0]), window(first["time"]), window(proof["at"]),
             window(takeover["time"]), window(attached["time"]), window(engines[0][1])]
    for a, b in engines[1:]:
        spans.extend([window(a), window(b)])
    # The original controller refreshes the handshake while monitoring.
    spans.extend([controller_time(final["handshake_at"]), controller_time(final["finished_at"]),
                  window(second["time"])])
    ordered_windows(spans)


def independent_input(run, plan, fixture, worker, absent, measured, started):
    exact(absent, measured, "independent witness record")
    need(worker["parent"] == absent["witness"] == absent["session"] and absent["parent"] == 1
         and absent["origin"] == plan["origin"] and absent["plan"] == seal(plan)
         and plan["permission"] == "isolated-only" and plan["rootCount"] == 1
         and plan["maxGenerations"] == 4 and plan["images"] == plan["frozen"]["images"],
         "observer lineage")
    need(len({pid(x) for x in (worker["pid"], worker["parent"], plan["origin"])}) == 3,
         "non-independent actors")
    exact(worker["code"], 0, "supervisor exit")
    ordered([plan["created"], absent["at"], started])
    host.service_ports(fixture["ports"])
    exact(fixture["seed"], int(fixture["seed"]), "invalid trial seed")
    need(run.resolve() == run and run.is_relative_to(host.INPUT.parent), "outside lab")
