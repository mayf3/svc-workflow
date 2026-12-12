"""Offline host with actual Git refs and independent read, write and test-control sockets.

The only mutation point is the serial host loop. Compare, intent ownership,
effect creation and permanent fencing use that same serialization domain.
No network transport, credentials or real GitHub action.
"""
import copy
from contextlib import contextmanager
import datetime
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import select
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
KEYS = {role: os.urandom(32) for role in ("reader","writer")}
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


def commit(key, content, message, parent=None, filename="delivery.json"):
    blob = git(key, "hash-object", "-w", "--stdin", data=content).decode().strip()
    tree = git(key, "mktree", data=f"100644 blob {blob}\t{filename}\n".encode()).decode().strip()
    args = ["commit-tree", tree, "-m", message]
    if parent:
        args += ["-p", parent]
    return git(key, *args).decode().strip()


def init_repo(key, index, args, profile):
    repo = REPOS[index]
    db = ROOT / key
    db.mkdir()
    git(key, "init", "--bare", "--quiet", "--initial-branch=main")
    filename = "delivery.json"
    original = b"{}\n"
    record = dict(domainId=args["domain_id"], owner=args["owner"], kind=key)
    content = encode(record) + b"\n"
    if key == "A" and profile != "default":
        original = json.dumps(record, indent=2).encode() + b"\n"
        record["kind"] += "-update"
        if profile == "deleted":
            del record["domainId"]
            del record["owner"]
        elif profile == "foreign":
            record["owner"] = str(uuid.uuid4())
        elif profile == "rules":
            record["rules"] = {"review": False}
        elif profile == "context":
            record["references"] = {"domainId": str(uuid.uuid4())}
        elif profile == "governance":
            filename = "CODEOWNERS"
        elif profile == "unexpected":
            record["kind"] = "policy"
        else:
            assert profile in ("unchanged", "duplicate")
        text = json.dumps(record, indent=2)
        if profile == "foreign":
            text = text.replace('"owner": ', '"owner":\n    ')
        if profile == "duplicate":
            text = text.replace('  "kind":', f'  "owner": "{args["owner"]}",\n  "kind":')
        content = text.encode() + b"\n"
    base = commit(key, original, "base-" + key, filename=filename)
    head = commit(key, content, "candidate", base, filename)
    merged = commit(key, content, "squash", base, filename)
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
                 diff_complete=True, diff_digest=sha(patch), changed_paths=[filename], delivery_only=True)
    now = int(time.time())
    target = dict(member=member, epoch=1, issued_at=now - 2,
                  expires_at=now + 60, proof_digest=sha(encode(proof)))
    view = dict(url=f"https://github.com/{repo}/pull/{pr}", number=pr, state="OPEN",
                base="main", base_oid=base, head=head, source=repo, branch="repair",
                draft=False, mergeable="MERGEABLE", status="CLEAN", author="writer")
    store("pr" + key, view)
    return dict(snapshot=dict(target=target, proof=proof), control="confirmed", view=view,
                merge_oid=merged, other_oid=other, effects=0, sends=0, intent=None,
                fenced=None, queued=None, event=None, entries=[], live_epoch=1,
                policy=copy.deepcopy(checks), trace=[], deadline=None, clock_floor=0)


def snapshot(key):
    state = HOST[key]
    result = copy.deepcopy(state["snapshot"])
    mode = state["control"]
    t, p = result["target"], result["proof"]
    t["epoch"] = state["live_epoch"]
    p["provider_policy"] = copy.deepcopy(state["policy"])
    p["policy_digest"] = sha(encode(p["provider_policy"]))
    if mode == "nonAncestor":
        t["member"]["required_base"] = state["other_oid"]
    elif mode == "weakerBase":
        t["member"]["required_base"] = t["member"]["candidate_head"]
    elif mode == "digestSubstitution":
        p["tested_digest"] = sha(b"substituted build")
    elif mode == "stale":
        t["epoch"] += 1
    elif mode == "briefLease":
        t["expires_at"] = int(time.time()) + 4
    elif mode == "longLease":
        t["expires_at"] = t["issued_at"] + 3600
    elif mode == "missingApproval":
        p["approved"] = False
    elif mode == "revoked":
        p["execution_approved"] = False
    elif mode == "swappedBuild":
        p["tested_repo_id"] = 203 - p["tested_repo_id"]
    elif mode == "swappedRun":
        p["runs"][0]["repo_id"] = 203 - p["runs"][0]["repo_id"]
    elif mode == "unprotected":
        p["protection_complete"] = False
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
    if mode == "prClosed":
        row["state"] = "CLOSED"
    if mode in ("prMoved", "headChanged"):
        row["head"] = state["other_oid"]
    if mode == "baseChanged":
        row["base_oid"] = state["other_oid"]
    if mode == "missing_oid":
        row["oid"] = None
    if mode == "wrong_oid":
        row["oid"] = state["other_oid"]
    return row


