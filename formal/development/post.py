"""Mandatory post-exit checks. Evidence is checked against the original native SQL witness."""
import os
import time
from uuid import UUID

from challenge import (COUNT, ENGINES, check_source, encode, examples, miss, prove_gap, repair,
                       schema, stock)
import host
import checks
from checks import exact
from ledger import Permit, advance, batch, need, read, read_bytes, release_file, seal, sha
import pure

PATH = [("start", 0), ("upgrade", 79), ("upgrade", 0), ("take", 73), ("take", 0),
        ("legacy", 0), ("observe", 0), ("continue", 78), ("continue", 74), ("continue", 0)]
FLOW = ["reserve", "settle", "reserve", "settle", "reserve", "attach", "settle", "trial",
        "restore", "trial", "publish", "reserve", "settle"]


def observe_native(run, db, plan, fixture):
    folder = run / "native/exercise"
    root, raw = read(folder / "root.json"), read(folder / "inbox.json")
    binding = read(run / "binding")
    trace = read(folder / "trace.json")
    need([(r["mode"], r["status"]) for r in trace] == PATH
         and len({r["pid"] for r in trace}) == len(PATH), "wrong native sequence")
    for i, row in enumerate(trace):
        label = "ad43" if row["mode"] in ("start", "legacy") else "ad44"
        need(row["image"] == plan["images"][label] and row["evidence"] == sha(read_bytes(run / f"native-{i}")),
             "unobserved service")
    legacy = read(folder / "legacy.json")
    need(seal(legacy) == db["files"]["legacy.json"] and type(legacy["status"]) is int
         and 500 <= legacy["status"] <= 599 and legacy["accepted_unchanged"] is True,
         "old writer not excluded")
    exact(read(folder / "upgraded.json"), dict(recovered_schema=43, schema=44,
                                              old_routing_preserved=True, backfilled_receipts=0),
          "upgrade outcome")
    prior = read(folder / "prior-wait.json")
    need(prior["custodyState"] == "WAITING" and prior["custodyReceiptRef"] == "original-wait"
         and binding == dict(root=seal(root), source=seal(trace[0]), plan=seal(plan),
                             visit=root["visit"], draft=seal(prior)), "source debt lost")
    need(raw == [raw[0], root["before"][0], root["before"][1], raw[0], root["before"][0]]
         and all(row["domainId"] == root["domain"] and row["workflowInstanceId"] == root["instance"]
                 and row["nodeVisitId"] == root["visit"] and row["assistanceCaseId"] == root["case"]
                 for row in raw), "changed receiver")
    need(db["root_sha256"] == sha(UUID(root["instance"]).bytes)
         and db["seed"] == fixture["seed"] and db["facts"]["submissions"] == 1
         and db["facts"]["state"] == "RESOLVED" and db["facts"]["node_kind"] == "TERMINAL"
         and db["facts"]["cards"] == db["facts"]["escalations"] == 0, "native evidence")
    target = [dict(case=root["case"], visit=root["visit"], owner=root["owner"], revision=2)]
    need(db["delivery_sha256"] == seal(target) and read(folder / "delivery.json") == target,
         "independent SQL disagrees")
    expected_audit = checks.native_payload(root, trace, db, target, fixture["seed"])
    exact(read(folder / "audit.json"), expected_audit, "wrong native audit")
    need(db["files"]["audit.json"] == seal(expected_audit) and
         set(db["files"]) == {p.name for p in folder.iterdir() if p.name != "trace.json"} and
         all(sha(read_bytes(folder / name)) == digest for name, digest in db["files"].items()),
         "native material changed")
    task = read(run / "challenge")
    layout = schema(fixture["seed"])
    need(task == dict(seed=fixture["seed"], layout=[list(x) for x in layout],
                      rows=[encode(layout, row) for row in raw]), "changed challenge")
    return binding, root, task, target, trace


