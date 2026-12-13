"""Translate native laboratory facts, never production credentials or grants."""

from __future__ import annotations

import sys
from sources import ROOT, encode, require, sha, PREFIX, LINKED

sys.path.insert(0, str(ROOT))
from continuity import decisions as d, evidence as e
from continuity.evidence import ref, Source as S


def root_key(row):
    return ref("root", row["domain"], row["root"])


def principal(name):
    return ref("principal", name)


def context(rows):
    require(
        tuple(r["slot"] for r in rows) in {(0,), (1, 2, 3), (0, 1, 2, 3)}
        and len({(r["domain"], r["owner"]) for r in rows}) == 1
        and len({root_key(r) for r in rows}) == len(rows),
        "not one known population",
    )
    first = rows[0]
    scope = e.Scope(
        ref("lab", first["domain"]), ref("domain", first["domain"]), principal(first["owner"]), 1
    )
    # A fixed clock for the isolated epoch. Wall-clock conditions are not inferred.
    return e.Context(scope, 1000, {s: ref("fixture-issuer", s.value) for s in S})


def bind(ctx, source, root, value):
    return ctx.bind(source, root, value, ctx.now, ctx.now + 60)


def attempt_key(row, identity):
    require(
        identity["baseline"] == row["baseline"] and identity["request"] == row["attempt"],
        "lost pre-delivery join",
    )
    return e.Attempt(
        ref("instance", row["root"]),
        ref("visit", row["visit"]),
        ref("activation", row["intent"]),
        row["baseline"],
        principal(row["assignee"]),
        ref("attempt", row["attempt"]),
        ref("request", identity["request"]),
        ref("handle", identity["handle"]),
        ref("generation", identity["process"]),
        identity["sequence"],
        ref("router", row["attempt"], identity["handle"]),
    )


def birth_and_actions(row):
    """Only for the two laboratory populations with independently checked SQL."""
    pending = row["status"] == "OWNER_PENDING"
    historical = row["birth"] == "unproven"
    require(
        row["status"] in ("OWNER_PENDING", "RESOLVED")
        and row["birth"] in ("legacy", "unproven")
        and row["managed"] is False
        and row["readonly"] == "MISSING_EXECUTE_SCOPE"
        and row["owner_resolve"] is pending
        and type(row["owner_actions"]) is list,
        "unbound case history or scope",
    )
    if historical:
        require(row["rule_version"] is None and row["ingress"] is None, "manufactured birth")
    else:
        require(
            type(row["rule_version"]) is int
            and row["rule_version"] == 1
            and row["ingress"] == "REQUEST_WORKFLOW_ASSISTANCE",
            "unproved legacy classification",
        )
    # Scoped owner display is an observation, never a grant or a human notification.
    # No ordinary submission is permitted on the open visit. Other actions on
    # a later node are outside this assistance projection.
    actions = []
    for item in row["owner_actions"]:
        op = item["operation"]
        require(not pending or op in (*e.Action, "cancel"), "open visit advertised progress")
        if op in tuple(e.Action):
            require(item == dict(operation=op, assistance_case_id=row["case"],
                                 request_validation="REQUIRED_AT_EXECUTION"), "foreign remedy")
            actions.append(e.Action(op))
    expected = (e.Action.RESOLVE,) if pending else ()
    if pending and not historical:
        expected += (e.Action.ESCALATE,)
    require(len(actions) == len(expected) and set(actions) == set(expected), "changed owner actions")
    return (e.Birth.UNKNOWN if historical else e.Birth.LEGACY), expected


