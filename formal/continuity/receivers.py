"""Recreate each fixture delivery from its local immutable source, outside the worker."""

from functools import lru_cache

from bindings import context, manifests, material_key, materials_for, root_key
from material import transport
from sources import encode, require, sha


@lru_cache(maxsize=32)
def replay(root, visit, revision, binding, lost):
    # Private replay on a new in-memory exchange. Never retry the worker's store.
    # Cache only immutable bytes, only for the fixed negative controls in this process.
    return encode(transport(b"fixture note", root, visit, revision, binding=binding, withdrawn=lost))


def receive_key(group, inventory):
    member = next((r for r in group if r["slot"] == 1), group[0])
    slot = member["slot"]
    require(slot in (0, 1), "no fixture source")
    context_key = context(group)
    workbench = manifests(inventory)[1 if slot == 0 else 0].workbench
    demand = materials_for(member, workbench)
    binding = material_key(context_key, root_key(member), demand)
    edge = member["submissions"][member["before_submissions"] - 1]
    return member["root"], edge["source_visit"], member["definition_version"], binding


def compare_delivery(report, group, inventory, lost):
    coords = receive_key(group, inventory)
    require(encode(report) == replay(*coords, lost), "different provider or receiver proof")
    return coords[-1]


def coordinates(group, inventory, lost):
    root, visit, version, binding = receive_key(group, inventory)
    control = sha(
        encode(
            dict(
                artifactId="blog-outline",
                workbenchId=binding,
                sha256=sha(b"fixture note"),
                rootInstanceId=root,
                rootVisitId=visit,
                version=version,
                sizeBytes=len(b"fixture note"),
                mediaType="text/markdown",
            )
        )
    )
    return dict(
        material=binding,
        coordinate=sha(encode(["oc-coordinate-v1", binding, control])),
        exchange=sha(replay(root, visit, version, binding, lost)),
    )