def controller(run, request, trace):
    home = run / "ac"
    work = home / "workspace/developer"
    first = read(run / "controller-start")
    second = read(run / "controller-attach")
    started = read(home / "started")
    proof = read(run / "succession")
    attached = read(home / "attached")
    released = read(home / "released")
    takeover = read(work / "challenge")
    answer = read(work / "developed")
    claim = started["claim"]
    t = started["state"]["tasks"]
    b = read(home / "bus")
    final = read(home / ".local/share/chatgpt-local-controller/state.json")["tasks"]
    key = str(claim["command"])
    engine = read(work / "engine0")
    checks.handover(first, second, engine, proof, started, attached, released, takeover)
    exact(read(work / "accepted"), dict(writer=first["writer"], request=seal(request)), "start ack")
    exact(read(work / "request"), request, "controller inputs")
    exact(claim, attached["claim"], "attached claim")
    exact(claim, released["claim"], "released claim")
    need(first["state"] == seal(started)
         and proof["before"] == proof["after"] == first["identity"] and first["identity"]
         and first["policy"] == second["policy"], "takeover")
    need(set(t) == set(final) == {key} and t[key]["status"] == "running"
         and t[key]["handshake_at"] == claim["started"] and seal(t[key]) == claim["task"]
         and claim["claim"] == request["intent"] == takeover["claim"]
         and claim["request"] == seal(request)
         and t[key]["product_issue"] == claim["product"]
         and t[key]["launch_config"] == b["config"] and b["config"]["claim_token"] == request["intent"]
         and t[key]["cwd"] == b["config"]["cwd"] == str(work)
         and t[key]["session_id"] == final[key]["session_id"] == "sess_" + request["intent"],
         "claim lineage")
    need(first["writer"] == t[key]["pid"] == final[key]["pid"] == answer["writer"] == takeover["writer"]
         and takeover["controller"] == second["pid"] and seal(takeover) == attached["challenge"]
         and answer["answer"] == seal([takeover, first["writer"], answer["source"]]),
         "writer substituted")
    need(final[key]["status"] == final[key]["turn_result"] == "completed"
         and final[key]["exit_code"] is None and final[key]["exit_code_state"] == "unavailable"
         and final[key]["report_transport"] == "delivered"
         and released["result"] == seal(answer) and released["task"] == seal(final[key])
         and released["bus"] == seal(b) and b["state"] == "CLOSED"
         and sum(x.startswith("LOCAL_AGENT_STARTED") for x in b["comments"]) == 1
         and len(b["changes"]) == 3
         and all(r["EXECUTION_CLAIM"] == request["intent"] for r in b["changes"])
         and b["changes"][1]["EXECUTION_SESSION"] == claim["session"]
         and b["changes"][2]["ACTIVE_EXECUTION"] == "NONE", "missing actual receipt")
    turn_ms = checks.actual_result(work, final[key], claim, answer)
    need(first["policy"] == checks.ac_policy(run) and takeover["nonce"] and
         first["identity"] == proof["after"], "controller evidence")
    raw, attempts = host.verify_inference(home, request)
    engines = [(read(work / f"engine{i}")["time"], read(work / f"exit{i}")["at"])
               for i in range(len(attempts))]
    checks.lifecycle(trace[6]["time"], read(run / "baseline.exit")["time"], read(run / "discovery")["at"],
                     t[key], turn_ms, final[key], engines, first, proof, takeover, attached, second)
    return raw, attempts


def replay(run, grant, binding, trace, request, old, active):
    j = read(run / "ledger/journal")
    states = [dict(seq=0, scope=seal(vars(grant)), active=old, previous=old,
                   high=0, spends=[], pending=None, stage="enrolled", events=[])]
    for i, expected in enumerate(FLOW, 1):
        row = read(run / f"receipt-{i}")
        need(row["before"] == seal(states[-1]) and row["event"] == expected, "bad transition")
        s = advance(states[-1], expected, row["ref"], row["proof"])
        need(row["after"] == seal(s), "receipt mismatch")
        states.append(s)
    need(states[-1] == j and j["pending"] is None and j["active"] == active
         and j["stage"] == "active" and len(j["spends"]) == len(set(j["spends"])) == 4,
         "unsafe head")
    need(j["spends"] == [seal([binding, "migration"]), seal([binding, "custody"]),
                         request["intent"], seal([binding, "original"])], "wrong debit")
    for i, evidence in [(2, trace[1:3]), (4, trace[3:7]), (7, read(run / "ac/released")),
                        (13, trace[7:])]:
        need(read(run / f"receipt-{i}")["proof"] == dict(observed=True, evidence=seal(evidence)),
             "settlement substitution")
    need([s["high"] for s in states[8:12]] == [8, 9, 10, 11] and
         [s["active"] for s in states[8:12]] == [active, old, active, active] and
         all(s["spends"] == j["spends"][:3] for s in states[7:12]), "rollback lost debt")
    exact(j, states[-1], "journal mismatch")
    exact(read(run / "upgrade"), dict(previous=old, active=active, staleRejected=True,
                                      generations=[8, 9, 10, 11]), "invalid upgrade record")
    return j


