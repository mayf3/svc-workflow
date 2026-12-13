"""Reconstruct the expected process journal from native receipts and the fixed test plans."""
from hashlib import sha256

from . import _require, _sha
from .build import HERE, digest
from .upgrade import _sign
from .views import NATIVE, equal, planning


HELD = {"held", "split-held", "past-held"}
SPLIT = {"split", "split-no-read", "split-held", "past", "past-held"}
SCENARIOS = HELD | SPLIT | {"installed", "upstream", "partial", "fail-before", "lost-ack"}
SQL_ONLY = set(NATIVE) - {"root", "case", "version", "current_visit"} | {"family", "goal"}


def _key(text):
    return sha256(text.encode()).hexdigest()


def _link(before, resolved, final):
    """Verify a single Owner decision, then a single attempt on the original visit."""
    cut = before["before_submissions"]
    _require(resolved["status"] == final["status"] == "RESOLVED" and resolved["original_due"] is True
             and resolved["current_visit"] == before["visit"] and resolved["version"] == before["version"] + 1
             and final["node"] == before["goal"] and final["origin_submissions"] == 1
             and final["current_visit"] != before["visit"], "out-of-order resolution or advance")
    equal(resolved["dispatch"], before["dispatch"], "stale original activation")
    equal(resolved["submissions"], before["submissions"], "work before resolution")
    equal(final["submissions"][:cut], before["submissions"], "replaced original submissions")
    equal(final["resolution"], resolved["resolution"], "different resolution at exit")
    resolution = resolved["resolution"]
    resolve = resolution["test_receipt"]
    _require(resolution["idempotency_sha256"] == _key(f"oc-resolve:{before['case']}:{resolve}"),
             "different resolution command")
    advance = final["submissions"][cut]["test_receipt"]
    _require(advance != resolve, "shared test grant across actions")
    for edge in final["submissions"][cut:]:
        _require(edge["test_receipt"] == advance and edge["idempotency_sha256"] ==
                 _key(f"oc-advance:{before['root']}:{edge['source_visit']}:{advance}"),
                 "mixed advance or command identity")
    return resolve, advance