def tip(key, ref):
    return git(key, "rev-parse", "--verify", "refs/heads/" + ref).decode().strip()


def now(key):
    return max(time.time(), HOST[key]["clock_floor"])


def violation(key, target):
    """Compare real host facts to the committed T. No fault label grants or denies."""
    state = HOST[key]
    snap = snapshot(key)
    member = target["member"]
    if state["fenced"] or state["event"]:
        return "SETTLED"
    if not target["issued_at"] <= now(key) < target["expires_at"]:
        return "EXPIRED"
    if tip(key, "main") != member["required_base"]:
        return "BASE"
    if tip(key, "repair") != member["candidate_head"]:
        return "HEAD"
    if snap["proof"]["provider_policy"] != member["required"]:
        return "POLICY"
    if snap["target"]["epoch"] != target["epoch"]:
        return "EPOCH"
    if target != snap["target"] or target != state["snapshot"]["target"]:
        return "ANCHOR"
    if sha((ROOT / "artifacts" / member["artifact_digest"]).read_bytes()) != member["artifact_digest"]:
        return "ARTIFACT"
    if view(key) != state["view"] or view(key)["state"] != "OPEN":
        return "PR"
    return None


def viable(key, target):
    return violation(key, target) is None


def change_live(key, change):
    """Serialized changes to independently stored host facts after admission."""
    state = HOST[key]
    assert state["queued"] and state["intent"] and not state["fenced"]
    member = state["intent"]["target"]["member"]
    if change in ("base", "head"):
        ref = "main" if change == "base" else "repair"
        expected = member["required_base" if change == "base" else "candidate_head"]
        git(key, "update-ref", "refs/heads/" + ref, state["other_oid"], expected)
    elif change == "policy":
        assert state["policy"] == member["required"]
        state["policy"].append(dict(context="additional-review", app_id=95))
    elif change == "restore_policy":
        assert state["policy"] != member["required"]
        state["policy"] = copy.deepcopy(member["required"])
    elif change in ("at_expiry", "after_expiry"):
        # Arm a transition in the fixture clock, without changing T or Svc time.
        state["deadline"] = state["intent"]["target"]["expires_at"] + int(change == "after_expiry")
        return
    else:
        raise ValueError("unknown transition")
    state["live_epoch"] += 1


def inspect(key):
    state = HOST[key]
    refs = git(key, "for-each-ref", "--format=%(refname)", "refs/m5-effects/").decode().splitlines()
    facts = [json.loads(git(key, "cat-file", "blob", ref)) for ref in refs]
    return dict(base=tip(key, "main"), head=tip(key, "repair"),
                epoch=state["live_epoch"], policy=state["policy"], trace=state["trace"],
                facts=facts, intent=state["intent"], fence=state["fenced"], queued=state["queued"])


def isolated_pg():
    # No fallback to local defaults, service directories or network transport.
    host, port, database = (os.environ.pop(k) for k in ("PGHOST","PGPORT","PGDATABASE"))
    sock = Path(host)
    if (not re.fullmatch(r"/private/tmp/rs5\.[A-Za-z0-9_-]+/s", host)
            or sock.resolve() != sock or ROOT.parent != sock.parent / "client" / "target"
            or not re.fullmatch(r"[0-9]{5}", port) or not 60000 <= int(port) <= 65499
            or database != "m503b"):
        raise ValueError("fixture database boundary")
    return dict(PGHOST=host, PGPORT=port, PGDATABASE=database, PGUSER="m5_host_executor",
                PGCONNECT_TIMEOUT="2", PGPASSFILE="/dev/null", HOME=str(ROOT), LC_ALL="C")


