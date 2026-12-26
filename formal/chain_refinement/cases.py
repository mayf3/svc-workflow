"""Generated positive and single-fault negative controls. No service or live input."""

from copy import deepcopy
import json
from uuid import UUID


def uid(n):
    return str(UUID(int=n))


def example(offset=0):
    def key(index):
        return uid(index + offset)

    tm = "2001-01-01T00:00:02.000000001Z"
    read_at = "2001-01-01T00:00:03Z"
    domain, workflow, visit, case, person, owner, author, request, receipt = map(key, range(1, 10))
    q = dict(domainId=domain, workflowInstanceId=workflow, nodeVisitId=visit, assistanceCaseId=case,
             escalationEventId=key(23))
    events, submissions = [], []
    schedule = [
        ("INSTANCE_CREATED", "CREATE_WORKFLOW_INSTANCE"),
        ("ASSISTANCE_REQUESTED", "REQUEST_WORKFLOW_ASSISTANCE"),
        ("ASSISTANCE_ESCALATED_TO_HUMAN", "ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN"),
        ("ASSISTANCE_RESOLVED", "RESOLVE_WORKFLOW_ASSISTANCE"),
    ] + [("WORKFLOW_TRANSITION_COMMITTED", "EXECUTE_WORKFLOW_TRANSITION")] * 4
    steps = ["outline_ready", "candidate_ready", "approved_for_publish", "content_completed"]
    node = visit
    for n, (kind, action) in enumerate(schedule, start=1):
        actor = author if n in (1, 7) else owner
        target = key(40 + n) if n > 4 else visit
        submission = key(50 + n) if n > 4 else None
        events.append(dict(event_id=key(20+n), event_sequence=n, version=n, old_workflow_state_version=n-1,
                           command_id=key(30+n), event_type=kind, command_type=action, domain_id=domain,
                           transition_effect="ADVANCE" if n > 4 else None,
                           reported_effect="ADVANCE" if n > 4 else None,
                           transition_key=steps[n-5] if n > 4 else None,
                           principal_id=actor, actor_principal_id=actor, response_status=200,
                           receipt_status="COMPLETED", workflow_instance_id=workflow,
                           source_node_visit_id=node if n > 1 else None, target_node_visit_id=target,
                           submission_id=submission, created_by_principal_id=author))
        if n > 4:
            submissions.append(dict(visit=node, submission=submission, version=n, step=steps[n-5],
                                    role="author" if n == 7 else "owner", judgment="business_commitment_observed"))
        node = target

    answer = dict(domain_id=domain, workflow_instance_id=workflow, node_visit_id=visit,
                  assistance_case_id=case, question_id=key(23), source_revision=1, request_id=request,
                  channel="personal_workbench", source_message_id="test-message", answer_digest="a"*64)
    winner = dict(**answer, sub=person, reference="test-confirmation")
    token = dict(iss="auth-service", aud="svc-workflow", principal_type="human")
    endpoint = dict(domain_id=domain, owner=owner, epoch=5)
    anchor = dict(escalationEventSequence=3, escalationAt=tm)
    return dict(
        instance=workflow, events=events, sessionHuman=person,
        local=dict(**answer, human_principal_id=person, verification_receipt_id=receipt,
                   status="verified", action="CHOOSE", option_id="A", receipt_protocol="hg005-v1",
                   outbound_sends=1, escalation_json=json.dumps(anchor)),
        question=dict(questionId=key(23), sourceRevision=1, classification="PERSONAL_DECISION",
                      options=[dict(optionId="A"), dict(optionId="DECLINE")], verifiedAt=read_at,
                      humanGateEscalation=dict(**q, **anchor, caseStatus="HUMAN_REQUIRED", version=1,
                                               workflowStateVersion=3, domainOwnerPrincipalId=owner,
                                               recipientHumanPrincipalId=person)),
        auth=dict(**winner, **token, lifetime=40, token_use="decision_confirmation"),
        humanReader=dict(**token, sub=person, token_use="workflow_decision_human", lifetime=50,
                         scope="workflow.decision.answer workflow.decision.read"),
        winner=winner, m5=dict(eligibilityEpoch=5, designationEpoch=7,
                               requestCommandId=key(32), requestEventId=key(22)),
        verified=dict(questionId=key(23), requestId=request, answerDigest=answer["answer_digest"],
                      status="VERIFIED", sourceRevision=1, verifiedHumanAnswer=dict(
                          **q, humanPrincipalId=person, sourceMessageId="test-message", verifiedAt=read_at,
                          channel="personal_workbench", receivedAt=read_at, verificationReceiptId=receipt,
                          version=1, verificationResult="VERIFIED", verifierAuthorityRef="test-confirmation")),
        link=dict(**q, verificationReceiptId=receipt, version=1, resolutionCommandId=key(34),
                  resolutionEventId=key(24), resolverPrincipalId=owner, resolutionEventSequence=4,
                  workflowStateVersion=4),
        resolutionRow=dict(event_sequence=4, new_workflow_state_version=4, resolve_event_id=key(24),
                           resolve_command_id=key(34), request_command_id=key(32), resolved_by_principal_id=owner),
        fences=[endpoint, endpoint.copy()], submissions=submissions,
        wec=dict(dispatchIntentId=key(61), workflowInstanceId=workflow, nodeVisitId=visit, assistanceCaseId=case,
                 ownerPrincipalId=owner, requesterPrincipalId=owner, resolverPrincipalId=owner,
                 activationState="ACTIVE", ingress="assignee", reason=None, lastAttemptId=None,
                 workflowStateVersion=4, requestEventSequence=2, resolutionEventSequence=4))