class _Journal:
    def __init__(self, batch):
        self.batch = batch
        self.build = batch["build"]
        self.rows = list(batch["opened"])
        self.steps = []
        self.version = "before"

    def rust(self, phase, value, *, prior=False, **extra):
        binary = self.build["historical"]["prior"] if prior else self.build
        self.steps.append(dict(phase=phase, exit=0, svc=binary["svc"], binary_sha256=binary["binary_sha256"],
                               result_sha256=_sign(value), **extra))

    def sql(self, phase, result, source):
        self.steps.append(dict(phase=phase, exit=0, sql_sha256=source, result_sha256=result))

    def observe(self, count=1):
        # The SQL and Rust readers run separately. Recreate both raw reports
        # before merging or deriving any host-only labels.
        sql = [{k: v for k, v in r.items() if k not in SQL_ONLY} for r in self.rows]
        native = [{k: r[k] for k in NATIVE} for r in self.rows]
        for _ in range(count):
            self.sql("sql", _sign(sql), self.build["sql_sha256"])
            self.rust("read", native)

    def split(self):
        audit = self.build["cross_domain"]
        scope, denials, actual = [], [], []
        _require(audit["before"] == audit["after"] and _sha(audit["before"])
                 and type(audit["before_receipts"]) is int and audit["before_receipts"] > 0
                 and audit["added_receipts"] == 4, "wrong split observer")
        for i, (row, denial) in enumerate(zip(self.rows, audit["denials"], strict=True)):
            other = self.rows[0 if i else 1]
            coords = dict(slot=i, owner=row["owner"], domain=row["domain"], root=row["root"], case=row["case"],
                          actor=other["owner"], actor_domain=other["domain"])
            scope.append(coords)
            request = dict(commandSchemaVersion="v1", commandType="RESOLVE_WORKFLOW_ASSISTANCE",
                           routeParameters=dict(assistanceCaseId=row["case"]),
                           requestBody=dict(principalId=other["owner"], body=dict(
                               expectedWorkflowStateVersion=row["version"],
                               resolution=dict(message="Isolated foreign Owner refusal control."))))
            durable = dict(coords, command=denial["command"], response=403, error="not_domain_owner",
                           request_sha256=_sign(request), response_sha256=_sign(dict(error="not_domain_owner")))
            denials.append(durable)
            denial_view = {k: durable[k] for k in ("slot", "actor", "case", "root", "error", "response")}
            denial_view.update(detail_visible=False, case_response=404,
                               case_error="assistance_case_not_found_or_not_visible")
            equal(denial, {**durable, **denial_view}, "wrong foreign denial")
            actual.append(denial_view)
        snapshots = dict(scope=scope, facts_sha256=audit["before"], receipts=audit["before_receipts"], denials=[])
        source = self.build["split_sql_sha256"]
        self.sql("split-sql", _sign(snapshots), source)
        self.rust("split-check", actual)
        self.sql("split-sql", _sign(dict(snapshots, receipts=snapshots["receipts"]+4, denials=denials)), source)
        self.observe()

    def start(self, divided, past):
        delivered = [r["delivery_sha256"] for r in self.rows]
        _require(delivered == [None]*4 or len(set(delivered)) == 4 and all(map(_sha, delivered)),
                 "mixed original delivery")
        self.rust("prepare", [], prior=past)
        plans = [planning(row) for row in self.rows]
        for _ in range(2 if delivered[0] else 1):
            self.rust("plan", plans, prior=past)
        self.rust("open", [], prior=past)
        if past:
            # The trace and all raw reports have independently passed _sequence.
            h = self.build["historical"]
            for step in h["trace"]:
                phase = step["phase"]
                if phase.startswith("prefix-"):
                    self.sql(phase, step["result"], step["input"])
                else:
                    result = h[step["name"]]
                    if phase in ("conflict42", "old-check"):
                        result = [result]
                    self.rust(phase, result, prior=step["name"] == "before" or phase == "old-check")
        self.observe()
        if divided:
            self.split()

    def publication(self):
        self.sql("upgrade-sql", self.build["publication_inputs"][self.version], self.build["upgrade_sql_sha256"])

    def publish(self):
        self.observe()
        release = self.batch["release"]
        command = dict(definition_version=release["definition_version"], native_digest=release["native_digest"],
                       rejected_updates=["23000"]*6)
        equal(self.build["upgrade_process"], dict(index=len(self.steps), svc=self.build["svc"],
              binary_sha256=self.build["binary_sha256"], result_sha256=_sign([command])),
              "different publication process")
        self.steps.append(dict(phase="upgrade", exit=0, rejected_updates=command["rejected_updates"]))
        self.version = "after"
        self.publication()
        self.publication()
        self.observe()

    def command(self, i, phase, receipt, result, read_release):
        self.observe()
        if read_release:
            self.publication()
        self.observe()
        row = self.rows[i]
        self.rust(phase, [], slot=i, expected=[row[k] for k in ("root", "case", "current_visit", "version")],
                  test_receipt=receipt)
        self.rows[i] = result
        self.observe()

    def consume(self, slots, *, standalone=False):
        for i in slots:
            key = str(i)
            if standalone:
                self.observe(2)  # explicit missing-authorization control
            if key not in self.batch["resolved"]:
                if not standalone:
                    self.observe(2)  # declined before invoking a command
                continue
            resolved, final = self.batch["resolved"][key], self.batch["after"][i]
            resolve, advance = _link(self.rows[i], resolved, final)
            for phase, receipt, result in (("resolve", resolve, resolved), ("advance", advance, final)):
                self.command(i, phase, receipt, result, i == 0 and not standalone)
            if not standalone:
                self.observe()  # supervisor reread before the "left" poll

    def lost_control(self, divided):
        """Two specific standalone tests. No Mission admits a missing subprocess."""
        control = self.build["loss_control"]
        active, final = control["bridges"], self.batch["after"]
        grants = [_link(row, active[i], final[i]) for i, row in enumerate(self.rows)]
        if divided:
            equal(control["interruptions"], [dict(phase="upgrade", exit=-9, post_state=_sign(self.batch["release"]))],
                  "wrong publisher interruption")
            self.publication()
            self.version = "after"  # committed in the child, observed by its parent
            self.publication()
            self.publish()  # idempotent replay of the same command
            self.observe()
            for i, (resolve, advance) in enumerate(grants):
                self.command(i, "resolve", resolve, active[i], False)
                self.command(i, "advance", advance, final[i], False)
                if i == 0:
                    self.observe()
            self.observe()
            self.publication()
        else:
            equal(control["interruptions"], [dict(phase="resolve", slot=0, exit=-9, post_state=_sign(active[0])),
                                             dict(phase="advance", slot=1, exit=-9, post_state=_sign(final[1]))],
                  "wrong action interruption")
            self.observe(4)  # initial read and explicit borrowed-receipt refusal
            for phase, states, missing, index in (("resolve", active, 0, 0), ("advance", final, 1, 1)):
                if phase == "advance":
                    self.observe(3)  # no advance without an independent grant
                for i, row in enumerate(states):
                    if i == missing:
                        self.rows[i] = row
                        self.observe(2)
                    else:
                        self.command(i, phase, grants[i][index], row, False)
            self.observe()

    def exercise(self, scenario, standalone):
        divided = scenario in SPLIT
        self.publication()
        if divided:
            self.publish()
            self.observe()
        if standalone:
            self.consume(range(4), standalone=True)
        else:
            self.publication()  # input to scheduler admission
            if scenario in HELD:
                self.consume(range(4))
            else:
                self.observe(2 if divided else 1)  # each site's recovered original
                if not divided:
                    self.publish()
                self.publication()
                self.observe()
                if scenario != "split-no-read":
                    self.publication()
                if divided:
                    self.consume(range(1, 4))
                if scenario != "split-no-read":
                    self.observe(2)  # isolated canary cannot change original database
                    self.publication()
                self.consume([0] if divided else range(4))
        self.observe(2)
        if not standalone:
            self.publication()
            self.publication()


