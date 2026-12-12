"""Offline host with actual Git refs and independent read, write and test-control sockets.

The only mutation point is the serial host loop. Compare, intent ownership,
effect creation and permanent fencing use that same serialization domain.
No network transport, credentials or real GitHub action.
"""
import copy
import datetime
import hashlib
import json
import os
from pathlib import Path
import selectors
import socket
import subprocess
import sys
import time
import uuid


ROOT = Path.cwd()
SCHEMA = "m5-conditional-delivery-v1"
REPOS = ["mayf3/mayf3-hybrid-workbench", "mayf3/it-ops-control-plane"]
UID = os.getuid()
HOST = {}
PLAN = ""
os.umask(0o077)


def encode(obj):
    return json.dumps(obj, separators=(",", ":"), sort_keys=True).encode("ascii")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def store(filename, obj):
    pending = ROOT / (filename + ".pending")
    with pending.open("wb") as fh:
        fh.write(encode(obj))
        fh.flush()
        os.fsync(fh.fileno())
    pending.replace(ROOT / filename)


def git(key, *args, data=b""):
    return subprocess.run([str((ROOT / "tools/git").resolve()), "-C", str(ROOT / key), *args], input=data,
                          capture_output=True, check=True, timeout=5).stdout


def commit(key, content, message, parent=None):
    blob = git(key, "hash-object", "-w", "--stdin", data=content).decode().strip()
    tree = git(key, "mktree", data=f"100644 blob {blob}\tdelivery.json\n".encode()).decode().strip()
    args = ["commit-tree", tree, "-m", message]
    if parent:
        args += ["-p", parent]
    return git(key, *args).decode().strip()


def init_repo(key, index, args):
    repo = REPOS[index]
    db = ROOT / key
    db.mkdir()
    git(key, "init", "--bare", "--quiet", "--initial-branch=main")
    base = commit(key, b"{}\n", "base-" + key)
    content = encode(dict(domainId=args["domain_id"], owner=args["owner"], kind=key)) + b"\n"
    head = commit(key, content, "candidate", base)
    merged = commit(key, content, "squash", base)
    other = commit(key, b"null\n", "unrelated")
    (ROOT / ("other" + key)).write_text(other)
    git(key, "update-ref", "refs/heads/main", base)
    git(key, "update-ref", "refs/heads/repair", head)
    patch = git(key, "diff", "--no-ext-diff", "--no-textconv", "--no-renames", "--full-index",
                "--binary", base, head, "--")
    artifact = b"built:" + content
    (ROOT / "artifacts" / sha(artifact)).write_bytes(artifact)
    checks = [dict(context="ci", app_id=1), dict(context="review", app_id=2)]
    pr = [6, 2][index]
    member = dict(repo=repo, repo_id=101 + index, pr=pr, source_repo=repo,
                  head_ref="refs/heads/repair", required_base=base, candidate_head=head,
                  artifact_id="build-" + key, artifact_digest=sha(artifact),
                  policy_revision=1, required=checks, mode="modern", **args)
    proof = dict(provider_policy=checks, protection_complete=True, policy_digest=sha(encode(checks)),
                 checks_complete=True, runs=[dict(check=c, run_id=i + 1, repo_id=101 + index,
                     head=head, current=True, conclusion="SUCCESS") for i, c in enumerate(checks)],
                 builder="isolated-builder", build_id=1, artifact_id="build-" + key,
                 tested_digest=sha(artifact), tested_head=head, tested_repo_id=101 + index,
                 review_head=head, author="writer", reviewer="auditor", approved=True,
                 approval_digest=sha(head.encode()), executor="merge-host", execution_approved=True,
                 atomic_full_anchor=True, revocation_barrier=True, queue_barrier=True, single_writer=True,
                 process_baseline_digest=sha(b"proc"), observed_process_digest=sha(b"proc"),
                 business_isolated=True, authorized_domain=args["domain_id"], authorized_owner=args["owner"],
                 referenced_domains=[args["domain_id"]], referenced_owners=[args["owner"]],
                 diff_complete=True, diff_digest=sha(patch), changed_paths=["delivery.json"], delivery_only=True)
    now = int(time.time())
    target = dict(member=member, epoch=1, issued_at=now - 2,
                  expires_at=now + 3600, proof_digest=sha(encode(proof)))
    view = dict(url=f"https://github.com/{repo}/pull/{pr}", number=pr, state="OPEN",
                base="main", base_oid=base, head=head, source=repo, branch="repair",
                draft=False, mergeable="MERGEABLE", status="CLEAN", author="writer")
    store("pr" + key, view)
    return dict(snapshot=dict(target=target, proof=proof), control="confirmed", view=view,
                merge_oid=merged, other_oid=other, effects=0, sends=0, intent=None,
                fenced=None, queued=None, event=None)


