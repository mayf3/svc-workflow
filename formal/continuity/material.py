"""Reference-only exchange against the pinned main code. Never a live transport."""

import base64
import json
import shutil
from sources import HERE, NODE, stage, native, scratch, obj, PINS, encode, sha, require


def transport(data, root_key, visit, revision, *, withdrawn=False):
    path = "packages/transport-morphism/src/index.js"
    r, old = PINS["installed"]
    require(obj(r, old, path) is None, "reassess the installed transport")
    with scratch() as tmp:
        files = stage(tmp, "upstream", [path])
        (tmp / "package.json").write_text('{"type":"module"}')
        shutil.copyfile(HERE / "material.mjs", tmp / "material.mjs")
        row = {
            "withdrawn": withdrawn,
            "root": root_key,
            "visit": visit,
            "revision": revision,
            "bytes": base64.b64encode(data).decode(),
            "hash": sha(data),
        }
        out = native(tmp, [NODE, "material.mjs"], encode(row), sensitive=True)
        require(
            out["hash"] == row["hash"]
            and out["length"] == len(data)
            and [r["consumer"] for r in out["readers"]]
            == (["review"] if withdrawn else ["review", "use"])
            and all(r["hash"] == row["hash"] and r["consumed"] for r in out["readers"]),
            "receiver mismatch",
        )
        return dict(
            commit=PINS["upstream"][1],
            module=files[path],
            installedObject=False,
            authority="isolated-grants",
            **out,
        )


if __name__ == "__main__":
    print(json.dumps(transport(b"fixture note", "root", "visit", "v1")))
