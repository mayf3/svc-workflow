//! Receipt-bound projections for CTR-ADH-004/005 and Core CTR-HG-005.
//! The caller checks access and owns the transaction. No lookup mints a fact.
use super::*;

pub(super) fn incomplete_gate() -> ApiError {
    ApiError::service_unavailable("service_unavailable", "human gate evidence is incomplete")
}

// A second request may refer to the same winning decision. Its own channel,
// time and proof must never replace those of the original verified message.
// receivedAt is Svc's recorded receipt of that request. The JTI fingerprint
// refers to its verified authority record without returning the proof or JTI.
pub(super) async fn load_verified_answer_by_receipt(
    tx: &mut Transaction<'_, Postgres>,
    question: Uuid,
    request: Uuid,
    receipt: Uuid,
) -> Result<VerifiedHumanAnswerEnvelope, ApiError> {
    sqlx::query_as(
        "SELECT 1::smallint AS version, a.verification_receipt_id, q.escalation_event_id,
                q.assistance_case_id, q.domain_id, q.workflow_instance_id, q.node_visit_id,
                a.human_principal_id, a.source_message_id, a.channel,
                winner.created_at AS received_at, a.verified_at,
                'sha256:' || encode(sha256(convert_to(a.verifier_authority_jti,'UTF8')), 'hex')
                    AS verifier_authority_ref,
                winner.outcome AS verification_result
         FROM workflow_decision_questions q
         JOIN workflow_decision_answers a ON a.question_id = q.question_id
         JOIN workflow_decision_question_revisions rev
           ON rev.question_id = a.question_id AND rev.source_revision = a.source_revision
          AND rev.designated_human_principal_id = a.human_principal_id
         JOIN workflow_decision_answer_requests r
           ON r.question_id = a.question_id AND r.source_revision = a.source_revision
          AND r.verification_receipt_id = a.verification_receipt_id AND r.outcome = 'VERIFIED'
          AND r.human_principal_id = a.human_principal_id AND r.answer_digest = a.answer_digest
         JOIN workflow_decision_answer_requests winner
           ON winner.question_id = a.question_id AND winner.request_id = a.winning_request_id
          AND winner.verification_receipt_id = a.verification_receipt_id AND winner.outcome = 'VERIFIED'
          AND winner.source_revision = a.source_revision AND winner.answer_digest = a.answer_digest
          AND winner.human_principal_id = a.human_principal_id
          AND winner.channel = a.channel AND winner.source_message_id = a.source_message_id
          AND winner.verifier_authority_jti = a.verifier_authority_jti
         WHERE q.question_id = $1 AND r.request_id = $2 AND a.verification_receipt_id = $3
           AND btrim(a.verifier_authority_jti) <> '' AND btrim(a.source_message_id) <> ''
           AND btrim(a.channel) <> ''",
    )
    .bind(question)
    .bind(request)
    .bind(receipt)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage_err)?
    .ok_or_else(incomplete_gate)
}

// An independent resolution may legitimately have no link. A recorded link
// that fails its receipt/Event joins is an evidence error, not a pending case.
// Only the writer can supply its own still-processing command before commit.
pub(super) async fn load_resolution_link(
    tx: &mut Transaction<'_, Postgres>,
    case: Uuid,
    question: Uuid,
    receipt: Uuid,
    writing_command: Option<Uuid>,
) -> Result<Option<HumanGateResolutionLinkView>, ApiError> {
    let link = sqlx::query_as(
        "SELECT 1::smallint AS version, l.verification_receipt_id, q.escalation_event_id,
                q.assistance_case_id, q.domain_id, q.workflow_instance_id, q.node_visit_id,
                e.event_id AS resolution_event_id, e.command_id AS resolution_command_id,
                e.actor_principal_id AS resolver_principal_id,
                e.event_sequence AS resolution_event_sequence,
                e.new_workflow_state_version AS workflow_state_version
         FROM workflow_decision_resolution_links l
         JOIN workflow_decision_questions q
           ON q.question_id = l.question_id AND q.assistance_case_id = l.assistance_case_id
         JOIN workflow_decision_answers a
           ON a.question_id = q.question_id AND a.verification_receipt_id = l.verification_receipt_id
         JOIN workflow_assistance_cases c
           ON c.assistance_case_id = q.assistance_case_id AND c.status = 'RESOLVED'
          AND c.workflow_instance_id = q.workflow_instance_id AND c.node_visit_id = q.node_visit_id
          AND c.resolution_command_id = l.resolve_command_id
          AND c.resolved_by_principal_id = l.resolved_by_principal_id
         JOIN workflow_instances wi
           ON wi.workflow_instance_id = q.workflow_instance_id AND wi.domain_id = q.domain_id
         JOIN workflow_events e
           ON e.event_id = l.resolve_event_id AND e.command_id = l.resolve_command_id
          AND e.workflow_instance_id = q.workflow_instance_id
          AND e.source_node_visit_id = q.node_visit_id AND e.target_node_visit_id = q.node_visit_id
          AND e.actor_principal_id = l.resolved_by_principal_id AND e.event_type = 'ASSISTANCE_RESOLVED'
          AND e.event_data->>'assistanceCaseId' = q.assistance_case_id::text
          AND e.event_data->>'newStatus' = 'RESOLVED'
          AND e.event_sequence <= wi.workflow_state_version
         JOIN workflow_command_receipts cmd
           ON cmd.command_id = l.resolve_command_id AND cmd.principal_id = l.resolved_by_principal_id
          AND cmd.command_type = 'RESOLVE_WORKFLOW_ASSISTANCE'
          AND ((cmd.receipt_status = 'COMPLETED' AND cmd.response_status = 200)
            OR (cmd.command_id = $4 AND cmd.receipt_status = 'PROCESSING'))
         WHERE l.assistance_case_id = $1 AND l.question_id = $2 AND l.verification_receipt_id = $3",
    )
    .bind(case)
    .bind(question)
    .bind(receipt)
    .bind(writing_command)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage_err)?;
    if link.is_none() {
        let recorded: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM workflow_decision_resolution_links
             WHERE question_id = $1 AND verification_receipt_id = $2)",
        )
        .bind(question)
        .bind(receipt)
        .fetch_one(&mut **tx)
        .await
        .map_err(storage_err)?;
        if recorded {
            return Err(incomplete_gate());
        }
    }
    Ok(link)
}