def verify_runs(batch, at_open):
    build = batch["build"]
    past = "historical" in build
    loss = "loss_control" in build
    scenario = batch.get("scenario")
    standalone = set(batch) == {"opened", "after", "build", "scenario", "resolved", "release"}
    _require(at_open or loss or scenario in SCENARIOS and past == (scenario in ("past", "past-held"))
             and (not standalone or past), "unknown native exercise")
    divided = ("cross_domain" in build) if loss else at_open or scenario in SPLIT
    _require(divided == ("cross_domain" in build) and all(
        len({r[k] for r in batch["opened"][1:]}) == 1 and
        (batch["opened"][0][k] != batch["opened"][1][k]) == divided for k in ("domain", "owner")),
        "incorrect Owner partition")
    files = dict(sql="read.sql", module="__init__.py", upgrade_sql="upgrade.sql", upgrade_verifier="upgrade.py",
                 views="views.py", runs="runs.py", history_verifier="history.py")
    if divided:
        files["split_sql"] = "split.sql"
    _require(all(build[key+"_sha256"] == digest(HERE / filename) for key, filename in files.items())
             and build["isolated"] is True and build["postgres"].startswith("16"), "different native inputs")
    journal = _Journal(batch)
    journal.start(divided, past)
    if loss:
        journal.lost_control(divided)
    elif not at_open:
        expected = set() if scenario in HELD else {"0", "1"} if scenario == "partial" else (
            {"1", "2", "3"} if scenario in ("split-no-read", "fail-before") else {"0", "1", "2", "3"})
        _require(type(batch["resolved"]) is dict and set(batch["resolved"]) == expected,
                 "missing or unexpected resolved visit")
        inputs = build["publication_inputs"]
        _require(set(inputs) == ({"before"} if scenario == "held" else {"before", "after"})
                 and ("upgrade_process" in build) == (scenario != "held")
                 and all(map(_sha, inputs.values())) and len(set(inputs.values())) == len(inputs),
                 "different definition observations")
        journal.exercise(scenario, standalone)
    equal(journal.rows, batch["after"], "unstable final status or withheld action")
    equal(build["processes"], journal.steps, "different native process, result, order or grant")