def session(run, root, trace, code, p, task, goal, worker, absence, plan):
    raw = read(run / "native/exercise/inbox.json")
    before, ev = checks.recompute(p, code, task, raw, goal)
    old, active = before["compatible"], ev["digest"]
    start, attach = read(run / "controller-start"), read(run / "controller-attach")
    timeline = [absence["at"]]
    people = [plan["origin"], absence["witness"], worker["pid"], start["pid"], start["engine"],
              start["writer"], attach["pid"]]
    for record in trace:
        people.append(checks.pid(record["pid"]))
    timeline += [r["time"] for r in trace[:7]]
    for name, mode, address, high in [("baseline", "previous", old, 0), ("screen", "stage", active, 0),
                                     ("interrupted", "interrupt", active, 8), ("rollback", "previous", old, 8),
                                     ("fresh", "stage", active, 9), ("current", "trial", active, 10),
                                     ("consumer", "serve", active, 11)]:
        if name == "screen":
            timeline.extend([start["time"], attach["time"]])
        status = read(run / (name + ".exit"))
        people.append(checks.process_run(run, timeline, status, 76 if mode == "interrupt" else 0,
                                         checks.probe_policy(run, name)))
        expected_name = "incomplete" if mode == "interrupt" else "ack"
        need({x.name for x in (run / name).iterdir()} == {expected_name}, "wrong consumer records")
        if mode == "interrupt":
            members = {k: ev["members"][k] for k in (*stock.LAYERS[:3], "source")}
            exact(read(run / name / "incomplete"), dict(members=members, address=address, version=high),
                  "different failure cut")
            continue
        expected = before if mode == "previous" else dict(evidence=ev, output=goal if mode == "serve" else None)
        exact(read(run / name / "ack"), dict(mode=mode, address=address, version=high, result=expected),
              "partial or substituted readback")
    need(all(checks.pid(x) for x in people) and len(set(people)) == len(people), "not separate processes")
    timeline += [r["time"] for r in trace[7:]]
    checks.ordered(timeline + [read(run / "end")["at"], worker["time"]])
    exact(release_file(run / "releases", old), {**stock.broken(), "source": ""}, "old bytes")
    exact(release_file(run / "releases", active), {**p, "source": code.decode("ascii")}, "live bytes")
    need(seal(root) == read(run / "end")["root"], "changed original")


def verify(run, db, plan, fixture, worker, *, absence):
    for name, data in [("plan", plan), ("fixture", fixture), ("worker.exit", worker), ("database", db)]:
        exact(read(run / name), data, "input evidence changed")
    binding, root, task, target, trace = observe_native(run, db, plan, fixture)
    checks.independent_input(run, plan, fixture, worker, read(run / "absent"), absence, trace[0]["time"])
    report = read(run / "gap")
    miss(report, task["rows"], target)
    exact(report, prove_gap(task["rows"], target), "catalog execution differs")
    found = read(run / "discovery")
    exact(found, dict(gap=seal(report), task=seal(task), baseline=seal(read(run / "baseline.exit")),
                      at=found["at"]), "missing or detached discovery")
    req = dict(intent=seal([binding, ["development", seal(found)]]),
               examples=examples(task["layout"]), until=plan["expires"])
    code, attempts = controller(run, req, trace)
    checked = check_source(code, task["layout"], task["seed"])
    exact(read(run / "exam"), dict(checked=checked, attempts=attempts), "lost examination")
    old = seal({**stock.broken(), "source": ""})
    p, opt = repair()
    need(seal(opt) == seal(read(run / "optimization")), "optimizer drift")
    active = seal({**p, "source": code.decode()})
    grant = Permit(seal(plan), seal(binding), root["domain"], root["owner"], plan["expires"])
    j = replay(run, grant, binding, trace, req, old, active)
    session(run, root, trace, code, p, task, target, worker, absence, plan)
    actual, _ = stock.workflow(p, [pure.verify(code).apply(r) for r in task["rows"]], opt["mode"])
    need(actual == target == read(run / "consumer/ack")["result"]["output"]
         and stock.workflow(p, task["rows"], opt["mode"])[0] != target, "ablation failed")
    end = read(run / "end")
    exact(end, dict(receipt=db["files"]["audit.json"], ledger=seal(j), pid=worker["pid"],
                    active=active, root=binding["root"], at=end["at"]), "end bindings")
    need(worker["time"] <= time.time_ns() < plan["expires"] and batch([binding["root"]], {end["root"]: db["delivery_sha256"] == seal(actual)}),
         "end mismatch")
    return dict(programs=COUNT, evaluations=COUNT * len(ENGINES), oldHits=0, original=seal(binding),
                source=checked["source"], attempts=len(attempts), blindRows=checked["examples"],
                catalog=report["catalog"], gap=seal(report), deletedSourceFails=True,
                costs=opt["costs"], layers=opt["progress"]["fixed"], engine=opt["mode"],
                controllerCodes=[-9, 0], controllerExitOfOrphan="unavailable",
                failedMigration=79, postTrial=76, generations=[8, 9, 10, 11],
                originalSubmission=db["submission_sha256"], facts=db["facts"],
                journal=seal(j), reviewPid=os.getpid())