def assistance(ctx, row, core, state):
    birth, actions = birth_and_actions(row)
    root = root_key(row)
    k = e.CaseKey(ref("instance", row["root"]), ref("visit", row["visit"]), ref("case", row["case"]))
    attempt = attempt_key(row, core.originals[row["slot"]])
    require(
        row["delivery_sha256"] == sha(encode(core.calls[row["slot"]][0])),
        "prior native delivery receipt differs",
    )
    resolution = None
    if row["resolution"]:
        evidence = row["resume"]
        require(evidence is not None and row["original_active"], "not the reopened visit")

        def pair(op, kind, status, expected):
            actor = principal(op["actor"])
            command = ref("command", op["command"])
            require(op["visit"] == row["visit"], "event visit mismatch")
            receipt = e.Receipt(
                command, kind, actor, op["response"] == expected, k, op["idempotency_sha256"]
            )
            event = e.Event(
                ref("event", op["event"]),
                command,
                e.EventKind(op["type"]),
                k,
                k.visit,
                k.visit,
                actor,
                status,
                op["sequence"],
                op["sequence"],
            )
            return command, actor, receipt, event

        request = pair(row["request"], e.Command.REQUEST, e.CaseStatus.OWNER_PENDING, 201)
        resolve = pair(row["resolution"], e.Command.RESOLVE, e.CaseStatus.RESOLVED, 200)
        resolution = e.Resolution(
            *request,
            *resolve,
            evidence["resolverPrincipalId"] == row["owner"],
            evidence["assistanceCaseId"] == row["case"],
            evidence["resolutionEventSequence"] == row["version"],
        )
    case = e.Case(
        k,
        row["version"],
        e.CaseStatus(row["status"]),
        attempt.activation,
        attempt.executor,
        row["original_active"],
        principal(row["owner"]),
        actions,
        birth,
        row["managed"],
        None,
        row["children"] > 0,
        None,
        resolution=resolution,
    )
    run = e.Execution(
        attempt,
        k,
        row["version"],
        bool(row["delivery_sha256"]),
        state["state"] == "NEEDS_REVIEW",
        state["judgment"] == "run_ended_no_submission",
        state["baseline"] == row["baseline"],
        row["original_due"] and bool(row["resume"]),
        row["current_assignee"] == row["assignee"],
        state["generation"],
        row["case"] not in state["consumed"],
    )

    def ending(label):
        value = {
            "settled": e.End.SETTLED,
            "pending": e.End.PENDING,
            "evicted": e.End.EVICTED,
            "never_existed": e.End.NEVER,
        }.get(label, e.End.UNKNOWN)
        receipt = ref("native-end", attempt, label) if value == e.End.SETTLED else None
        return e.Termination(attempt, value, receipt)

    return d.assistance(
        ctx,
        root,
        k,
        bind(ctx, S.WORKFLOW, root, case),
        attempt=attempt,
        generation=1,
        execution=bind(ctx, S.EXECUTION, root, run),
        ending=bind(ctx, S.TERMINATION, root, ending(state["primary"])),
        alternate=bind(ctx, S.ALTERNATE, root, ending(state["alternate"])),
    )


def manifests(registry):
    return tuple(
        e.Manifest(
            ref("repo", PREFIX),
            i["candidate"],
            ref("path", i["path"]),
            ref("kind", "workbench-project-manifest-v1"),
            ref("bench", i["project"]),
            ref("spec", i["specSha256"]),
            i["fileSha256"],
            i["canonicalSha256"],
        )
        for i in registry["entries"]
    )


def manifest_reads(ctx, root, registry):
    return tuple(
        bind(
            ctx,
            S.MANIFEST,
            root,
            e.ManifestRead(
                m,
                line["objectId"],
                m.commit == LINKED,
                m.canonical_sha256 == line["canonicalSha256"] and m.file_sha256 == line["fileSha256"],
            ),
        )
        for m, line in zip(manifests(registry), registry["entries"], strict=True)
    )


def materials_for(row, bench):
    source = row["submissions"][row["before_submissions"] - 1]
    # Same synthetic material as the authoritative, isolated Svc graph fixture.
    sample = b"fixture note"
    return tuple(
        e.Material(
            ref("visit", source["source_visit"]),
            bench,
            ref("asset", "blog-outline"),
            ref("revision", row["definition_version"]),
            ref("media", "text/markdown"),
            len(sample),
            sha(sample),
            ref("reader", role),
            ref("point", role),
            e.Protocol.REFERENCE,
        )
        for role in ("review", "use")
    )


def material_key(ctx, root, materials):
    require(len(materials) == 2, "incomplete source binding")
    return ref("lab-material-v1", ctx.scope.domain, root, materials)


def collected(ctx, promise, proof):
    key = material_key(ctx, promise.root, promise.materials)
    require(
        proof["binding"] == key
        and proof["deniedReads"] == 0
        and type(proof["deniedReads"]) is int
        and proof["reads"] == len(proof["readers"]) in (1, 2)
        and all(
            x["binding"] == key
            and x["coordinate"] == proof["coordinate"]
            and x["preflight"] is True
            and x["control"] == proof["control"]
            and e.is_ref(x["receipt"])
            for x in proof["readers"]
        ),
        "unbound original receiver",
    )
    return tuple(
        bind(
            ctx,
            S.RECEIVER,
            promise.root,
            e.Delivery(
                m,
                ref("reader", x["consumer"]),
                ref("point", x["consumer"]),
                e.Protocol.REFERENCE,
                x["length"],
                x["hash"],
                ref("retrieve", promise.root, m, x["receipt"], x["control"]),
                ref("consume", promise.root, m, x["receipt"], x["coordinate"]),
                proof["authority"] == "isolated-grants" and proof["foreignRejected"],
                x["status"] == "MATCH",
                x["consumed"],
            ),
        )
        for m, x in zip(promise.materials[: proof["reads"]], proof["readers"], strict=True)
    )


def native_run(call):
    # Core C-024 binds a tagged digest. Ref accepts just the lowercase payload.
    raw = call["payloadHash"]
    require(
        type(raw) is str and raw.startswith("sha256:") and e.is_ref(raw[7:]),
        "invalid native payload hash",
    )
    return e.Run(
        ref("job", call["job"]),
        call["revision"],
        ref("occ", call["occurrence"]),
        ref("run", call["run"]),
        ref("request", call["request"]),
        ref("request", call["idempotency"]),
        raw[7:],
        call["slot"],
    )
