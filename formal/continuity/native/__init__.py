"""Local test host only. No daemon, ambient DSN, live authority or public command API."""
from contextlib import contextmanager
from copy import deepcopy
from functools import lru_cache
from hashlib import sha256
import fcntl
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import socket
import stat
import subprocess as sp
import sys

from .build import BASE, PRIOR, HERE, INPUT, ISOLATE, METHOD, crate, digest
from .upgrade import _sign, verify_upgrade

ROOT = HERE.parents[2]
WORK = ROOT / "target"
POLICY = """(version 1)
(allow default)
(deny network*)
(deny file-write*)
(allow file-write* (subpath (param "HOME")) (literal "/dev/null"))
(deny file-read* (subpath (param "DATA")))
(allow network-outbound (literal (param "UDS")))
"""
PLANS = (
    ("repair9", 9, ("step_1", "step_2", "step_3", "done"), 1),
    ("article9", 9, ("sourcing", "outlining", "outline_review", "authoring",
                     "reviewing", "reader_test", "approval"), 2),
    *(("distribution7", 7, ("entry", "waiting_authorization", "publishing", "verify", "done"), 1),) * 2,
)


def _require(ok, note):
    if not ok:
        raise RuntimeError(note)


def _private(path):
    st = path.lstat()
    _require(stat.S_ISDIR(st.st_mode) and st.st_uid == os.getuid() and not st.st_mode & 0o077,
             "expected private local test directory")


