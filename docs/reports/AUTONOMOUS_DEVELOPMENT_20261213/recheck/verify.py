"""Offline Lean 4.19.0 rebuild and comparisons with frozen synthetic outputs."""

import hashlib
import json
import re
import subprocess
import sys
import tempfile
import stat
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PROJECT = ROOT.parents[3]
ALLOWED = {"Classical.choice", "propext", "Quot.sound"}


def require(cond, message):
    if not cond:
        raise ValueError(message)


def sha(blob):
    return hashlib.sha256(blob).hexdigest()


def packed(value):
    return json.dumps(
        value, sort_keys=True, allow_nan=False, separators=(",", ":")
    ).encode()


def proof(exe, root):
    names, files = [], {}
    require(
        {p.name for p in ROOT.glob("*.lean")}
        == {"Paths.lean", "Operational.lean", "Resume.lean", "Projection.lean"},
        "proof inventory",
    )
    for mod, imports, expected in (
        ("Paths", ["Std"], 9),
        ("Operational", ["Std"], 25),
        ("Projection", ["Std"], 8),
        ("Resume", ["Gates", "Transport"], 19),
    ):
        source = (ROOT / (mod + ".lean")).read_bytes()
        text = source.decode()
        require(re.findall(r"^import (.+)$", text, re.M) == imports, "import")
        require(
            not re.search(
                r"\b(sorry|admit|axiom|unsafe|native_decide|implemented_by|extern|run_tac)\b",
                text,
            ),
            "unexpected declaration",
        )
        require(
            not re.search(
                r"^\s*(?:#|macro |elab |opaque |syntax |attribute )", text, re.M
            ),
            "source commands",
        )
        found = [
            mod + "." + key
            for key in re.findall(r"^(?:theorem|lemma) (\w+)", text, re.M)
        ]
        require(len(found) == len(set(found)) == expected, "theorem count")
        names += found
        files[mod] = sha(source)
        (root / (mod + ".lean")).write_bytes(source)
    for mod in ("Gates", "Transport"):
        body = (PROJECT / "formal/development/proofs" / (mod + ".lean")).read_bytes()
        (root / (mod + ".lean")).write_bytes(body)
        files[mod] = sha(body)

    def invoke(*args):
        r = subprocess.run(
            [exe, *args],
            env={"HOME": str(root), "LEAN_PATH": str(root), "PATH": "/usr/bin:/bin"},
            cwd=root,
            capture_output=True,
            text=True,
            timeout=150,
            stdin=subprocess.DEVNULL,
        )
        require(
            r.returncode == 0
            and not r.stderr
            and not re.search(r"(warning|error):", r.stdout),
            "Lean " + (r.stdout + r.stderr)[-800:],
        )
        return r.stdout

    require("version 4.19.0," in invoke("--version"), "version drift")
    for mod in ("Gates", "Transport", "Paths", "Operational", "Resume", "Projection"):
        require(invoke("-o", mod + ".olean", mod + ".lean") == "", "diagnostics")
    imports = "import Paths\nimport Operational\nimport Resume\nimport Projection\n"
    (root / "Audit.lean").write_text(
        imports + "".join("#print axioms " + k + "\n" for k in names)
    )
    log = invoke("Audit.lean")
    checked = {}
    for line in log.splitlines():
        match = re.fullmatch(
            r"'([^']+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])",
            line,
        )
        require(match and match[1] not in checked, "audit format")
        uses = set(match[2].split(", ")) if match[2] else set()
        require(uses <= ALLOWED, "additional assumption")
        checked[match[1]] = sorted(uses)
    require(list(checked) == names, "incomplete audit")
    tables = {
        "paths": (16, "Paths.coded"),
        "queue": (512, "Projection.coded"),
        "resume": (2048, "Resume.coded"),
        "policy": (512, "Operational.coded"),
        "slot": (24, "Operational.selected"),
        "denied": (8, "(fun i => (Operational.deniedBranch i).toNat)"),
        "accept": (16, "Operational.creditCode"),
        "socket": (140, "(fun n => (Operational.fits n).toNat)"),
        "delays": (8, "Operational.waitMs"),
    }
    script = imports + "".join(
        f"#eval (List.range {count}).map {op}\n" for count, op in tables.values()
    )
    (root / "Tables.lean").write_text(script)
    raw = invoke("Tables.lean")
    rows = json.loads("[" + re.sub(r"\]\s+\[", "],[", raw.strip()) + "]")
    vectors = dict(zip(tables, rows, strict=True))
    for key, (count, _) in tables.items():
        xs = vectors[key]
        require(len(xs) == count and all(type(x) is int for x in xs), key)
    return dict(
        lean="4.19.0",
        declarations=len(names),
        sources=files,
        audit=sha(log.encode()),
        dependencies=sorted(set().union(*checked.values())),
    ), vectors


def target():
    folder = PROJECT / "target"
    info = folder.lstat()
    require(
        stat.S_ISDIR(info.st_mode)
        and info.st_uid == os.geteuid()
        and stat.S_IMODE(info.st_mode) == 0o700,
        "expected a private physical target directory",
    )
    return folder


