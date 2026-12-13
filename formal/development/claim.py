"""Private command transport for the original development controller."""
import json
import os
from pathlib import Path
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from ledger import need, read, seal, store  # noqa: E402
from prepare import INPUT  # noqa: E402

sys.path.insert(0, str(INPUT / "controller"))
import controller as ac  # noqa: E402
import product_linkage as link  # noqa: E402

HOME = Path.home()
WORK = HOME / "workspace" / "developer"
STATE = HOME / "bus"
PRODUCT, COMMAND = 4073, 5102  # local addresses, never passed to a remote transport


def create(request):
    claim = request["intent"]
    body = ("## Lifecycle\n\n```text\nSOURCE = local-authoritative\n"
            f"QUEUE_STATE = CLAIMED\nACTIVE_EXECUTION = CLAIM_PENDING:{claim}\n"
            f"EXECUTION_CLAIM = {claim}\nPROD_AUTH = NONE\nACCEPTANCE_MODE = TEST_IDENTITY\n```\n")
    cfg = dict(engine="zcode", action="start", mode="build", cwd=str(WORK),
               product_issue=f"{link.PRODUCT_REPO}#{PRODUCT}", claim_token=claim, prompt=seal(request))
    store(STATE, dict(body=body, comments=[], labels=["agent:queued"], state="OPEN",
                      changes=[], config=cfg))


def view(args):
    need(args[:2] == ["issue", "view"], "unexpected bus operation")
    i, repo = int(args[2]), args[4]
    b = read(STATE)
    if (i, repo) == (PRODUCT, link.PRODUCT_REPO):
        return dict(number=i, state="OPEN", title="Development", body=b["body"])
    need((i, repo) == (COMMAND, link.COMMAND_REPO), "foreign command")
    return dict(number=i, state=b["state"], labels=[dict(name=x) for x in b["labels"]])


def edit(issue, body, repo):
    need((issue, repo) == (PRODUCT, link.PRODUCT_REPO), "foreign product edit")
    b = read(STATE)
    b["body"] = body
    b["changes"].append(link.parse_lifecycle(body))
    store(STATE, b, replace=True)
    return True


def post(issue, message=None, *, add=(), remove=(), close=False):
    need(issue == COMMAND, "bus binding")
    b = read(STATE)
    if message:
        b["comments"].append(message)
    b["labels"] = sorted((set(b["labels"]) - set(remove)) | set(add))
    if close:
        b["state"] = "CLOSED"
    store(STATE, b, replace=True)


def projection(issue):
    need(issue == COMMAND, "projection")
    b = read(STATE)
    return b["state"], b["labels"], any(c.startswith("LOCAL_AGENT_RESULT") for c in b["comments"])


def private_interfaces():
    # Transport and CLI executable only. Admission, task state, recovery,
    # subprocess launch, receipt handling and product transitions are original.
    ac.NODE = sys.executable
    ac.ZCODE = str(HERE / "developer.py")
    ac._gh_issue_exists = lambda repo, n: "exists" if (repo, n) == (link.PRODUCT_REPO, PRODUCT) else "missing"
    ac.comment = post
    ac.set_labels = post
    ac.close_issue = lambda n: post(n, close=True)
    ac.issue_projection_full = projection
    link._gh_json, link._gh_edit_body = view, edit


def read_claim(request):
    state = ac.load_state()
    need(set(state["tasks"]) == {str(COMMAND)}, "missing or duplicate claim")
    t = state["tasks"][str(COMMAND)]
    b = read(STATE)
    live = link.parse_lifecycle(b["body"])
    need(t["issue"] == COMMAND and t["product_issue"] == PRODUCT and
         t["launch_config"] == b["config"] and t["launch_config"]["claim_token"] == request["intent"]
         and t["launch_config"]["prompt"] == seal(request) and t["cwd"] == str(WORK)
         and t["status"] == "running" and t.get("handshake_at")
         and t["session_id"] == "sess_" + request["intent"] and t["pid"] == t["pgid"]
         and live["EXECUTION_CLAIM"] == request["intent"] and live["QUEUE_STATE"] == "RUNNING"
         and live["ACTIVE_EXECUTION"] == link.execution_ref(COMMAND)
         and live["EXECUTION_SESSION"] == t["session_id"]
         and any(x.startswith("LOCAL_AGENT_STARTED") for x in b["comments"]), "unconfirmed start")
    return dict(pid=t["pid"], identity=t.get("process_identity"), session=t["session_id"],
                command=COMMAND, product=PRODUCT, request=seal(request), claim=request["intent"],
                started=t["handshake_at"], task=seal(t), bus=seal(b))