def _isolate():
    path = METHOD / "isolate.py"
    _require(digest(path) == ISOLATE, "private cluster harness changed")
    spec = importlib.util.spec_from_file_location("oc_private_pg16", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@lru_cache(maxsize=2)
def _compile(prior, crate_sha, build_sha):
    # No ambient database, Git, HTTP or Cargo configuration enters the build.
    env = dict(HOME=str(Path.home()), TMPDIR=str(WORK),
               PATH=f"{Path.home()}/.cargo/bin:/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin")
    args = ["prior"] if prior else []
    run = sp.run([sys.executable, "-ISB", HERE / "build.py", *args], cwd=ROOT, env=env, capture_output=True,
                 timeout=1280, stdin=sp.DEVNULL)
    label = "prior35" if prior else "oc_native"
    _require(run.returncode == 0, f"offline Svc test build failed (see target/log/{label}.cargo)")
    info = json.loads(run.stdout)
    _require(info["svc"] == (PRIOR if prior else BASE) and info["graph_sha256"] == INPUT and
             info["crate_sha256"] == crate_sha == sha256(crate(prior).encode()).hexdigest() and
             info["build_sha256"] == build_sha == digest(HERE / "build.py"),
             "compiled input drift")
    binary = (WORK / f"bin/{label}_oc_native").read_bytes()
    _require(sha256(binary).hexdigest() == info["binary_sha256"], "compiled binary mismatch")
    return info, binary


def _binary(temp, prior=False):
    lock = os.open(WORK / ".oc-native-build", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX)
        for path in ["bin", "log", "tmp", "home", "cargo", "rust_oc_native", "rust_prior35"]:
            d = WORK / path
            if d.exists() or d.is_symlink():
                _private(d)
        info, content = _compile(prior, sha256(crate(prior).encode()).hexdigest(), digest(HERE / "build.py"))
        record = info.copy()
        binary = temp / ("prior" if prior else "driver")
        with binary.open("xb") as handle:
            handle.write(content)
        binary.chmod(0o500)
        migrations = record.pop("migrations")
        _require(len(migrations) == (35 if prior else 44), "unexpected migration set")
        folder = temp / ("migrations35" if prior else "migrations")
        folder.mkdir(mode=0o700)
        for name, expected in migrations.items():
            src = ROOT / "migrations" / name
            _require(name == Path(name).name and digest(src) == expected, "migration drift")
            shutil.copyfile(src, folder / name)
            _require(digest(folder / name) == expected, "migration copy changed")
        record["migration_set_sha256"] = sha256(json.dumps(migrations, sort_keys=True).encode()).hexdigest()
        return binary, record
    finally:
        os.close(lock)


def _sha(value):
    return type(value) is str and re.fullmatch("[a-f0-9]{64}", value) is not None


def _checked_source(sha, url, test_receipt):
    _require(type(sha) is str and re.fullmatch("[a-f0-9]{40}", sha) and len(set(sha)) > 1 and
             type(url) is str and re.fullmatch(r"https://github\.com/mayf3/svc-workflow/pull/[1-9][0-9]{0,17}", url)
             and _sha(test_receipt) and len(set(test_receipt)) > 1, "invalid source coordinate")
    # This is strictly an existence/type check in the local object store.
    # Remote PR, exact tested revision and positive test result are host facts.
    env = dict(PATH="/usr/bin:/bin", HOME=str(WORK / "home"), GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL="/dev/null", GIT_TERMINAL_PROMPT="0", GIT_NO_LAZY_FETCH="1",
               GIT_ALLOW_PROTOCOL="", GIT_NO_REPLACE_OBJECTS="1", GIT_OPTIONAL_LOCKS="0")
    check = sp.run(["/usr/bin/git", "cat-file", "-t", sha], cwd=ROOT, env=env,
                   capture_output=True, timeout=12, stdin=sp.DEVNULL)
    _require(check.returncode == 0 and check.stdout == b"commit\n", "unavailable source commit")
    return dict(sha=sha, url=url, test_receipt=test_receipt)


def _correlate(slot, row, native, historical=False):
    family, version, path, cut = PLANS[slot]
    row.update(family=family, goal=path[-1])
    _require(row["platform"] == (None, None, "fixture-a", "fixture-b")[slot]
             and _sha(row["context_sha256"]), "wrong context or platform")
    _require(all(row[k] == native[k] for k in ("root", "case", "version", "current_visit")),
             "native and SQL snapshots disagree")
    row.update(native)
    trail = row["submissions"]
    n = len(trail)
    pending = row["status"] == "OWNER_PENDING"
    _require(row["slot"] == slot and row["graph_version"] == version and row["origin_node"] == path[cut]
             and row["before_submissions"] == cut and row["baseline"] == cut + 1
             and row["assignee"] == row["requester"] and row["managed"] is False
             and (row["birth"], row["rule_version"], row["ingress"]) == (
                 ("unproven", None, None) if historical else ("legacy", 1, "REQUEST_WORKFLOW_ASSISTANCE"))
             and row["readonly"] == "MISSING_EXECUTE_SCOPE" and row["readonly_actions"] == []
             and row["adoption_error"] == "assistance_status_conflict" and row["blocked_error"] == "assistance_open"
             and row["children"] == row["intakes"] == row["approvals"] == row["sent"] == 0,
             "wrong cohort or missing denial")
    request = row["request"]
    _require(request["actor"] == row["assignee"] and request["visit"] == row["visit"]
             and request["sequence"] == row["baseline"] + 1 and request["response"] == 201
             and request["type"] == "ASSISTANCE_REQUESTED", "invalid request evidence")
    _require(row["status"] in ("OWNER_PENDING", "RESOLVED") and pending == row["owner_resolve"]
             and row["version"] == row["event_count"] == n + (2 if pending else 3)
             and cut <= n < len(path) and row["submission_count"] == n
             and row["origin_submissions"] == int(n > cut) and row["node"] == path[n]
             and row["original_active"] == (n == cut) and row["current_visit"] == trail[-1]["target_visit"]
             and row["visit"] == trail[cut-1]["target_visit"]
             and row["terminal"] == (path[n] == "done") == (row["current_assignee"] is None),
             "submission or activation mismatch")
    for j, edge in enumerate(trail):
        binding = row["source_binding"] if slot == 0 and j >= cut else None
        reference = None
        if binding is not None:
            reference = dict(artifactId="sha256:" + binding["test_receipt"], sha256=binding["test_receipt"],
                             mediaType="application/json", rootInstanceId=row["root"],
                             rootVisitId=row["visit"], version=binding["sha"])
        _require(edge["source_binding"] == binding and edge["evidence_ref"] == reference,
                 "source or test evidence changed")
        _require((edge["source"], edge["target"]) == path[j:j+2]
                 and (not j or edge["source_visit"] == trail[j-1]["target_visit"])
                 and edge["sequence"] == j + (2 if j < cut else 4)
                 and _sha(edge["sha256"]) and _sha(edge["response_sha256"])
                 and edge["platform"] == row["platform"] and _sha(edge["idempotency_sha256"])
                 and (_sha(edge["test_receipt"]) if j >= cut else edge["test_receipt"] is None),
                 "not the original published path")
    if pending:
        _require(n == cut and row["resolution"] is None and row["resolver"] is None,
                 "unresolved case changed")
    else:
        res = row["resolution"]
        _require(res and res["actor"] == row["resolver"] == row["owner"] and res["visit"] == row["visit"]
                 and res["sequence"] == row["baseline"] + 2 and res["type"] == "ASSISTANCE_RESOLVED"
                 and res["response"] == 200 and _sha(res["test_receipt"]), "invalid resolution evidence")
    active = not pending and n == cut
    _require(row["original_due"] == active and bool(row["due"]) == active and
             bool(row["current_due"]) == (not pending and not row["terminal"]) and
             bool(row["current_detail"]) == (not row["terminal"]) and row["detail"]["visibility"]
             in ("full", "historical_participant"), "incorrect due visibility")
    expected = dict(dispatchIntentId=row["intent"], workflowInstanceId=row["root"],
                    nodeVisitId=row["visit"], ownerPrincipalId=row["assignee"], activationState="ACTIVE",
                    workflowStateVersion=row["version"], assistanceCaseId=row["case"],
                    requestEventSequence=request["sequence"], resolutionEventSequence=row["baseline"]+2,
                    requesterPrincipalId=row["requester"], resolverPrincipalId=row["owner"],
                    ingress="assignee", reason=None, lastAttemptId=None)
    from .views import check, equal
    equal(row["resume"], expected if active else None, "SWEC-010 mismatch")
    check(row, historical)
    return row


class _Lab:
    def __init__(self, temp, binary, info, sock, env, version, verify, split):
        self._root, self._binary, self._sock = temp, binary, sock
        self._home = temp / "test"
        self._home.mkdir(mode=0o700)
        self._split = split
        self._historical = "historical" in info
        self._old = self._historical
        self._env = dict(env, HOME=str(self._home), TMPDIR=str(self._home),
                         OC_HISTORICAL="1" if self._historical else "0", OC_SPLIT="1" if split else "0")
        self._verify = verify
        self._session = (sock.stat().st_dev, sock.stat().st_ino)
        self._queries = {"sql": (HERE / "read.sql").read_bytes(), "upgrade-sql": (HERE / "upgrade.sql").read_bytes()}
        self._published = None
        self._initial = self._plan = self._source = None
        self._binding_attempted = False
        self._trace = []
        self._info = dict(info, postgres=version, sql_sha256=sha256(self._queries["sql"]).hexdigest(),
                          upgrade_sql_sha256=sha256(self._queries["upgrade-sql"]).hexdigest(),
                          upgrade_verifier_sha256=digest(HERE / "upgrade.py"),
                          views_sha256=digest(HERE / "views.py"), runs_sha256=digest(HERE / "runs.py"),
                          history_verifier_sha256=digest(HERE / "history.py"),
                          module_sha256=digest(HERE / "__init__.py"), isolated=True)

        if split:
            self._queries["split-sql"] = (HERE / "split.sql").read_bytes()
            self._info["split_sql_sha256"] = sha256(self._queries["split-sql"]).hexdigest()

    @property
    def provenance(self):
        return dict(deepcopy(self._info), processes=deepcopy(self._trace))

    def _run(self, phase, extra=None):
        _private(self._root)
        _private(self._home)
        st = self._sock.lstat()
        _require(stat.S_ISSOCK(st.st_mode) and st.st_uid == os.getuid() and
                 self._session == (st.st_dev, st.st_ino), "private PG socket changed")
        env = dict(self._env, OC_PHASE=phase, OC_SOURCE=json.dumps(self._source), **(extra or {}))
        policy = POLICY
        if phase in self._queries:
            command = [_isolate().PG / "psql", "-XqAt", "-v", "ON_ERROR_STOP=1"]
        else:
            old = self._old or phase == "old-check"
            binary = self._root / "prior" if old else self._binary
            record = self._info["historical"]["prior"] if old else self._info
            _require(digest(binary) == record["binary_sha256"], "changed binary")
            command = [binary, "--test-threads=1", "--nocapture", "--exact",
                       "lifecycle_fork" if phase == "fork" else "native_session"]
            if phase in ("prepare", "open", "advance", "fork", "human", "upgrade", "v10-plan", "v10-apply",
                         "reentry-missing"):
                # The real admission client has only this process's built-in
                # synthetic directory stub. Nothing else on TCP is available.
                with socket.socket() as lease:
                    lease.bind(("127.0.0.1", 0))
                    port = lease.getsockname()[1]
                    _require(port >= 49152 and port != 55439, "invalid stub port")
                env["M503B_STUB_PORT_3"] = str(port)
                policy += f'(allow network-bind network-inbound (local tcp "localhost:{port}"))\n'
                policy += f'(allow network-outbound (remote tcp "localhost:{port}"))\n'
        sandbox = ["/usr/bin/sandbox-exec", "-D", f"UDS={self._sock}", "-D", f"HOME={self._home}",
                   "-D", f"DATA={self._root / 'pg'}", "-p", policy]
        proc = sp.run(sandbox + command, cwd=self._root, env=env, capture_output=True, timeout=150,
                      input=self._queries.get(phase, b""))
        self._trace.append({"phase": phase, "exit": proc.returncode})
        if proc.returncode:
            # Only a position, never a query, argument, assertion value or payload.
            position = re.search(rb"(?:[a-zA-Z0-9_]+\.rs:\d+:\d+|LINE \d+)", proc.stderr)
            loc = position[0].decode() if position else "unknown"
            raise RuntimeError(f"isolated {phase} exited {proc.returncode} at {loc}")
        if phase in self._queries:
            result = json.loads(proc.stdout)
            if phase != "canary-sql":
                self._trace[-1].update(sql_sha256=sha256(self._queries[phase]).hexdigest(),
                                       result_sha256=_sign(result))
            return result
        tag = b"FORK " if phase == "fork" else b"OC_NATIVE "
        _require(b"1 passed; 0 failed" in proc.stdout and proc.stdout.count(tag) == 1,
                 "missing native test result")
        result = json.loads(proc.stdout.split(tag, 1)[1].splitlines()[0])
        if phase not in ("v10-plan", "v10-apply"):
            proof = dict(svc=record["svc"], binary_sha256=record["binary_sha256"], result_sha256=_sign(result))
            if phase == "upgrade":
                # The separate publication checker consumes an exact three-field
                # process record. Keep the binary and result bound beside it.
                self._info["upgrade_process"] = dict(proof, index=len(self._trace)-1)
            else:
                self._trace[-1].update(proof)
        if phase in ("resolve", "advance"):
            self._trace[-1].update(slot=int(extra["OC_SLOT"]), expected=json.loads(extra["OC_EXPECTED"]),
                                   test_receipt=extra["OC_TEST_RECEIPT"])
        return result

    def bind_source(self, sha, url, test_receipt):
        """Bind one host-verified Svc PR and test result before the first planning step."""
        _require(not self._binding_attempted and self._plan is None, "source binding already closed")
        self._binding_attempted = True
        self._source = _checked_source(sha, url, test_receipt)
        return self._source.copy()

    def planned(self):
        """Read the existing, still pre-request cohort. Never rerun a delivery callback."""
        _require(self._plan is not None and self._initial is None, "not at planning checkpoint")
        result = self._run("plan")
        _require(result == self._plan, "pre-delivery fact changed")
        return result

    def _groups(self, rows):
        return all(len({r[k] for r in rows[1:]}) == 1 and (rows[0][k] != rows[1][k]) == self._split
                   for k in ("domain", "owner"))

    def _cross_domain(self, rows):
        before = self._run("split-sql")
        _require(not before["denials"] and len(before["scope"]) == 4, "invalid initial split")
        for i, row in enumerate(rows):
            foreign = rows[0 if i else 1]
            expected = dict(slot=i, owner=row["owner"], domain=row["domain"], root=row["root"], case=row["case"],
                            actor=foreign["owner"], actor_domain=foreign["domain"])
            _require(before["scope"][i] == expected, "unexpected cross-domain grant")
        native = self._run("split-check")
        after = self._run("split-sql")
        _require(after["scope"] == before["scope"] and before["facts_sha256"] == after["facts_sha256"]
                 and after["receipts"] == before["receipts"] + 4 and len(native) == len(after["denials"]) == 4
                 and len({d["command"] for d in after["denials"]}) == 4 and self.read() == rows,
                 "foreign Owner changed a business fact or escaped audit")
        for row, scope, denial, actual in zip(rows, before["scope"], after["denials"], native, strict=True):
            request = dict(commandSchemaVersion="v1", commandType="RESOLVE_WORKFLOW_ASSISTANCE",
                           routeParameters=dict(assistanceCaseId=row["case"]),
                           requestBody=dict(principalId=scope["actor"], body=dict(
                               expectedWorkflowStateVersion=row["version"],
                               resolution=dict(message="Isolated foreign Owner refusal control."))))
            _require(all(denial[k] == v for k, v in scope.items())
                     and denial["request_sha256"] == _sign(request)
                     and denial["response_sha256"] == _sign(dict(error="not_domain_owner"))
                     and all(actual[k] == denial[k] for k in ("slot", "actor", "case", "root", "error", "response"))
                     and actual["detail_visible"] is False and actual["case_response"] == 404
                     and actual["case_error"] == "assistance_case_not_found_or_not_visible"
                     and actual["response"] == 403 and actual["error"] == "not_domain_owner",
                     "missing foreign Owner denial")
            denial.update(actual)
        self._info["cross_domain"] = dict(before=before["facts_sha256"], after=after["facts_sha256"],
                                          denials=after["denials"], added_receipts=4,
                                          before_receipts=before["receipts"])

    def open(self, deliver=None):
        """Create the four Assistance cases, optionally after four real isolated deliveries."""
        _require(self._plan is None and (deliver is None or callable(deliver)) and
                 (not self._binding_attempted or self._source is not None), "invalid plan")
        self._run("prepare")
        self._plan = self._run("plan")
        _require(len(self._plan) == 4 and [r["source_binding"] for r in self._plan] == [self._source, None, None, None]
                 and self._groups(self._plan) and
                 all(len({r[k] for r in self._plan}) == 4 for k in
                     ("root", "visit", "intent", "attempt", "slot")), "ambiguous pre-delivery facts")
        receipts = []
        if deliver is not None:
            for row in self._plan:
                proof = deliver(deepcopy(row))
                _require(_sha(proof) and all(a["sha256"] != proof for a in receipts),
                         "missing or duplicate isolated delivery")
                receipts.append(dict(bound=[row[k] for k in ("root", "intent", "visit", "baseline", "attempt")],
                                     sha256=proof))
            self.planned()
        self._run("open", dict(OC_RECEIPTS=json.dumps(receipts)))
        if self._historical:
            from .history import migrate
            migrate(self)
        rows = self.read()
        from .views import equal, planning
        equal(self._plan, [planning(row) for row in rows], "different pre-request dispatch or scope")
        for i, (row, plan) in enumerate(zip(rows, self._plan, strict=True)):
            _require(row["status"] == "OWNER_PENDING" and
                     row["delivery_sha256"] == (receipts[i]["sha256"] if receipts else None)
                     and all(row[k] == plan[k] for k in ("domain", "root", "visit", "intent", "owner", "assignee",
                             "attempt", "baseline", "definition", "definition_version", "graph_version",
                             "platform", "creator", "context_sha256")),
                     "opened a different original")
        if self._split:
            self._cross_domain(rows)
        if self._historical:
            from .history import _verify
            _verify(dict(opened=rows, after=rows, build=self.provenance), at_open=True)
        self._initial = deepcopy(rows)
        return rows

    def read(self):
        sql = self._run("sql")
        _require(len(sql) == 4 and [x["source_binding"] for x in sql] == [self._source, None, None, None]
                 and self._groups(sql) and
                 all(len({x[k] for x in sql}) == 4 for k in ("root", "visit", "intent", "case", "creator"))
                 and sql[2]["definition_version"] == sql[3]["definition_version"]
                 and sql[2]["definition"] == sql[3]["definition"],
                 "incomplete four-root snapshot")
        native = self._run("read")
        _require(len(native) == 4, "incomplete native read")
        rows = [_correlate(i, row, native[i], self._historical) for i, row in enumerate(sql)]
        if self._initial is not None:
            for before, after in zip(self._initial, rows, strict=True):
                _require(all(before[k] == after[k] for k in
                             ("domain", "root", "case", "request", "visit", "assignee", "owner", "intent",
                              "baseline", "attempt", "definition", "definition_version", "blocked_command",
                              "delivery_sha256", "creator", "platform", "context_sha256", "edge_ids", "node_actors"))
                         and (after["visit"] != after["current_visit"] or before["dispatch"] == after["dispatch"])
                         and after["submissions"][:before["before_submissions"]] == before["submissions"],
                         "enrollment or prior submissions changed")
        return rows

    def upgrade_snapshot(self):
        """The private verifier may retain the synthetic SQL input for independent replay."""
        _require(self._initial is not None, "open the original cohort first")
        raw = self._run("upgrade-sql")
        result = verify_upgrade(raw, self._initial[1], self._initial[0] if self._split else None)
        side = "before" if result is None else "after"
        seen = self._info.setdefault("publication_inputs", {})
        _require(seen.setdefault(side, _sign(raw)) == _sign(raw), "publication SQL evidence changed")
        _require(self._published is None or result == self._published, "published article changed")
        return result, raw

    def upgrade_read(self):
        """Observe the original article family without changing either version."""
        return self.upgrade_snapshot()[0]

    def publish_upgrade(self):
        """Publish only the pinned v10 through the local synthetic Owner."""
        _require(self._initial is not None, "open the original cohort first")
        before = self.read()
        article = before[1]
        if self._published is None:
            expected = json.dumps([article[k] for k in ("root", "case", "owner", "domain",
                                                      "definition", "definition_version")])
            native, = self._run("upgrade", dict(OC_EXPECTED=expected))
            _require(native["rejected_updates"] == ["23000"] * 6, "missing graph immutability checks")
            self._trace[-1]["rejected_updates"] = native["rejected_updates"]
            result = self.upgrade_read()
            _require(result and all(native[k] == result[k] for k in ("definition_version", "native_digest")),
                     "publication readback mismatch")
            self._published = deepcopy(result)
        result = self.upgrade_read()
        _require(self.read() == before, "publication moved an original")
        return result

    def _action(self, i, phase):
        _require(self._initial is not None and type(i) is int and 0 <= i < 4, "invalid original")
        rows = self.read()
        row = rows[i]
        if ((phase == "resolve" and row["status"] != "OWNER_PENDING") or
                (phase == "advance" and (row["status"] != "RESOLVED" or row["node"] == row["goal"] or
                                         not _sha(row["delivery_sha256"])))):
            return row
        # The verifier belongs to the trusted isolated host. It must consult a
        # current independent receipt. No command argument can replace it.
        proof = self._verify(i, phase, deepcopy(row))
        if not _sha(proof):
            _require(self.read() == rows, "denial post-state changed")
            return row
        _require(self.read() == rows, "stale host receipt")
        expected = json.dumps([row["root"], row["case"], row["current_visit"], row["version"]])
        self._run(phase, dict(OC_EXPECTED=expected, OC_SLOT=str(i), OC_TEST_RECEIPT=proof))
        after = self.read()
        _require(all(a == b for j, (a, b) in enumerate(zip(rows, after, strict=True)) if j != i),
                 "unrelated original changed")
        result = after[i]
        if phase == "resolve":
            _require(result["resume"] and result["resolution"]["test_receipt"] == proof and
                     result["submissions"] == row["submissions"], "unverified resolution")
        else:
            fresh = result["submissions"][row["submission_count"]:]
            _require(result["node"] == result["goal"] and fresh and
                     all(edge["test_receipt"] == proof for edge in fresh), "unverified path")
        return result

    def resolve(self, i):
        return self._action(i, "resolve")

    def advance(self, i):
        return self._action(i, "advance")


@contextmanager
def laboratory(verify, *, split=False, historical=False):
    """One fresh cluster per batch. Test-only Owner and graph controls are closed by default."""
    _require(callable(verify) and type(split) is bool, "trusted verifier and explicit fixture mode required")
    from .guard import managed

    _require(type(historical) is bool and (not historical or split), "historical fixtures require two domains")
    with managed(_binary) as resources:
        if historical:
            from .history import build_pair
            build_pair(resources[0], resources[2])
        yield _Lab(*resources, verify, split)


def controls():
    """ACC-OC-007. Separate disposable clusters and no new real handoff."""
    with laboratory(lambda *_: None) as lab:
        history = lab._run("fork")
        history_info = lab.provenance
    with laboratory(lambda *_: None) as lab:
        census, = lab._run("human")
        census_info = lab.provenance
    return dict(history=history, history_info=history_info, census=census, census_info=census_info)