def reference():
    blob = (ROOT / "frozen.json").read_bytes()
    require(
        sha(blob) == "f04b3f527bbdabaaadd8e9b06f060c34d9212260e67c9ca119b859e1ff2a756f",
        "synthetic results drift",
    )
    return json.loads(blob)


def check_paths(work, v):
    from dataclasses import replace

    sys.path.insert(0, str(PROJECT))
    from continuity.bundle import _open
    from continuity.test_engine import Engine, Fixture, install

    require(v["paths"] == [0] * 15 + [1], "component model")
    direct = install(work / "physical")
    link = work / "alias"
    link.symlink_to(work / "physical", target_is_directory=True)
    linked = replace(direct, workspace=link / "workspace", authority=link / "authority")
    require(direct.binding != linked.binding, "enrollment binding")
    for a, b in [
        (linked.workspace, direct.workspace),
        (linked.authority, direct.authority),
    ]:
        require(a.samefile(b), "physical identity")
        try:
            fd = _open(a)
        except OSError:
            pass
        else:
            os.close(fd)
            raise ValueError("followed alias")
        os.close(_open(b))
    # _binding commits to the path spellings. Compare with a freshly
    # bound host on each side and separately exercise the stale grant.
    bad = Engine(linked, Fixture(linked)).enroll()
    stale = Engine(direct, Fixture(linked)).enroll()
    require(stale.status == "DENIED", "alias grant reused")
    require(bad.status == "UNKNOWN", "alias acceptance")
    require(
        not any(direct.workspace.iterdir()) and not any(direct.authority.iterdir()),
        "alias wrote data",
    )
    good = Engine(direct, Fixture(direct)).enroll()
    require(good.status == "ENROLLED", "physical enrollment")
    return [bad.status, stale.status, good.status]


def check_entry(data, v):
    require(
        data["main"] == "3fa7cd8d5d273fcf0ec3d564448cef740ff6498e", "source revision"
    )
    require(
        sha((ROOT / "native_probe.rs").read_bytes()) == data["probe"], "fixture hash"
    )
    require(sha(packed(data["rows"])) == data["observations"], "native rows")
    codes = []
    for index, (row, expected) in enumerate(
        zip(data["rows"], v["denied"], strict=True)
    ):
        require(
            row["mask"] == index and row["deniedControl"] is bool(expected),
            "denial control",
        )
        require(row["sweeps"] == row["newKeys"] == 3, "distinct sweeps")
        pending, intake, wake = row["before"]
        after, same, active, stopped, submitted = row["after"]
        require(
            after == pending == "OWNER_PENDING" and intake == same and submitted == 0,
            "original debt",
        )
        reason = {
            "workflow_state_version_conflict": 2,
            "assistance_status_conflict": 1,
        }[row["adoptError"]]
        codes.append(wake + 2 * intake + 4 * active + 8 * stopped + 16 * reason)
    prior = json.loads((ROOT.parent / "EVIDENCE.json").read_bytes())
    require(
        sha(packed(codes)) == prior["formal"]["comparison"]["tableDigests"]["entry"],
        "entry projection",
    )
    return codes


def compare(work, v):
    data = reference()
    src = (PROJECT / "src/store/postgres/outbox.rs").read_text()
    query = src.split("pub(crate) async fn next_pending_batch(", 1)[1].split('"', 2)[1]
    queue = data["queue"]
    require(
        sha(query.encode()) == queue["sql"] and queue["postgres"] == "160016",
        "merged query",
    )
    require(
        packed(queue["decision"]) == packed(v["queue"]) and queue["rows"] == 248,
        "ordered channels",
    )
    require(v["accept"] == [0] * 15 + [1], "four required checks")
    require(v["socket"] == [int(i < 104) for i in range(140)], "bytes")
    word = "a" * 102 + "中"
    require(
        len(word) == 103 and v["socket"][len(word.encode())] == 0, "byte counterexample"
    )
    probe = (PROJECT / "formal/unattended/isolate.py").read_text()
    require("require(len(os.fsencode(sock)) < 104," in probe, "source cutoff")
    require(
        v["delays"] == [30000, 60000, 300000, 900000] + [3600000] * 4, "recurring delay"
    )
    require(
        v["policy"] == [v["delays"][i // 64] + int(i % 64 == 63) for i in range(512)],
        "preview table",
    )
    require(
        packed(data["decisions"])
        == packed({key: v[key] for key in ["policy", "resume", "slot"]}),
        "Core tables",
    )
    return dict(
        enrollment=check_paths(work, v),
        entry=check_entry(data["entry"], v),
        tables={
            k: {"n": len(vals), "sha256": sha(packed(vals))} for k, vals in v.items()
        },
    )


def main():
    require(
        len(sys.argv) == 2
        and sys.flags.isolated
        and sys.dont_write_bytecode
        and __debug__,
        "python3.11 -IB verify.py /absolute/path/to/lean",
    )
    exe = Path(sys.argv[1])
    require(exe.is_absolute() and exe.is_file(), "Lean binary")
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir=target()) as work:
        info, v = proof(exe, Path(work))
        summary = compare(Path(work), v)
    print(json.dumps(dict(proof=info, comparison=summary), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