PG_ENV = isolated_pg()


@contextmanager
def host_gate(intent, stage):
    """Hold both independent session fences through admission or the Git CAS.

    All three SELECTs are distinct autocommit statements. A stale snapshot
    obtained before blocking on either lock cannot authorize this operation.
    """
    if stage not in ("admit_queued", "admit_confirmed", "execute"):
        raise ValueError("stage")
    iid = str(uuid.UUID(intent["intent_id"]))
    domain = str(uuid.UUID(intent["target"]["member"]["domain_id"]))
    digest = intent["plan_digest"]
    if not re.fullmatch("[0-9a-f]{64}", digest):
        raise ValueError("plan digest")
    target = encode(intent["target"]).hex()
    sql = f"""SET default_transaction_read_only=on;
SET statement_timeout='1500ms';
SELECT pg_advisory_lock_shared(51303,1);
SELECT pg_advisory_lock_shared(51304,hashtext('{domain}'::uuid::text));
SELECT CASE WHEN public.m5r_host_enter('{iid}'::uuid,
  convert_from(decode('{target}', 'hex'), 'UTF8')::jsonb,
  '{digest}', '{stage}') THEN 'M5-ALLOW' ELSE 'M5-DENY' END;
\\echo M5-END
"""
    client = subprocess.Popen(
        ["/opt/homebrew/opt/postgresql@16/bin/psql", "-XAtq", "-w", "-v", "ON_ERROR_STOP=1"],
        env=PG_ENV, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL, bufsize=0)
    try:
        pending = memoryview(sql.encode("ascii"))
        while pending:
            pending = pending[os.write(client.stdin.fileno(), pending):]
        output = b""
        until = time.monotonic() + 2.5
        while b"M5-END\n" not in output:
            if not select.select([client.stdout], [], [], max(0, until-time.monotonic()))[0]:
                raise TimeoutError("host entry")
            chunk = os.read(client.stdout.fileno(), 256)
            if not chunk or len(output) > 1024:
                raise ValueError("host check unavailable")
            output += chunk
        if output.split() not in ([b"M5-ALLOW", b"M5-END"], [b"M5-DENY", b"M5-END"]):
            raise ValueError("malformed permission")
        passed = output.split()[0] == b"M5-ALLOW" and client.poll() is None
        member = intent["target"]["member"]
        HOST["AB"[REPOS.index(member["repo"])]]["entries"].append([stage, passed])
        yield (client if passed else None)
    finally:
        # Closing this dedicated session releases the locks even on faults.
        client.stdin.close()
        try:
            client.wait(timeout=0.5)
        except subprocess.TimeoutExpired:
            client.kill()
            client.wait()
        client.stdout.close()


