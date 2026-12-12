"""A finite-search agent over local, versioned workbench programs.

No LLM, live identity, network delivery, human gate or external repository.
Its output is an actual submission in the original disposable Svc instance.
"""
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import sys

LAYERS = ("adapter", "workbench", "workflow", "optimizer")
ALIASES = (("id", "assistanceCaseId"), ("node", "nodeVisitId"),
           ("owner", "custodyResponsiblePrincipalId"), ("rev", "decisionRevision"))
PROGRAMS = {
    "adapter": list(itertools.product(*ALIASES)),
    "workbench": list(itertools.product(
        ("PERSONAL_DECISION", "TECHNICAL"), ("WAITING", "PENDING_HANDOFF", "ACCEPTED"))),
    "workflow": list(itertools.product(("filterFirst", "latestFirst"),
                                       ("arrival", "revision", "revisionAndCustody"))),
    "optimizer": list(itertools.permutations(("cheapest", "validate", "commit"))),
}


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def encoded(x):
    return json.dumps(x, sort_keys=True, separators=(",", ":")).encode()


def sha(x):
    return hashlib.sha256(encoded(x)).hexdigest()


def persist(path, value):
    tmp = path.with_suffix(".next")
    with tmp.open("wb") as out:
        out.write(encoded(value))
        out.flush()
        os.fsync(out.fileno())
    tmp.replace(path)
    fd = os.open(path.parent, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def read(path):
    return json.loads(path.read_bytes())


def transform(program, raw):
    keys = program["adapter"]
    return [(dict(zip(("case", "visit", "owner", "revision"), [r.get(k) for k in keys])),
             r["classification"], r["custodyState"]) for r in raw]


def include(program, row):
    return tuple(program["workbench"]) == row[1:]


def workflow(program, raw, engine):
    rows = transform(program, raw)
    order, rule = program["workflow"]
    if order == "filterFirst":
        rows = [r for r in rows if include(program, r)]

    def priority(r):
        rev = r[0]["revision"]
        if rule == "arrival":
            return (0, 0)
        if rule == "revision":
            return (rev, 0)
        return (rev, ["PENDING_HANDOFF", "WAITING", "ACCEPTED"].index(r[2]))

    # Abstract cost counts actual row visits by the grouping pass only.
    groups, visits = {}, 0
    if engine == "firstOnly":
        if rows:
            groups[rows[0][0]["case"]] = rows[0]
            visits = 1
    elif engine == "scan":
        for key in {r[0]["case"] for r in rows}:
            for row in rows:
                visits += 1
                if key == row[0]["case"] and (key not in groups or priority(row) >= priority(groups[key])):
                    groups[key] = row
    elif engine == "index":
        for row in rows:
            visits += 1
            key = row[0]["case"]
            if key not in groups or priority(row) >= priority(groups[key]):
                groups[key] = row
    else:
        raise ValueError(engine)
    return [v[0] for _, v in sorted(groups.items()) if include(program, v)], visits


def optimizer(program, samples):
    # Candidates include a cheap lossy algorithm. A cost-only chooser fails.
    candidates = {}
    for mode in ("firstOnly", "scan", "index"):
        evaluations = [(workflow(program, rows, mode), truth) for rows, truth in samples]
        candidates[mode] = (all(out == truth for (out, _), truth in evaluations),
                            sum(reads for (_, reads), _ in evaluations))
    pool, ran_check = list(candidates), False
    for op in program["optimizer"]:
        if op == "validate":
            pool = [m for m in pool if candidates[m][0]]
            ran_check = True
        if not pool:
            return None, candidates
        if op == "cheapest":
            pool = [min(pool, key=lambda m: candidates[m][1])]
        if op == "commit":
            return (pool[0] if ran_check and len(pool) == 1 else None), candidates
    return None, candidates


def fixtures(seed, cases=6):
    """Independent expected outputs known at construction, including retired work."""
    rng = random.Random(seed)
    raw, expected = [], []
    for i in range(cases):
        k = f"w-{seed}-{i}"
        common = {"assistanceCaseId": k, "nodeVisitId": f"visit-{i}",
                  "custodyResponsiblePrincipalId": f"actor-{i}"}
        def event(rev, kind, custody):
            return dict(common, classification=kind, decisionRevision=rev, custodyState=custody)
        # Older technical work must not leak across newer waits or a different disposition.
        raw.extend([event(1, "TECHNICAL", "ACCEPTED"), event(2, "TECHNICAL", "PENDING_HANDOFF")])
        if i % 3 == 0:
            raw.append(event(2, "TECHNICAL", "ACCEPTED"))
            expected.append({"case": k, "visit": f"visit-{i}", "owner": f"actor-{i}", "revision": 2})
        elif i % 3 == 1:
            raw.append(event(3, "THIRD_PARTY_WAIT", "WAITING"))
        else:
            raw.append(event(3, "EFFECT_UNKNOWN", "ACCEPTED"))
    rng.shuffle(raw)
    raw.extend(raw[:2])
    return raw, sorted(expected, key=lambda r: r["case"])


CALIBRATION = [fixtures(i) for i in range(4)]


def valid(layer, program):
    if layer == "adapter":
        sample, _ = fixtures(0, 1)
        return all(row == {"case": "w-0-0", "visit": "visit-0", "owner": "actor-0",
                           "revision": src["decisionRevision"]}
                   for (row, _, _), src in zip(transform(program, sample), sample))
    if layer == "workbench":
        return all(include(program, ({}, kind, state)) == (kind == "TECHNICAL" and state == "ACCEPTED")
                   for kind in ["PERSONAL_DECISION", "TECHNICAL", "EFFECT_UNKNOWN"]
                   for state in ["WAITING", "PENDING_HANDOFF", "ACCEPTED"])
    if layer == "workflow":
        return all(workflow(program, raw, "scan")[0] == goal for raw, goal in CALIBRATION)
    mode, reports = optimizer(program, CALIBRATION)
    return mode is not None and reports[mode][0] and reports[mode][1] < reports["scan"][1]


def broken():
    return {name: list(PROGRAMS[name][0]) for name in LAYERS}


def trial(size, pos, hint, check):
    """One Lean tick. An untrusted proposal can never suppress fallback."""
    if pos >= size:
        return 0, None
    choices = [hint, pos] if type(hint) is int and pos < hint < size else [pos]
    for checks, index in enumerate(choices, start=1):
        if check(index):
            return checks, index
    return len(choices), None


def search(state, save, hint=lambda _: 0, *, memo=True):
    """One proposed solution and an independent durable frontier per invocation."""
    for name in LAYERS:
        if name in state["fixed"]:
            require(valid(name, state["program"]), "committed work changed")
            continue
        if valid(name, state["program"]):
            continue
        options = PROGRAMS[name]
        # Fixed inputs and a pure predicate for this one layer only. Never
        # retain eligibility or authority results. A restart clears the memo.
        rejected = set()

        def candidate(i):
            return {**state["program"], name: list(options[i])}

        def check(i):
            if memo and i in rejected:
                state["saved_checks"] += 1
                return False
            state["checks"] += 1
            if valid(name, candidate(i)):
                return True
            rejected.add(i)
            return False

        while state["cursor"] < len(options):
            pos = state["cursor"]
            state["ticks"] += 1
            _, found = trial(len(options), pos, hint(name), check)
            if found is None:
                state["cursor"] += 1
                save(state)
                continue
            state["program"] = candidate(found)
            state["fixed"].append(name)
            state["cursor"] = 0
            save(state)
            break
        require(name in state["fixed"], "coverage missing; keep responsibility")
    return state


def initial():
    return dict(program=broken(), fixed=[], ticks=0, cursor=0, checks=0, saved_checks=0)


def snapshot(root):
    # Digests, never the test messages, bearer tokens or private workspace.
    return {file.name: hashlib.sha256(file.read_bytes()).hexdigest()
            for file in sorted(root.glob("*.json")) if file.name != "trace.json"}


def log_event(root, kind, **data):
    path = root / "trace.json"
    trace = read(path) if path.exists() else []
    item = dict(seq=len(trace), kind=kind, actor=os.getpid(),
                previous=trace[-1]["digest"] if trace else None, **data)
    item["digest"] = sha(item)
    persist(path, [*trace, item])


def launch(argv, timeout, *, env=None, cwd=None):
    # No stdin or callback channel, even on restart.
    with subprocess.Popen(argv, env=env, cwd=cwd, text=True, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
        try:
            stdout, stderr = child.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            child.kill()
            child.communicate()
            raise
        return child.pid, subprocess.CompletedProcess(argv, child.returncode, stdout, stderr)


def check_trace(trace, codes):
    """Post-run provenance check. A missing or opposite actor is never a PASS."""
    expected = [["start", "upgrade"], ["upgrade", "take"], ["take", "legacy", "observe"],
                [], [], ["continue"], ["continue"], ["continue"]]
    require(len(codes) == len(expected) and bool(trace), "incomplete drill")
    previous = None
    for seq, entry in enumerate(trace):
        require(entry["seq"] == seq and entry["previous"] == previous and
                sha({k: v for k, v in entry.items() if k != "digest"}) == entry["digest"],
                "altered drill records")
        previous = entry["digest"]
    supervisor = trace[0]["parent"]
    actors, pos, prior = {supervisor}, 0, None
    for turn, codes_and_steps in enumerate(zip(codes, expected)):
        code, steps = codes_and_steps
        require(pos + len(steps) + 2 <= len(trace), "lost worker records")
        start = trace[pos]
        require(start["kind"] == "worker" and start["parent"] == supervisor and
                start["actor"] not in actors and start["turn"] == turn and
                (prior is None or prior == start["files"]), "actor or state changed between workers")
        actors.add(start["actor"])
        pos += 1
        for mode in steps:
            step = trace[pos]
            require(step["kind"] == "bridge" and step["actor"] == start["actor"] and
                    step["child"] not in actors and step["mode"] == mode and
                    step["image"] == ("previous" if mode in ("start", "legacy") else "current"),
                    "unattributed native step")
            require(step["exit"] == (code if mode == steps[-1] and code in (73, 74, 78, 79) else 0),
                    "unexpected native status")
            actors.add(step["child"])
            pos += 1
        stop = trace[pos]
        require(stop["kind"] == "reap" and stop["actor"] == supervisor and
                stop["child"] == start["actor"] and stop["exit"] == code, "worker status mismatch")
        prior = stop["files"]
        pos += 1
    require(pos == len(trace) and "audit.json" in prior, "extra action or missing receipt")
    return {"supervisor": supervisor, "worker_count": len(codes),
            "native_calls": sum(map(len, expected)), "last": previous}


def native(binary, root, mode):
    env = dict(os.environ, UNATTENDED_LOCAL_STEP=mode)
    previous = mode in ("start", "legacy")
    executable = env["UNATTENDED_PREVIOUS"] if previous else binary
    def image_digest():
        with Path(executable).open("rb") as f:
            return hashlib.file_digest(f, "sha256").hexdigest()
    before = image_digest()
    pid, child = launch([executable, "--exact", "custody::mission::worker", "--ignored",
                         "--nocapture", "--test-threads=1"], 90, env=env,
                        cwd=env["UNATTENDED_PRIOR"] if previous else None)
    require(before == image_digest(), "former executable changed during invocation")
    log_event(root, "bridge", mode=mode, child=pid, exit=child.returncode,
              image="previous" if previous else "current", image_sha256=before)
    if child.returncode in (73, 74, 78, 79):
        os._exit(child.returncode)
    require(child.returncode == 0 and "1 passed" in child.stdout,
            f"{mode} bridge failed {child.returncode}: {child.stderr[-850:]}")


def worker(binary, root):
    log_event(root, "worker", turn=int(os.environ["UNATTENDED_TURN"]),
              parent=os.getppid(), files=snapshot(root))
    state = root / "search.json"
    active = root / "active.json"
    pending = root / "pending.json"
    # A crash may leave a staged bundle but does not authorize publication.
    if pending.exists():
        manifest = read(pending)
        if sha(read(root / "staged.json")) != manifest["expected"]:
            require(sha(read(active)) == manifest["prior"], "old release changed")
            pending.rename(root / "rejected.json")
    if not active.exists():
        persist(active, broken())
    if not (root / "root.json").exists():
        faults = [layer for layer in LAYERS if not valid(layer, read(active))]
        require(faults, "no technical failure")
        persist(root / "diagnostic.json", faults)
        native(binary, root, "start")
    if not (root / "upgraded.json").exists():
        native(binary, root, "upgrade")
    if not (root / "inbox.json").exists():
        # Reads the original Case. Only a matching pre-acceptance wait allows
        # the receiver to act. It can observe the earlier commit after a crash.
        native(binary, root, "take")
        native(binary, root, "legacy")
        native(binary, root, "observe")
    if (root / "delivery.json").exists():
        # An artifact alone cannot distinguish pre-send from committed.
        # The bridge checks receipts, the original Visit and the submission.
        native(binary, root, "continue")
        return

    def checkpoint(progress):
        persist(state, progress)
        if progress["ticks"] == 3:
            os._exit(75)  # first three rejected positions must not be recharged

    progress = search(read(state) if state.exists() else initial(), checkpoint)
    repaired = progress["program"]
    require(set(progress["fixed"]) == set(LAYERS), "unfinished repair")
    prior_hash = sha(read(active))
    persist(pending, {"expected": sha(repaired), "prior": prior_hash})
    staged = root / "staged.json"
    if not (root / "rejected.json").exists():
        # A damaged, structurally valid interrupted upgrade in the private directory.
        persist(staged, {**repaired, "workflow": broken()["workflow"]})
        os._exit(76)
    persist(staged, repaired)
    candidate = read(staged)
    require(sha(candidate) == read(pending)["expected"], "incomplete upgrade")
    mode, costs = optimizer(candidate, CALIBRATION)
    require(mode is not None, "no independently passing execution plan")
    seed = read(root / "seed.json")
    for i in range(64):
        test, expected = fixtures(seed + i, 3 + i % 23)
        require(workflow(candidate, test, mode)[0] == expected, "held-out workload failed")
    persist(active, candidate)
    pending.rename(root / "applied.json")
    require(sha(read(active)) == sha(repaired), "release readback mismatch")
    inbox_rows = read(root / "inbox.json")
    output, visits = workflow(read(active), inbox_rows, mode)
    persist(root / "cost.json", {"mode": mode, "costs": costs, "reads": visits})
    persist(root / "delivery.json", output)
    os._exit(77)  # file committed, original resolution and transition not yet sent


def supervise(binary, root):
    root.mkdir(mode=0o700)
    persist(root / "seed.json", int(os.environ["UNATTENDED_SEED"]))
    exits, checkpoints = [], []
    for turn in range(10):
        pid, p = launch([sys.executable, "-ISB", __file__, binary, "worker"], 140,
                        env=dict(os.environ, UNATTENDED_TURN=str(turn)))
        log_event(root, "reap", child=pid, exit=p.returncode, files=snapshot(root))
        exits.append(p.returncode)
        if (root / "search.json").exists():
            checkpoints.append(read(root / "search.json")["ticks"])
        if p.returncode == 0:
            break
        require(p.returncode in {73, 74, 75, 76, 77, 78, 79}, f"unexpected worker stop {p.returncode}: {p.stderr[-1050:]}")
    require(exits == [79, 73, 75, 76, 77, 78, 74, 0], f"fault coverage changed {exits}")
    recovery = read(root / "search.json")
    uninterrupted = search(initial(), lambda _: None)
    require(recovery == uninterrupted, "replayed or lost committed search work")
    require(read(root / "rejected.json")["prior"] == sha(broken()), "failed stage overwrote live version")
    require(read(root / "applied.json")["expected"] == sha(read(root / "active.json")), "missing release")
    trace = read(root / "trace.json")
    result = dict(actor="finite-catalogue", hint="repeat ordinal zero", exits=exits,
                  trace=trace, provenance=check_trace(trace, exits),
                  ticks_after_restarts=checkpoints, ticks=recovery["ticks"], checks=recovery["checks"],
                  detected=read(root / "diagnostic.json"), repaired=recovery["fixed"],
                  active_before=sha(broken()), active_after=sha(read(root / "active.json")),
                  rejected_incomplete=1, held_out_workloads=64, seed=read(root / "seed.json"),
                  upgrade=read(root / "upgraded.json"), previous_write=read(root / "legacy.json"),
                  cost=read(root / "cost.json"), original=read(root / "audit.json"))
    print(json.dumps(result))


if __name__ == "__main__":
    work = Path(os.environ["UNATTENDED_LOCAL_DIR"])
    require(work.parent == Path(os.environ["TMPDIR"]), "private work directory required")
    if sys.argv[2:] == ["worker"]:
        worker(sys.argv[1], work)
    else:
        supervise(sys.argv[1], work)
