"""Cross-check the declared registry, Git objects and the actual two generators."""

import json
import shutil
import sys
from sources import (
    WB,
    IT,
    OLD_WB,
    OPS_WB,
    HEAD_WB,
    HEAD_IT,
    LINKED,
    PREFIX,
    HERE,
    TOOL,
    PROJECTS,
    NODE,
    native,
    scratch,
    fetch,
    sha,
    obj,
    require,
    encode,
)


def registry():
    directory = "inventory/declared/"
    validator = fetch(IT, HEAD_IT, "scripts/ops_inventory/validate.py")
    services = fetch(IT, HEAD_IT, directory + "services.json")
    routes = fetch(IT, HEAD_IT, directory + "routes.json")
    tool = fetch(WB, HEAD_WB, TOOL)
    lines = []
    updated = []
    with scratch() as root:
        (root / "provisioner.mjs").write_bytes(tool)
        shutil.copyfile(HERE / "manifests.mjs", root / "manifests.mjs")
        for name, old in zip(PROJECTS, (OLD_WB, OPS_WB), strict=True):
            path = "projects/" + name
            (row,) = [
                r
                for r in json.loads(services)["services"]
                if r["resource_id"] == "service:workbench-" + name
            ]
            require(row["deployment_manifest"] == PREFIX + old + ":" + path, "declaration drift")
            require(not obj(WB, old, path), "negative control no longer missing")
            ref = fetch(WB, HEAD_WB, path + "/itops-fragments.json")
            fix = json.loads(ref)["serviceEntry"]
            target = path + "/workbench.manifest.json"
            require(
                fix["deployment_manifest"] == PREFIX + LINKED + ":" + target, "new declaration drift"
            )
            target_meta = obj(WB, LINKED, target)
            require(target_meta[:2] == ["100644", "blob"], "need a regular file")
            material = fetch(WB, LINKED, target)
            require(material == fetch(WB, HEAD_WB, target), "content changed")
            root_dir = root / name
            root_dir.mkdir()
            spec = fetch(WB, HEAD_WB, path + "/workbench.spec.json")
            (root_dir / "workbench.spec.json").write_bytes(spec)
            (root_dir / "workbench.manifest.json").write_bytes(material)
            lines.append(
                dict(
                    project=name,
                    declared=old,
                    missing=True,
                    candidate=LINKED,
                    path=target,
                    objectId=target_meta[2],
                    fileSha256=sha(material),
                    specSha256=sha(spec),
                    fragmentSha256=sha(ref),
                )
            )
            updated.append(
                dict(resource_id=row["resource_id"], deployment_manifest=fix["deployment_manifest"])
            )
        actual = native(root, [NODE, "manifests.mjs"])
        for item in lines:
            spec = actual[item["project"]]
            require(spec["fileSha256"] == item["fileSha256"], "hash mismatch")
            item.update(spec)
        # Run only the native workbench-specific validation. The validator sees
        # registry objects in a local pipe, with no service or production access.
        (root / "validate.py").write_bytes(validator)
        code = """
import json,runpy,sys
gate=runpy.run_path('validate.py')['check_workbench_registry']
m=json.load(sys.stdin)
s,r=m["services"],m["routes"]
updates={x["resource_id"]:x["deployment_manifest"] for x in m["updates"]}
before=gate(s,r)
for entry in s:
    if entry["resource_id"] in updates:entry["deployment_manifest"]=updates[entry["resource_id"]]
after=gate(s,r)
for entry in s:
    if entry["resource_id"] in updates:entry["deployment_manifest"]=""
print(json.dumps([len(before),len(after),len(gate(s,r))]))
"""
        counts = native(
            root,
            [sys.executable, "-IB", "-c", code],
            encode(
                {
                    "services": json.loads(services)["services"],
                    "routes": json.loads(routes)["routes"],
                    "updates": updated,
                }
            ),
            sensitive=True,
        )
        require(counts == [0, 0, 2], "unexpected IT registry differential")
        return dict(
            it=HEAD_IT,
            workbench=HEAD_WB,
            validationErrors=counts,
            sourceHashes=dict(
                validator=sha(validator), services=sha(services), routes=sha(routes), generator=sha(tool)
            ),
            entries=lines,
        )


if __name__ == "__main__":
    print(json.dumps(registry(), indent=2))