def snapshot(key):
    state = HOST[key]
    result = copy.deepcopy(state["snapshot"])
    mode = state["control"]
    t, p = result["target"], result["proof"]
    if mode == "nonAncestor":
        t["member"]["required_base"] = state["other_oid"]
    elif mode in ("stale", "aba"):
        t["epoch"] += 1
    elif mode == "expired":
        t["expires_at"] = int(time.time())
    elif mode == "unsupported":
        p["atomic_full_anchor"] = False
    elif mode == "staleTests":
        p["tested_head"] = state["other_oid"]
    elif mode in ("missingCheck", "selfReportedChecks"):
        p["runs"].pop()
    elif mode == "digestMismatch":
        p["tested_digest"] = sha(b"wrong test artifact")
    elif mode == "wrongProvider":
        p["runs"][0]["check"]["app_id"] = 999
    elif mode in ("requiredSkipped", "failedGate"):
        p["runs"][0]["conclusion"] = "SKIPPED" if mode == "requiredSkipped" else "FAILURE"
    elif mode in ("unrelatedSuccess", "unrelatedSkipped"):
        p["runs"][0]["check"] = dict(context="unrelated", app_id=1)
        p["runs"][0]["conclusion"] = "SUCCESS" if mode == "unrelatedSuccess" else "SKIPPED"
    elif mode == "forbidden":
        p["changed_paths"].append(".github/workflows/bypass.yml")
    elif mode == "selfReview":
        p["reviewer"] = p["author"]
    elif mode == "badProcess":
        p["observed_process_digest"] = sha(b"unexpected baseline")
    t["proof_digest"] = sha(encode(p))
    return result


def view(key):
    state = HOST[key]
    row = copy.deepcopy(state["view"])
    mode = state["control"]
    if mode in ("prMoved", "headChanged"):
        row["head"] = state["other_oid"]
    if mode == "baseChanged":
        row["base_oid"] = state["other_oid"]
    if mode == "missing_oid":
        row["oid"] = None
    if mode == "wrong_oid":
        row["oid"] = state["other_oid"]
    return row


def viable(key, target):
    state = HOST[key]
    snap = snapshot(key)
    member = target["member"]
    if state["control"] in ("remoteMoved", "missingRef", "stale", "aba", "revoked", "policyChanged",
                             "unsupported", "expired", "rotated", "fenced"):
        return False
    return (target == snap["target"] == state["snapshot"]["target"]
            and state["fenced"] is None and not state["event"]
            and target["issued_at"] <= time.time() < target["expires_at"]
            and view(key) == state["view"] and view(key)["state"] == "OPEN"
            and git(key, "rev-parse", "refs/heads/main").decode().strip() == member["required_base"]
            and git(key, "rev-parse", "refs/heads/repair").decode().strip() == member["candidate_head"])