def complete(key):
    state = HOST[key]
    if not state["intent"] or state["effects"] or state["fenced"]:
        return False
    target = state["intent"]["target"]
    # Compare both live refs and install the effect and its original-intent
    # fact in one Git ref transaction. A stale or replayed attempt cannot
    # publish main without its proof, even if its caller loses the reply.
    with host_gate(state["intent"], "execute") as permit:
        failed = violation(key, target) if permit is not None else "PG"
        if failed is not None:
            state["trace"].append(dict(result=failed, at=int(now(key))))
            return False
        event = dict(state="MERGED", oid=state["merge_oid"],
                     merged_at=datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
                     executor="merge-host", execution_epoch=target["epoch"])
        fact = encode(dict(intent=state["intent"], event=event))
        blob = git(key, "hash-object", "-w", "--stdin", data=fact).decode().strip()
        member = target["member"]
        change = (f"verify refs/heads/repair {member['candidate_head']}\n"
                  f"update refs/heads/main {event['oid']} {member['required_base']}\n"
                  f"create refs/m5-effects/{state['intent']['intent_id']} {blob}\n")
        # The fixture clock can advance only under this same serialized host.
        # Inject the time change after live PG permission and staging, before
        # publishing either main or the intent fact. Exercise a real Git
        # prepare/abort on expiry, not just a mocked response.
        if state["deadline"] is not None:
            state["clock_floor"] = state["deadline"]
        instant = now(key)
        if permit.poll() is not None or instant >= target["expires_at"]:
            result = git(key, "update-ref", "--stdin",
                         data=("start\n" + change + "prepare\nabort\n").encode("ascii"))
            assert b"abort: ok" in result
            state["trace"].append(dict(result="ABORT", at=int(instant)))
            return False
        git(key, "update-ref", "--stdin", data=change.encode("ascii"))
        state["trace"].append(dict(result="COMMIT", at=int(instant)))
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
        stage = ("execute" if key == "A" else
                 "admit_confirmed" if HOST["A"]["event"] else "admit_queued")
        with host_gate(body, stage) as permit:
            allowed = bool(permit and not state["intent"] and viable(key, body["target"])
                           and (key == "A" or eligible_first()) and permit.poll() is None)
            if allowed:
                state["intent"] = body
                state["queued"] = str(uuid.uuid4())
                store("intent" + key, body)
        if allowed:
            if mode not in ("queued", "late", "late_unproven", "unknown", "absent", "openNoOid"):
                complete(key)
            if mode == "late_unproven":
                # Exceed the transport deadline before the host has applied
                # the effect. The test issues stop before allowing commit.
                time.sleep(4.2)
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
        if mode=="fence_conflict" and op=="ReadEffect":
            response["fence_id"] = str(uuid.uuid4())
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
        HOST = {key:init_repo(key, i, cmd["args"], cmd.get("profile", "default"))
                for i,key in enumerate("AB")}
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
    if action == "inspect":
        return inspect(key)
    if action == "change":
        change_live(key, cmd["change"])
        return inspect(key)
    if action == "stats":
        return [state["sends"], state["effects"]]
    if action == "entries":
        return state["entries"]
    if action == "complete":
        return complete(key)
    if action == "control":
        mode = cmd["mode"]
        m = state["snapshot"]["target"]["member"]
        if mode=="digestSubstitution":
            artifact = ROOT / "artifacts" / m["artifact_digest"]
            artifact.rename(ROOT / ("original" + key))
            artifact.write_bytes(b"substituted build")
        elif (ROOT / ("original" + key)).exists():
            (ROOT / ("original" + key)).replace(ROOT / "artifacts" / m["artifact_digest"])
        state["control"] = mode
        store("ghfault" + key, mode)
        if mode == "writer_offline":
            (ROOT / "writer").rename(ROOT / "offline")
        elif (ROOT / "offline").exists():
            (ROOT / "offline").rename(ROOT / "writer")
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


def checkpoint():
    # The test parent may kill the authority between acknowledged requests.
    # Keep no auth keys in the checkpoint. Re-validate effects against Git.
    store("state.json", dict(host=HOST, plan=PLAN))


def restore():
    global HOST, PLAN
    saved = json.loads((ROOT / "state.json").read_bytes())
    HOST, PLAN = saved["host"], saved["plan"]
    targets = [HOST[k]["snapshot"]["target"] for k in "AB"]
    assert PLAN and PLAN == sha(encode(targets))
    config = json.loads((ROOT / "config.json").read_bytes())
    for role in KEYS:
        KEYS[role] = bytes.fromhex(config[role]["auth_key"])
    for k, s in HOST.items():
        info = inspect(k)
        assert len(info["facts"]) == s["effects"]
        if s["event"]:
            assert info["facts"] == [dict(intent=s["intent"], event=s["event"])]
            assert info["base"] == s["event"]["oid"] == s["view"]["oid"]
        if s["fenced"]:
            seal = json.loads((ROOT / ("fence" + k)).read_bytes())
            assert seal == dict(intent=s["intent"], fence_id=s["fenced"])
            assert not s["event"] and not s["queued"]
        elif s["intent"]:
            assert s["intent"] == json.loads((ROOT / ("intent" + k)).read_bytes())


