"""Run the installed scheduler against its disposable test job store."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile

HERE = Path(__file__).resolve().parent
CORE = Path(os.environ.get("CORE_SOURCE", Path.home() / "workspace/project/dsh-agent-core"))
APP = Path(os.environ.get("CORE_INSTALL", Path.home() / ".local/libexec/agent-core/app-g11-s4-b5-dffd80236-r8"))
REV = "dffd802369f0633bc8bf09211989dc9526dac576"


def pin():
    env = dict(PATH="/usr/bin:/bin", GIT_OPTIONAL_LOCKS="0", GIT_ALLOW_PROTOCOL="", GIT_NO_LAZY_FETCH="1")
    paths = ["packages/scheduler/src", "packages/scheduler/test/self-service/harness.js"]
    items = sp.check_output(["git", "-C", CORE, "ls-tree", "-r", REV, "--", *paths],
                            env=env, text=True, timeout=10).splitlines()
    hashes = {}
    for line in items:
        header, name = line.split("\t")
        source = (APP / name).read_bytes()
        blob = hashlib.sha1(f"blob {len(source)}\0".encode() + source).hexdigest()
        if header.split()[2] != blob:
            raise ValueError(f"code drift in {name}")
        hashes[name] = hashlib.sha256(source).hexdigest()
    if not all(key in hashes for key in [paths[-1], paths[0]+"/self-service/access.js", paths[0]+"/store.js"]):
        raise ValueError("missing scheduler input")
    return hashes


def main():
    os.umask(0o077)
    files = pin()
    node = shutil.which("node")
    policy = """(version 1)
(allow default)
(deny network*)
(deny file-write*)
(allow file-write* (subpath (param "WORK")) (literal "/dev/null"))
(deny file-read* (subpath (param "REAL")))
"""
    with tempfile.TemporaryDirectory() as tmp:
        home = str(Path(tmp).resolve())
        env = dict(PATH="/usr/bin:/bin", HOME=home, TMPDIR=home, LC_ALL="C")
        raw = sp.check_output(["/usr/bin/sandbox-exec", "-D", "WORK="+home, "-D",
                               "REAL="+str(Path.home() / ".local/services"), "-p", policy, node,
                               HERE/"scheduler.mjs", APP/"packages/scheduler"],
                              env=env, cwd=home, timeout=30)
    if pin() != files:
        raise RuntimeError("installed inputs changed")
    print(json.dumps({"rev":REV, "moduleHashes":files,
                      "probeSha256":hashlib.sha256((HERE/"scheduler.mjs").read_bytes()).hexdigest(),
                      "observation":json.loads(raw)}, indent=2))


if __name__ == "__main__":
    main()
