"""Private differential. Invoke with the pinned CORE_MAIN and python -B."""

import base64
import copy
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
OLD = "e6a56b1d4a4ab5600c1fec2c78bf8691e5ef8b81"
MODULE = "packages/transport-morphism/src/index.js"
MODULE_SHA = "4251eb8c6c8af82c3c0ea37d524a8496df1778b957047062137739933508af50"
RUN = ("root-A", "visit-A", "v1")
DATA = b"fixture note"


def check(ok):
    if not ok:
        raise RuntimeError("isolated transport regression")


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def denied(action):
    try:
        action()
    except RuntimeError as err:
        check(str(err) in {"receiver mismatch", "invalid material binding", "isolated check failed"})
        return
    raise RuntimeError("unexpected grant")


def fixture(binding, withdrawn):
    return dict(
        root=RUN[0],
        visit=RUN[1],
        revision=RUN[2],
        binding=binding,
        withdrawn=withdrawn,
        hash=sha(DATA),
        bytes=base64.b64encode(DATA).decode(),
    )


def validate(report, binding, coords, data, withdrawn=False):
    root, visit, version = coords
    ref = dict(
        workbenchId=binding,
        artifactId="blog-outline",
        mediaType="text/markdown",
        rootInstanceId=root,
        rootVisitId=visit,
        version=version,
        sha256=sha(data),
        sizeBytes=len(data),
    )
    control = sha(encode(ref))
    coordinate = sha(encode(["oc-coordinate-v1", binding, control]))
    check(report["controlBytes"] == len(encode(ref)) <= 4096 and report["module"] == MODULE_SHA)
    check(
        report["binding"] == binding
        and report["control"] == control
        and report["coordinate"] == coordinate
    )
    check(report["nativeRootDenied"] == 1 and report["deniedReads"] == 0)
    check(report["preflightDenied"] == 2 + int(withdrawn) and report["reads"] == 2 - int(withdrawn))
    check(report["foreignRejected"] and report["partialDenied"] and report["wrongRootRejected"])
    check(not report["bodyOnControl"] and not report["installedObject"])
    names = ["review"] if withdrawn else ["review", "use"]
    check([r["consumer"] for r in report["readers"]] == names)
    for name, reader in zip(names, report["readers"], strict=True):
        receipt = sha(
            encode(
                [
                    "oc-receipt-v1",
                    binding,
                    coordinate,
                    control,
                    name,
                    "reference",
                    sha(data),
                    len(data),
                    "MATCH",
                    True,
                ]
            )
        )
        check(
            reader
            == dict(
                binding=binding,
                coordinate=coordinate,
                control=control,
                hash=sha(data),
                length=len(data),
                consumed=True,
                preflight=True,
                consumer=name,
                status="MATCH",
                receipt=receipt,
            )
        )
    for marker in (data, base64.b64encode(data), root.encode(), visit.encode(), version.encode()):
        check(marker not in encode(report))


# The observer is injected into a disposable copy of the caller. The native
# module is staged unchanged, and each measured successful report must equal
# the corresponding report from the uninstrumented script.
COUNTER = """
import {writeFileSync as saveCounts} from 'node:fs'
const counts = {attempts:0,returned:0,rootDenied:0}
process.on('exit', () => saveCounts('counts.json', JSON.stringify(counts)))
"""
OBSERVER = """
const actualGet = ex.getArtifact
ex.getArtifact = (...args) => {
  counts.attempts++
  try {
    const response = actualGet(...args)
    counts.returned++
    return response
  } catch(e) {
    if (e.code === 'ROOT_MISMATCH') counts.rootDenied++
    throw e
  }
}
"""
CHANGE = """
const actualPut = ex.putArtifact
ex.putArtifact = (...args) => {
  const ref = actualPut(...args)
  const entry = ex.entries.get(ref.sha256)
  CHANGE
  return ref
}
"""


