"""Reference-only exchange against pinned Core code in a private laboratory."""

import base64
import json
from pathlib import Path
import re
import shutil

from sources import NODE, stage, native, scratch, obj, PINS, encode, sha, require


def _verify(out, row, length):
    # Recompute the intended reference independently of the exchange. Never
    # add expected coordinates to an unbound response after receipt.
    binding = row["binding"]
    reference = dict(
        artifactId="blog-outline",
        workbenchId=binding,
        sha256=row["hash"],
        rootInstanceId=row["root"],
        rootVisitId=row["visit"],
        version=row["revision"],
        sizeBytes=length,
        mediaType="text/markdown",
    )
    control_bytes = encode(reference)
    require(len(control_bytes) <= 4096, "oversize control reference")
    control = sha(control_bytes)
    coordinate = sha(encode(["oc-coordinate-v1", binding, control]))
    readers = []
    for name in (("review",) if row["withdrawn"] else ("review", "use")):
        receipt = sha(encode([
            "oc-receipt-v1", binding, coordinate, control, name, "reference",
            row["hash"], length, "MATCH", True,
        ]))
        readers.append(dict(
            consumer=name, hash=row["hash"], length=length, status="MATCH", consumed=True,
            binding=binding, coordinate=coordinate, control=control, preflight=True, receipt=receipt,
        ))
    expected = dict(
        hash=row["hash"], length=length, controlBytes=len(control_bytes), bodyOnControl=False,
        foreignRejected=True, partialDenied=True, wrongRootRejected=True, readers=readers,
        binding=binding, coordinate=coordinate, control=control,
        preflightDenied=2 + int(row["withdrawn"]), deniedReads=0, reads=len(readers), nativeRootDenied=1,
    )
    # Exact schema and scalar types, including booleans distinct from counts.
    require(encode(out) == encode(expected), "receiver mismatch")


def transport(data, root_key, visit, revision, *, withdrawn=False, binding=None):
    """Exercise two controlled readers. Only the admitted host supplies binding.

    The host binds the Domain, immutable root and full material commitments
    (including the actual workbench and both readers) before any withdrawal.
    A standalone probe without that basis has a distinct, diagnostic-only key.
    """
    require(type(data) is bytes and data and type(withdrawn) is bool, "invalid fixture")
    require(all(type(v) is str and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.:_-]*", v)
                for v in (root_key, visit, revision)), "invalid source coordinate")
    digest = sha(data)
    if binding is None:
        binding = sha(encode(["oc-unbound-probe-v1", root_key, visit, revision, digest, len(data)]))
    require(type(binding) is str and re.fullmatch(r"[0-9a-f]{64}", binding)
            and binding != "0" * 64, "invalid material binding")
    path = "packages/transport-morphism/src/index.js"
    r, old = PINS["installed"]
    require(obj(r, old, path) is None, "reassess the installed transport")
    with scratch() as tmp:
        files = stage(tmp, "upstream", [path])
        (tmp / "package.json").write_text('{"type":"module"}')
        script = Path(__file__).with_name("material.mjs")
        require(script.is_file() and not script.is_symlink(), "missing isolated reader")
        shutil.copyfile(script, tmp / "material.mjs")
        row = {
            "withdrawn": withdrawn,
            "binding": binding,
            "root": root_key,
            "visit": visit,
            "revision": revision,
            "bytes": base64.b64encode(data).decode(),
            "hash": digest,
        }
        out = native(tmp, [NODE, "material.mjs"], encode(row), sensitive=True)
        _verify(out, row, len(data))
        return dict(
            commit=PINS["upstream"][1],
            module=files[path],
            installedObject=False,
            authority="isolated-grants",
            **out,
        )


if __name__ == "__main__":
    print(json.dumps(transport(b"fixture note", "root", "visit", "v1")))