def complete(key):
    state = HOST[key]
    if not state["intent"] or state["effects"] or not viable(key, state["intent"]["target"]):
        return False
    target = state["intent"]["target"]
    event = dict(state="MERGED", oid=state["merge_oid"],
                 merged_at=datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
                 executor="merge-host", execution_epoch=target["epoch"])
    # Compare both live refs and install the effect and its original-intent
    # fact in one Git ref transaction. A stale or replayed attempt cannot
    # publish main without its proof, even if its caller loses the reply.
    fact = encode(dict(intent=state["intent"], event=event))
    blob = git(key, "hash-object", "-w", "--stdin", data=fact).decode().strip()
    member = target["member"]
    change = (f"verify refs/heads/repair {member['candidate_head']}\n"
              f"update refs/heads/main {event['oid']} {member['required_base']}\n"
              f"create refs/m5-effects/{state['intent']['intent_id']} {blob}\n")
    git(key, "update-ref", "--stdin", data=change.encode("ascii"))
    state["event"] = event
    state["effects"] += 1
    state["queued"] = None
    state["view"].update({k:v for k,v in event.items() if k != "execution_epoch"})
    store("pr" + key, view(key))
    store("effect" + key, dict(intent=state["intent"], event=event))
    return True


def eligible_first():
    a = HOST["A"]
    if not a["intent"] or a["fenced"] or a["control"] in (
            "missing_oid", "wrong_oid", "unknown", "wrong_intent", "lost_ack", "unreachable"):
        return False
    if a["event"]:
        return (view("A")["oid"] == a["event"]["oid"]
                and view("A")["state"] == "MERGED" and a["effects"] == 1)
    return bool(a["queued"] and a["control"] != "late_unproven"
                and viable("A", a["intent"]["target"]))


def operation(op, body):
    member = body if op == "Snapshot" else body["target"]["member"]
    key = "AB"[REPOS.index(member["repo"])]
    state = HOST[key]
    mode = state["control"]
    if op == "Snapshot":
        return snapshot(key)
    assert PLAN and body["plan_digest"] == PLAN and body["target"] == state["snapshot"]["target"]
    if state["intent"] and state["intent"] != body:
        raise ValueError("wrong intent")
    if op == "CompareAndMerge":
        state["sends"] += 1
        allowed = bool(not state["intent"] and viable(key, body["target"])
                       and (key == "A" or eligible_first()))
        if allowed:
            state["intent"] = body
            state["queued"] = str(uuid.uuid4())
            store("intent" + key, body)
            if mode not in ("queued", "late", "late_unproven", "unknown", "absent", "openNoOid"):
                complete(key)
            if mode in ("lost_ack", "late_unproven", "unknown"):
                return None
        return dict(intent=body, accepted=allowed)
    if op == "FenceAndRead" and not state["event"]:
        state["intent"] = body
        state["queued"] = None
        state["fenced"] = state["fenced"] or str(uuid.uuid4())
        store("fence" + key, dict(intent=body, fence_id=state["fenced"]))
    response = dict(state="UNKNOWN")
    if state["fenced"]:
        response = dict(state="FENCED_ABSENT", fence_id=state["fenced"], permanent=True, effects=0)
    elif mode not in ("lost_ack", "late_unproven", "unknown", "absent", "openNoOid"):
        if state["event"]:
            fact = json.loads(git(key, "cat-file", "blob", "refs/m5-effects/" + body["intent_id"]))
            assert fact["intent"] == body and fact["event"] == state["event"]
            response = fact["event"]
        elif state["queued"]:
            response = dict(state="QUEUED", queue_id=state["queued"])
    result = dict(intent=copy.deepcopy(body), report=response)
    if mode == "wrong_intent":
        result["intent"]["intent_id"] = str(uuid.uuid4())
    return result