def start(request):
    create(request)
    state = ac.load_state()
    need(not state["tasks"], "dirty writer")
    ac.handle_issue(dict(number=COMMAND, body=json.dumps(read(STATE)["config"])), state)
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        ac.monitor(state)
        task = state["tasks"].get(str(COMMAND), {})
        if task.get("status") == "running":
            break
        need(task.get("status") == "starting", "launch failed")
        time.sleep(.05)
    claim = read_claim(request)
    need(ac.group_alive(task), "no actual developer")
    store(HOME / "started", dict(controller=os.getpid(), claim=claim, state=ac.load_state()))
    store(WORK / "accepted", dict(writer=claim["pid"], request=seal(request)))
    # External fault injector kills this controller while the local engine is live.
    while time.monotonic() < deadline:
        time.sleep(.05)
    raise TimeoutError("development interruption did not occur")


def attach(request):
    claim = read_claim(request)
    before = read(HOME / "started")
    need(before["claim"] == claim and not ac.children and before["controller"] != os.getpid(),
         "recovery identity")
    state = ac.load_state()
    task = state["tasks"][str(COMMAND)]
    need(state == before["state"] and ac.group_alive(task) and
         os.getpgid(claim["pid"]) == claim["pid"], "writer unavailable")
    if claim["identity"]:
        need(ac.process_identity(claim["pid"]) == claim["identity"], "changed identity")
    # A missing process clock inside the sandbox cannot justify a restart.
    # The outside witness also matches the process group and observed start.
    challenge = dict(controller=os.getpid(), writer=claim["pid"], claim=claim["claim"],
                     nonce=os.urandom(32).hex(), time=time.time_ns())
    store(WORK / "challenge", challenge)
    store(HOME / "attached", dict(controller=os.getpid(), claim=claim, time=time.time_ns(),
                                   challenge=seal(challenge)))
    deadline = time.monotonic() + 380
    while time.monotonic() < deadline:
        ac.monitor(state)
        if task.get("status") not in ac.ACTIVE_STATUSES:
            break
        time.sleep(.1)
    t = ac.load_state()["tasks"][str(COMMAND)]
    need(not ac.group_alive(t) and t["status"] == t["turn_result"] == "completed"
         and t["report_transport"] == "delivered" and t["exit_code_state"] == "unavailable"
         and t["session_id"] == claim["session"] and t["pid"] == claim["pid"]
         and not ac.children, "no original result")
    result = read(WORK / "developed")
    need(result["answer"] == seal([challenge, claim["pid"], result["source"]]), "no writer evidence")
    messages = list(ac.log_records(t["log_path"], t["log_start"]))
    need(any(x.get("response") == seal(result) and x.get("sessionId") == t["session_id"]
             for x in messages), "wrong result stream")
    b = read(STATE)
    live = link.parse_lifecycle(b["body"])
    need(live["ACTIVE_EXECUTION"] == "NONE" and live["QUEUE_STATE"] == "READY"
         and live["LAST_COMMAND"] == link.execution_ref(COMMAND) + " COMPLETED"
         and live["EXECUTION_CLAIM"] == request["intent"] and projection(COMMAND)[2],
         "unconfirmed release")
    store(HOME / "released", dict(task=seal(t), result=seal(result), bus=seal(b),
                                  claim=claim, controller=os.getpid()))


def main():
    os.umask(0o077)
    private_interfaces()
    request = read(WORK / "request")
    with ac.controller_lock():
        need(time.time_ns() < request["until"], "grant expired")
        {"start": start, "attach": attach}[sys.argv[1]](request)


if __name__ == "__main__":
    main()
