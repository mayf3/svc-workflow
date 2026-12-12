"""Private test partition. No shared grant, write privilege or native case across domains."""

import json
from bindings import context, ref
from recovery import catalog
from sources import require, sha, encode

PAST = {"past", "past-held"}
SPLIT = {"split", "split-held", "split-no-read", *PAST}
ABSENT = {"held", "split-held", "past-held"}
NO_PLATFORM = {"partial", *ABSENT}


def partitions(rows, scenario):
    require(len(rows) == 4 and [r["slot"] for r in rows] == [0, 1, 2, 3], "bad population")
    divided = scenario in SPLIT
    left, other = rows[:1], rows[1:]
    require(
        (left[0]["domain"] != other[0]["domain"]) == divided
        and (left[0]["owner"] != other[0]["owner"]) == divided,
        "wrong domain topology",
    )
    groups = (left, other) if divided else (rows,)
    for group in groups:
        context(group)  # independent validation of the exact single-domain scope
    return groups


def repair_cut(rows, scenario):
    return rows[:1] if scenario in SPLIT else rows


def publication(inventory, signoff, original, call, *, read_authority):
    """Private checker control only.

    Both the checker and the test consumer must have independent permission
    for this one release check. In the negative case there is no read, even
    though the separate SQL observer may establish publication elsewhere.
    Only the approved version's public fixture digest and local coordinates
    are attested here. No foreign identity, case, action or credential.
    """
    if not read_authority:
        return None
    answer = signoff()
    target = catalog(inventory)[1][-1]
    digest = json.loads(target.workflow)["definition"]
    require(
        answer["status"] == "PUBLISHED"
        and answer["definition_sha256"] == digest
        and answer["immutable"]
        and answer["graph_version"] == 10
        and answer["new_instances"] == 0
        and answer["publish_command"],
        "test release cannot be confirmed",
    )
    return dict(
        local=ref(
            "lab-release",
            original["domain"],
            original["owner"],
            original["root"],
            target.key,
            digest,
            sha(encode(call)),
        ),
        definition=digest,
        version=10,
        immutable=answer["immutable"],
    )


def check_isolation(batch):
    x = batch["build"].get("cross_domain")
    if batch["scenario"] not in SPLIT:
        require(not x, "unexpected domain")
        return
    roots = batch["opened"]
    require(
        x["before"] == x["after"] and x["added_receipts"] == len(x["denials"]) == 4,
        "cross-domain attempts mutated the native case",
    )
    for r, denied in zip(roots, x["denials"], strict=True):
        other = roots[1 if r["slot"] == 0 else 0]
        require(
            all(denied[k] == r[k] for k in ("slot", "root", "domain", "owner", "case"))
            and denied["actor"] == other["owner"]
            and denied["actor_domain"] == other["domain"]
            and not denied["detail_visible"]
            and denied["case_response"] == 404
            and denied["response"] == 403
            and denied["error"] == "not_domain_owner",
            "foreign actions or reads accepted",
        )
    version = batch["release"]
    require(
        version["article_enrolled"] == 3
        and version["foreign_publish_response"] == 404
        and version["foreign_publish_error"] == "definition_not_found",
        "foreign publication",
    )