def count_reads(src, caller, request, expected, mutation=None):
    pattern = r"const ex\s*=\s*createArtifactExchange\(\{now:\(\)=>now\}\)"
    hook = OBSERVER + (CHANGE.replace("CHANGE", mutation) if mutation else "")
    code, n = re.subn(pattern, lambda hit: hit[0] + "\n" + hook, caller)
    check(n == 1)
    code = COUNTER + code
    with src.scratch() as tmp:
        check(tmp.parent == Path(tempfile.gettempdir()).resolve())
        check(src.stage(tmp, "upstream", [MODULE])[MODULE] == MODULE_SHA)
        (tmp / "package.json").write_text('{"type":"module"}')
        (tmp / "material.mjs").write_text(code)
        result = subprocess.run(
            src.sandbox(tmp, src.NODE, "material.mjs"),
            env=src.env(tmp),
            cwd=tmp,
            input=encode(request),
            timeout=30,
            capture_output=True,
            check=False,
        )
        counts = json.loads((tmp / "counts.json").read_bytes())
        check(sha((tmp / MODULE).read_bytes()) == MODULE_SHA)
        if expected is None:
            check(result.returncode != 0 and not result.stdout and not result.stderr)
            check(counts["returned"] == 0)
        else:
            check(result.returncode == 0 and not result.stderr)
            check(encode(json.loads(result.stdout)) == encode(expected))
        return counts


def raw(report):
    return {
        k: v for k, v in report.items() if k not in {"authority", "module", "commit", "installedObject"}
    }


def compare(src, old, current, old_dir, binding):
    before = (old_dir / "material.mjs").read_text()
    after = (HERE / "material.mjs").read_text()
    summary = []
    for withdrawn in (False, True):
        reference = old.transport(DATA, *RUN, withdrawn=withdrawn)
        changed = current.transport(DATA, *RUN, withdrawn=withdrawn, binding=binding)
        validate(changed, binding, RUN, DATA, withdrawn)
        request = fixture(binding, withdrawn)
        first = count_reads(
            src, before, {k: v for k, v in request.items() if k != "binding"}, raw(reference)
        )
        last = count_reads(src, after, request, raw(changed))
        eligible = 1 if withdrawn else 2
        check(first == dict(attempts=5, returned=4, rootDenied=1))
        check(last == dict(attempts=eligible + 1, returned=eligible, rootDenied=1))
        summary.append(
            dict(
                eligible=eligible,
                legacy=first,
                current=last,
                refused=changed["preflightDenied"],
                unauthorizedReturns=changed["deniedReads"],
            )
        )
    return summary


def replay_checks(current, binding):
    request = fixture(binding, False)
    original = raw(current.transport(DATA, *RUN, binding=binding))
    for key in (
        "binding",
        "coordinate",
        "control",
        "reads",
        "deniedReads",
        "preflightDenied",
        "nativeRootDenied",
    ):
        changed = dict(original, **{key: "unexpected"})
        denied(lambda row=changed: current._verify(row, request, len(DATA)))
    for key in (
        "binding",
        "coordinate",
        "control",
        "receipt",
        "consumer",
        "preflight",
        "consumed",
        "hash",
    ):
        changed = copy.deepcopy(original)
        changed["readers"][1][key] = False if key in ("preflight", "consumed") else "unexpected"
        denied(lambda row=changed: current._verify(row, request, len(DATA)))
    for key in ("binding", "root", "visit", "revision"):
        replaced = dict(request, **{key: "f" * 64})
        denied(lambda row=replaced: current._verify(original, row, len(DATA)))
    for key, value in (
        ("deniedReads", False),
        ("body", "forbidden"),
        ("readers", original["readers"][:1]),
    ):
        changed = dict(original, **{key: value})
        denied(lambda row=changed: current._verify(row, request, len(DATA)))
    swapped = copy.deepcopy(original)
    swapped["readers"][1]["receipt"] = swapped["readers"][0]["receipt"]
    denied(lambda: current._verify(swapped, request, len(DATA)))
    withdrawn = raw(current.transport(DATA, *RUN, withdrawn=True, binding=binding))
    check(withdrawn["readers"] == original["readers"][:1])
    with patch.object(current, "native", return_value=original):
        denied(lambda: current.transport(DATA, "root-B", *RUN[1:], binding=binding))
        denied(lambda: current.transport(DATA, *RUN, withdrawn=True, binding=binding))
    with patch.object(current, "native", return_value=withdrawn):
        denied(lambda: current.transport(DATA, *RUN, binding=binding))
    for bad in ("a" * 63, "F" * 64, "0" * 64, "x" * 64, 1, b"body"):
        denied(lambda value=bad: current.transport(DATA, *RUN, binding=value))