def admin(cmd):
    global HOST, PLAN
    action = cmd["action"]
    if action == "init":
        assert not HOST
        HOST = {key:init_repo(key, i, cmd["args"]) for i,key in enumerate("AB")}
        return [HOST[k]["snapshot"]["target"]["member"] for k in "AB"]
    if action == "targets":
        return [HOST[k]["snapshot"]["target"] for k in "AB"]
    if action == "plan":
        assert not PLAN or PLAN == cmd["digest"]
        PLAN = sha(encode([HOST[k]["snapshot"]["target"] for k in "AB"]))
        assert PLAN == cmd["digest"]
        return True
    key = cmd["repo"]
    state = HOST[key]
    if action == "stats":
        return [state["sends"], state["effects"]]
    if action == "complete":
        return complete(key)
    if action == "control":
        mode = cmd["mode"]
        state["control"] = mode
        m = state["snapshot"]["target"]["member"]
        if mode == "missingRef":
            git(key, "update-ref", "-d", "refs/heads/repair")
        else:
            head = state["other_oid"] if mode == "remoteMoved" else m["candidate_head"]
            git(key, "update-ref", "refs/heads/repair", head)
        main = state["merge_oid"] if state["effects"] else m["required_base"]
        if mode == "unreachable":
            main = state["other_oid"]
        git(key, "update-ref", "refs/heads/main", main)
        store("pr" + key, view(key))
        return True
    raise ValueError("unknown control")


def serve():
    os.environ.update(GIT_AUTHOR_NAME="fixture", GIT_AUTHOR_EMAIL="fixture@example.invalid",
                      GIT_COMMITTER_NAME="fixture", GIT_COMMITTER_EMAIL="fixture@example.invalid",
                      GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null", HOME=str(ROOT))
    assert ROOT.is_absolute() and ROOT.stat().st_uid == UID and not ROOT.stat().st_mode & 0o077
    (ROOT / "artifacts").mkdir()
    selector = selectors.DefaultSelector()
    for role in ["reader", "writer", "control"]:
        stream = socket.socket(socket.AF_UNIX)
        stream.bind(str(ROOT / role))
        stream.listen(16)
        selector.register(stream, selectors.EVENT_READ, role)
    repos = [dict(repo=repo, repo_id=101+i, source_repo=repo, base_remote=str(ROOT / k),
                  source_remote=str(ROOT / k), authority=str(ROOT / k),
                  builder="isolated-builder", executor="merge-host")
             for i, (k,repo) in enumerate(zip("AB", REPOS))]
    store("config.json", dict(schema=SCHEMA, reader=dict(socket=str(ROOT / "reader"),uid=UID),
              writer=dict(socket=str(ROOT / "writer"),uid=UID), tools=str(ROOT / "tools"),
              private_dir=str(ROOT), python=sys.executable, adg=str(Path(sys.argv[1]) / "tools/validate_anchored_delivery.py"),
              adg_revision="ad0f3ab658755496fb425c1f0878ad15a693e5a5", repositories=repos))
    while True:
        for key, _ in selector.select():
            client, _ = key.fileobj.accept()
            with client:
                client.settimeout(3)
                try:
                    raw = client.makefile("rb").read(262145)
                    assert len(raw) <= 262144
                    req = json.loads(raw)
                    if key.data == "control":
                        client.sendall(encode(admin(req)))
                        continue
                    assert req["schema"] == SCHEMA and set(req)=={"schema","operation","request_id","body"}
                    op = req["operation"]
                    assert op in (("Snapshot","ReadEffect") if key.data=="reader" else ("CompareAndMerge","FenceAndRead"))
                    reply = operation(op,req["body"])
                    if reply is not None:
                        client.sendall(encode(dict(req,body=reply)))
                except (ValueError,AssertionError,KeyError,OSError,subprocess.SubprocessError) as error:
                    if key.data == "control":
                        print(type(error).__name__, getattr(error, "stderr", b"")[:480], file=sys.stderr)
                        raise
                    # A malformed request or unavailable authority supplies no proof.
                    continue


if __name__ == "__main__":
    serve()
