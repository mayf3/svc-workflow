"""Differential of the two pinned Router readers on disposable crash states."""

import hashlib, json, os, posixpath, re, shutil, subprocess, tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOME = Path.home()
INSTALL = Path(os.getenv("CORE_INSTALL", HOME / ".local/libexec/agent-core/app-g11-s4-b5-dffd80236-r8"))
OLD = Path(os.getenv("CORE_SOURCE", HOME / "workspace/project/dsh-agent-core"))
NEW = Path(os.getenv("CORE_MAIN", HERE / "upstream/core.git"))
PINS = {
    "installed": (OLD, "dffd802369f0633bc8bf09211989dc9526dac576"),
    "upstream": (NEW, "7a778a2ee8a24c5e09cba26d4b95b3a0e8076e87"),
}
NODE = Path(os.getenv("CORE_NODE", "/usr/local/libexec/agent-core/node-runtime/bin/node"))
POLICY = """(version 1)
(allow default)
(deny network*)
(deny file-write*)
(allow file-write* (subpath (param "WORK")) (literal "/dev/null"))
(deny file-read* (subpath (param "REAL")))"""


def sha(b):
    return hashlib.sha256(b).hexdigest()


def stage(root, label, entries):
    source, rev = PINS[label]
    pins = {}

    def cp(path):
        if not path.startswith("packages/") or ".." in path:
            raise ValueError("non-package dependency")
        if path in pins:
            return
        raw = subprocess.check_output(
            ["git", "--no-optional-locks", "-C", source, "show", rev + ":" + path],
            env=dict(
                PATH="/usr/bin:/bin",
                GIT_NO_LAZY_FETCH="1",
                GIT_ALLOW_PROTOCOL="",
                GIT_TERMINAL_PROMPT="0",
            ),
            timeout=12,
        )
        if label == "installed" and (INSTALL / path).read_bytes() != raw:
            raise ValueError("installed drift")
        pins[path] = sha(raw)
        out = root / label / path
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(raw)
        for name in re.findall(r"""(?:from |import )['"](\.[^'"]+\.js)['"]""", raw.decode()):
            cp(posixpath.normpath(posixpath.join(posixpath.dirname(path), name)))

    for name in entries:
        cp(name)
    (root / label / "package.json").write_text('{"type":"module"}')
    return dict(head=rev, modules=pins)


def run():
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder).resolve()
        paths = [
            "packages/agent-router/src/reconciliation/store.js",
            "packages/workflow-execution/src/owner-assistance-resume-engine.js",
        ]
        modules = {k: stage(root, k, paths) for k in PINS}
        script = HERE / "archive.mjs"
        shutil.copyfile(script, root / script.name)
        raw = subprocess.check_output(
            [
                "/usr/bin/sandbox-exec",
                "-D",
                "WORK=" + str(root),
                "-D",
                "REAL=" + str(HOME / ".local/services"),
                "-p",
                POLICY,
                NODE,
                script.name,
            ],
            cwd=root,
            env=dict(PATH="/usr/bin:/bin", HOME=folder, TMPDIR=folder),
            timeout=30,
            stdin=subprocess.DEVNULL,
        )
        return dict(
            modules=modules,
            script=sha(script.read_bytes()),
            runtime=sha(NODE.read_bytes()),
            scenarios=json.loads(raw),
        )


if __name__ == "__main__":
    print(json.dumps(run(), indent=2))
