"""Offline test builds. Archives contain only files from this Svc Git store."""
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / "target"
BASE = "906e4e99a471b1241ba7c21e1b3cb41cf2c4551b"
OLD = "f30d1bd33dcd2c5e32b31b49a468e7304893318f"
ADH = "49_assistance_decision_handoff_v1"
OWNER = "46_owner_obligations"
T7_PROBE = "m5_t7_execution_probe"
SUITES = ["01_migration_tests", "25_workflow_assistance", "26_workflow_assistance_http",
          "37_assistance_a_max_limit", OWNER, ADH, "m5_assistance", "m5_publication",
          "m5_delegation", "m5_repair"]
# Old test harness with only private DSN/loopback adaptations. Source,
# contracts and migrations for the comparison come from BASE itself.
SOCKET_FIXTURES = "a41d5e8f50d15e00152b54d5f107ae145a39160a"
SOCKET_FILES = ["tests/17_workflow_runtime/http/e2e/server.rs", "tests/37_authoring_loop_e2e.rs",
                "tests/authorized_actions_r4/preservation.rs", "tests/authorized_actions_r4/support.rs"]
COMPAT = ["17_workflow_runtime", "37_authoring_loop_e2e", "45_workflow_prerequisites",
          "47_owner_node_reference_authoring", "67_authorized_actions_r4"]
PAIRED = [f"tests/{ADH}.rs", "tests/decision_handoff/custody.rs", "tests/decision_handoff/mission.rs",
          "tests/decision_handoff/rollout.rs",
          "tests/m5_assistance/source.rs", "tests/owner_obligations/support.rs", "tests/common/mod.rs"]


def setup():
    os.umask(0o077)
    if WORK.is_symlink():
        raise RuntimeError("expected local target")
    for sub in ["bin", "log", "tmp", "home"]:
        (WORK / sub).mkdir(exist_ok=True, parents=True)
    os.environ.update(GIT_OPTIONAL_LOCKS="0", GIT_NO_LAZY_FETCH="1", GIT_ALLOW_PROTOCOL="", GIT_TERMINAL_PROMPT="0")


def git(*args):
    return sp.check_output(["git", *args], cwd=ROOT)


def archive(rev, dst):
    content = git("archive", rev, "Cargo.lock", "Cargo.toml", "build.rs", "src", "tests",
                  "migrations", "docs/specs", "docs/evidence/human-executor-normalization-v2/exact-17-plan.tsv")
    with tarfile.open(fileobj=io.BytesIO(content)) as tar:
        if any(not (item.isfile() or item.isdir()) for item in tar):
            raise RuntimeError("expected regular project inputs")
        tar.extractall(dst, filter="data")


def build(folder, label, tests, *, lib=False):
    tool = Path(sp.check_output(["rustup", "which", "cargo"], text=True).strip()).parent
    cache = Path(os.getenv("SVC_TEST_CARGO_CACHE", WORK / "cargo")).resolve()
    if not (cache / "registry").is_dir() or not cache.is_relative_to(WORK):
        raise RuntimeError("populate target/cargo with the cached registry before this offline build")
    env = dict(PATH=f"{tool}:/usr/bin:/bin:/usr/sbin:/sbin",
               HOME=str(WORK / "home"), TMPDIR=str(WORK / "tmp"), CARGO_HOME=str(cache),
               GIT_CEILING_DIRECTORIES=str(WORK), GIT_OPTIONAL_LOCKS="0", GIT_NO_LAZY_FETCH="1",
               GIT_ALLOW_PROTOCOL="", GIT_TERMINAL_PROMPT="0", CARGO_NET_OFFLINE="true",
               CARGO_TARGET_DIR=str(WORK / ("rust" if folder == ROOT else "rust_" + label)),
               CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_DEV_DEBUG="0",
               CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="5", SQLX_OFFLINE="true")
    args = [tool / "cargo", "test", "--frozen", "--offline", "--no-run", "--message-format=json"]
    if lib:
        args.append("--lib")
    for t in tests:
        args.extend(["--test", t])
    run = sp.run(args, cwd=folder, env=env, capture_output=True, timeout=1200)
    (WORK / "log" / f"{label}.cargo").write_bytes(run.stderr + run.stdout)
    run.check_returncode()
    records = {}
    for msg in map(json.loads, run.stdout.splitlines()):
        if msg["reason"] != "compiler-artifact" or not msg["profile"]["test"] or not msg.get("executable"):
            continue
        module = "lib" if msg["target"]["kind"] == ["lib"] else msg["target"]["name"]
        if module not in [*tests, "lib"]:
            continue
        dest = WORK / "bin" / f"{label}_{module}"
        shutil.copy2(msg["executable"], dest)
        records[module] = hashlib.sha256(dest.read_bytes()).hexdigest()
    if set(records) != set(tests) | ({"lib"} if lib else set()):
        raise RuntimeError("missing compiled tests")
    return records


def apply_adapters(folder):
    # Preserve the old test driver inputs even in a fresh public checkout.
    patch = (ROOT / "formal/unattended/fixtures/pg43.patch").read_bytes()
    if hashlib.sha256(patch).hexdigest() != "102446c46abd1d215e848c7a69f5af6ce14d67747aa94ed1bf13ad71b1f0b11b":
        raise RuntimeError("changed private PG adapters")
    sp.run(["git", "apply", "--no-index", "--unidiff-zero", "-"], input=patch, check=True,
           cwd=folder, env=dict(os.environ, GIT_CEILING_DIRECTORIES=str(WORK)))
    hashes = {f: hashlib.sha256((folder / f).read_bytes()).hexdigest() for f in SOCKET_FILES}
    if list(hashes.values()) != [
        "c1140650625204a31440015f9a8a6f4baad27b1c5d1eb154ee79d7068125ecec",
        "177882d62395da551f4e6c1533e59a2a411b9d8d2d223fda56b600e9da1597a0",
        "2c66b845ca1d9e2a76ea969225bc71be1f1f03ecdf89b4ff7b575cdaa410c841",
        "0754015299db1ded39922603f7d80ac91e281832bcdc3da3cd15887d31d60b9d",
    ]:
        raise RuntimeError("historical adapters differ from " + SOCKET_FIXTURES)
    return hashes


def reference():
    with tempfile.TemporaryDirectory(dir=WORK, prefix="base-") as tmp:
        folder = Path(tmp)
        archive(BASE, folder)
        for f in PAIRED:
            (folder / f).parent.mkdir(exist_ok=True)
            shutil.copyfile(ROOT / f, folder / f)
        apply_adapters(folder)
        return build(folder, "base", [ADH, OWNER, *COMPAT], lib=True)


def candidate():
    return build(ROOT, "new", [*SUITES, *COMPAT, T7_PROBE], lib=True)


if __name__ == "__main__":
    setup()
    for which in (sys.argv[1:] or ["base", "new"]):
        print(json.dumps({"base": reference, "new": candidate}[which]()), flush=True)