def trials():
    first, sibling = example(), example(100)
    yield "original", first, True
    yield "sibling", sibling, True
    rows = first["events"]
    for index, row in enumerate(rows):
        alt = deepcopy(first)
        del alt["events"][index]
        yield f"omitted-row-{index}", alt, False
        alt = deepcopy(first)
        alt["events"][index] = sibling["events"][index]
        yield f"foreign-row-{index}", alt, False
        for field in row:
            alt = deepcopy(first)
            del alt["events"][index][field]
            yield f"missing-{index}-{field}", alt, False
        for field, change in {
            "old_workflow_state_version": index+1, "version": index+2, "event_sequence": index,
            "domain_id": uid(700), "workflow_instance_id": uid(701), "command_type": "FAKE",
            "event_type": "OTHER", "receipt_status": "PROCESSING", "response_status": 409,
            "actor_principal_id": uid(702), "principal_id": uid(703), "target_node_visit_id": None,
            "submission_id": uid(704), "source_node_visit_id": uid(705), "created_by_principal_id": uid(706),
            "event_id": rows[index-1]["event_id"], "command_id": rows[index-1]["command_id"],
        }.items():
            alt = deepcopy(first)
            alt["events"][index][field] = change
            yield f"changed-{index}-{field}", alt, False
        for column in ("transition_effect", "reported_effect"):
            for effect in ("RETURN", "TERMINATE", None if index >= 4 else "ADVANCE"):
                alt = deepcopy(first)
                alt["events"][index][column] = effect
                yield f"wrong-{index}-{column}-{effect}", alt, False
        for key in ("review_rework", rows[4 + (index + 1) % 4]["transition_key"]):
            alt = deepcopy(first)
            alt["events"][index]["transition_key"] = key
            yield f"wrong-{index}-transition-key-{key}", alt, False
        for other in range(index):
            alt = deepcopy(first)
            alt["events"][index], alt["events"][other] = rows[other], row
            yield f"swapped-{index}-{other}", alt, False
    for position, effect, key in ((5, "TERMINATE", "produce_escalate"),
                                  (6, "RETURN", "review_rework"), (7, "TERMINATE", "dist_escalate")):
        alt = deepcopy(first)
        alt["events"][position].update(transition_effect=effect, reported_effect=effect, transition_key=key)
        yield f"alternative-edge-{key}", alt, False
    for key in first:
        alt = deepcopy(first)
        alt[key] = sibling[key]
        yield "replaced-" + key, alt, False
    for path, change in [
        ("question.sourceRevision", 2), ("question.humanGateEscalation.escalationEventSequence", 4),
        ("question.humanGateEscalation.version", True), ("question.humanGateEscalation.caseStatus", "RESOLVED"),
        ("winner.source_revision", 2), ("winner.answer_digest", "b"*64), ("winner.request_id", uid(790)),
        ("auth.token_use", "machine"), ("auth.lifetime", 121), ("local.outbound_sends", 2),
        ("local.option_id", "DECLINE"), ("local.action", "DECLINE"), ("local.escalation_json", "{}"),
        ("verified.verifiedHumanAnswer.receivedAt", "2001-01-01T00:00:02.000000000Z"),
        ("verified.verifiedHumanAnswer.verificationReceiptId", uid(791)),
        ("link.verificationReceiptId", uid(792)), ("link.resolverPrincipalId", uid(793)),
        ("link.resolutionEventSequence", 3), ("resolutionRow.resolve_event_id", uid(794)),
        ("resolutionRow.request_command_id", uid(795)), ("resolutionRow.resolve_command_id", uid(796)),
        ("wec.ingress", "execution_policy"), ("wec.lastAttemptId", uid(797)), ("wec.requestEventSequence", 1),
        ("m5.eligibilityEpoch", 4), ("m5.requestEventId", uid(798)),
    ]:
        alt = deepcopy(first)
        target = alt
        *keys, last = path.split(".")
        for name in keys:
            target = target[name]
        target[last] = change
        yield "changed-" + path, alt, False
    alt = deepcopy(first)
    alt["fences"][1]["epoch"] += 1
    yield "eligibility-revoked-and-restored", alt, False
    alt = deepcopy(first)
    alt["events"] = rows + rows[-1:]
    yield "repeated-final-transition", alt, False
    alt = deepcopy(first)
    alt["events"][1]["event_id"] = uid(22).upper().replace("00000000-", "ABCDEF00-")
    alt["m5"]["requestEventId"] = alt["events"][1]["event_id"]
    yield "noncanonical-event-id", alt, False
    alt = deepcopy(first)
    del alt["winner"]["reference"]
    del alt["auth"]["reference"]
    yield "two-missing-references", alt, False