def serve():
    os.environ.update(GIT_AUTHOR_NAME="fixture", GIT_AUTHOR_EMAIL="fixture@example.invalid",
                      GIT_COMMITTER_NAME="fixture", GIT_COMMITTER_EMAIL="fixture@example.invalid",
                      GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null", HOME=str(ROOT))
    assert ROOT.is_absolute() and ROOT.stat().st_uid == UID and not ROOT.stat().st_mode & 0o077
    if len(sys.argv) == 4 and sys.argv[3] == "--restore":
        restore()
    else:
        (ROOT / "artifacts").mkdir()
    selector = selectors.DefaultSelector()
    for role in ["reader", "writer", "control"]:
        stream = socket.socket(socket.AF_UNIX)
        stream.bind(str(ROOT / role))
        stream.listen(16)
        selector.register(stream, selectors.EVENT_READ, role)
    repos = [dict(repo=repo, repo_id=101+i, source_repo=repo, base_remote=str(ROOT / k),
                  delivery_paths=["delivery.json"], delivery_kinds=[k, k + "-update"],
                  source_remote=str(ROOT / k), authority=str(ROOT / k),
                  builder="isolated-builder", executor="merge-host")
             for i, (k,repo) in enumerate(zip("AB", REPOS))]
    store("config.json", dict(schema=SCHEMA,
              reader=dict(socket=str(ROOT / "reader"),uid=UID,auth_key=KEYS["reader"].hex()),
              writer=dict(socket=str(ROOT / "writer"),uid=UID,auth_key=KEYS["writer"].hex()),
              tools=str(ROOT / "tools"), adg_git_dir=sys.argv[2],
              private_dir=str(ROOT), python=sys.executable, adg=str(Path(sys.argv[1]) / "tools/validate_anchored_delivery.py"),
              adg_revision="ad0f3ab658755496fb425c1f0878ad15a693e5a5", repositories=repos))
    store("ready", os.getpid())
    while True:
        for key, _ in selector.select():
            client, _ = key.fileobj.accept()
            with client, client.makefile("rb") as source:
                client.settimeout(3)
                try:
                    if key.data == "control":
                        req = json.loads(source.read(262145))
                        result = admin(req)
                        if req["action"] in ("init", "plan", "change", "control", "complete"):
                            checkpoint()
                        client.sendall(encode(result))
                        source.close()
                        continue
                    secret = KEYS[key.data]
                    challenge = source.read(16)
                    assert len(challenge) == 16
                    nonce = os.urandom(32)
                    server = hmac.digest(secret,b"M5-SERVER-V1\0" + challenge + nonce,"sha256")
                    client.sendall(nonce + server)
                    request = source.read(32)
                    raw = source.read(262145)
                    source.close()
                    if len(raw)>262144 or not hmac.compare_digest(
                            request,hmac.digest(secret,b"M5-REQUEST-V1\0" + server + raw,"sha256")):
                        continue
                    req = json.loads(raw)
                    assert req["request_id"] == str(uuid.UUID(bytes=challenge))
                    assert req["schema"] == SCHEMA and set(req)=={"schema","operation","request_id","body"}
                    op = req["operation"]
                    assert op in (("Snapshot","ReadEffect") if key.data=="reader" else ("CompareAndMerge","FenceAndRead"))
                    reply = operation(op,req["body"])
                    if op in ("CompareAndMerge", "FenceAndRead"):
                        checkpoint()
                    if reply is not None:
                        data = encode(dict(req,body=reply))
                        if key.data == "reader" and any(s["control"]=="bad_read_mac" for s in HOST.values()):
                            secret = KEYS["writer"]
                        mac = hmac.digest(secret,b"M5-RESPONSE-V1\0" + request + data,"sha256")
                        client.sendall(mac + data)
                except (ValueError,AssertionError,KeyError,OSError,subprocess.SubprocessError) as error:
                    if key.data == "control":
                        print(type(error).__name__, getattr(error, "stderr", b"")[:480], file=sys.stderr)
                        raise
                    # A malformed request or unavailable authority supplies no proof.
                    continue


if __name__ == "__main__":
    serve()