def run(old_dir):
    for name in ("archive.py", "sources.py", "material.py", "material.mjs"):
        data = subprocess.check_output(
            ["git", "--no-optional-locks", "-C", HERE, "show", OLD + ":formal/continuity/" + name],
            stdin=subprocess.DEVNULL,
            timeout=10,
            env=dict(
                PATH="/usr/bin:/bin",
                GIT_ALLOW_PROTOCOL="",
                GIT_NO_LAZY_FETCH="1",
                GIT_TERMINAL_PROMPT="0",
            ),
        )
        (old_dir / name).write_bytes(data)
    sys.path.insert(0, str(old_dir))
    import sources as src

    old = load("old_transport", old_dir / "material.py")
    current = load("new_transport", HERE / "material.py")
    binding = sha(encode(["synthetic", "domain-A", "bench-A"]))
    alias = sha(encode(["synthetic", "domain-B", "bench-A"]))
    other = sha(encode(["synthetic", "domain-A", "bench-B"]))
    old_report = old.transport(DATA, *RUN)
    coords = (RUN, ("root-B", RUN[1], RUN[2]), (RUN[0], "visit-B", RUN[2]), (*RUN[:2], "v2"))
    check(all(old_report == old.transport(DATA, *key) for key in coords[1:]))
    reports = []
    for b, key, value in [(binding, c, DATA) for c in coords] + [
        (alias, RUN, DATA),
        (other, RUN, DATA),
        (binding, RUN, b"another note"),
    ]:
        result = current.transport(value, *key, binding=b)
        validate(result, b, key, value)
        reports.append(result)
    for key in ("binding", "control", "coordinate"):
        check(len({r[key] for r in reports}) == (3 if key == "binding" else len(reports)))
    check(len({i["receipt"] for r in reports for i in r["readers"]}) == 2 * len(reports))
    probe = current.transport(DATA, *RUN)
    probe_key = sha(encode(["oc-unbound-probe-v1", *RUN, sha(DATA), len(DATA)]))
    validate(probe, probe_key, RUN, DATA)
    replay_checks(current, binding)
    counters = compare(src, old, current, old_dir, binding)
    changes = [
        obj + "." + key + " = 'different'"
        for obj in ("ref", "entry")
        for key in (
            "rootInstanceId",
            "rootVisitId",
            "workbenchId",
            "version",
            "artifactId",
            "mediaType",
            "sizeBytes",
        )
    ]
    changes.extend(
        [
            "ref.body = 'forbidden'",
            "entry.bytes = Buffer.from('different')",
            "entry.expiresAt = '2026-03-01T00:00:00Z'",
            "ref.sha256 = '0'.repeat(64)",
        ]
    )
    for mutation in changes:
        count_reads(src, (HERE / "material.mjs").read_text(), fixture(binding, False), None, mutation)
    # Inputs that should fail before any fetch must yield neither output nor diagnostics.
    malformed = [
        dict(fixture(binding, False), **{key: value})
        for key, value in (
            ("root", "r" * 4096),
            ("binding", "A" * 64),
            ("hash", "0" * 64),
            ("withdrawn", "false"),
        )
    ]
    for case in malformed:
        hits = count_reads(src, (HERE / "material.mjs").read_text(), case, None)
        check(hits == dict(attempts=0, returned=0, rootDenied=0))
    return dict(
        legacyCommit=OLD,
        legacyDigest=sha(encode(old_report)),
        aliases=len(coords),
        source=src.PINS["upstream"][1],
        originalModule=MODULE_SHA,
        reads=counters,
        distinctCoordinates=len(reports),
        distinctReceipts=2 * len(reports),
        rejectedMutations=len(changes),
        silentRejections=len(malformed),
        rejectedReplays=True,
        unboundProbe=True,
        candidate={n: sha((HERE / n).read_bytes()) for n in ("material.py", "material.mjs")},
    )


if __name__ == "__main__":
    os.umask(0o077)
    sys.dont_write_bytecode = True
    with tempfile.TemporaryDirectory(prefix="oc-differential-") as folder:
        tempfile.tempdir = str(Path(folder).resolve(strict=True))
        print(json.dumps(run(Path(tempfile.tempdir)), sort_keys=True))
