//! CTR-M5B-006..008. Never derive an existing Case's rule from today's switch.
use super::*;
use crate::t7_oracle::{check_escalate, T7OracleConfig, T7Verdict};
use serde_json::{json, Value};

fn storage(error: sqlx::Error) -> AssistanceError {
    AssistanceError::StorageError(error.to_string())
}

fn denied() -> AssistanceError {
    AssistanceError::DecisionRoutingGuardFailed("decision routing guard failed".into())
}

pub(crate) async fn birth(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<Option<bool>, AssistanceError> {
    sqlx::query_scalar(
        "SELECT b.managed FROM workflow_m5_case_births b
         JOIN workflow_assistance_cases c USING(assistance_case_id,workflow_instance_id,node_visit_id,request_command_id)
         JOIN workflow_instances w USING(workflow_instance_id,domain_id)
         WHERE b.assistance_case_id=$1 AND b.rule_version=1",
    ).bind(case_id).fetch_optional(&mut **tx).await.map_err(storage)
}

async fn legacy_t7(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<(), AssistanceError> {
    let Some(cfg) = T7OracleConfig::from_env() else {
        return Ok(());
    };
    let (node, rounds): (String, i32) = sqlx::query_as(
        "SELECT n.node_key::text,v.visit_number FROM workflow_assistance_cases c
         JOIN workflow_node_visits v USING(workflow_instance_id,node_visit_id)
         JOIN workflow_node_definitions n ON n.node_id=v.node_id WHERE c.assistance_case_id=$1",
    )
    .bind(case_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)?;
    match check_escalate(&cfg, &node, rounds).await {
        T7Verdict::Locked { .. } => Err(AssistanceError::T7EscalationLocked),
        T7Verdict::Allow { .. } => Ok(()),
        T7Verdict::Unavailable(_) => {
            tracing::warn!(case=%case_id,"legacy T7 unavailable, retaining legacy fallback");
            Ok(())
        }
    }
}

#[derive(FromRow)]
struct Routing {
    decision_revision: i32,
    evidence_refs: Value,
    question_draft: Value,
    question_draft_digest: String,
    workflow_state_version: i32,
    designation_epoch: i64,
    recipient: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reference {
    source_type: String,
    id: String,
}

pub(crate) struct ApprovedEscalationDraft {
    pub(super) decision_revision: i32,
    pub(super) draft: QuestionDraft,
    pub(super) draft_digest: String,
    pub(super) evidence_summary: Value,
    pub(super) designation_epoch: i64,
    pub(super) source_versions: Value,
    pub(crate) authority_epoch: i64,
    pub(super) version: i32,
    pub(crate) issued_at: DateTime<Utc>,
    pub(crate) expires_at: DateTime<Utc>,
}

// The read-only path uses a consistent projection snapshot without locking or
// minting authority. On the write path the enclosing transaction owns the domain
// writer, Case, Visit, Owner, and Instance and keeps them through outer commit.
async fn current_proof(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    case_id: Uuid,
    writing: bool,
) -> Result<ApprovedEscalationDraft, AssistanceError> {
    // Pick the latest revision before testing its class; never search backwards
    // for the last approval. The locked Case serializes revision appends.
    let lock = if writing { " FOR SHARE OF r,d" } else { "" };
    let routing: Routing = sqlx::query_as(&format!(
        "SELECT r.decision_revision,r.evidence_refs,r.question_draft,r.question_draft_digest,
                w.workflow_state_version,d.designation_epoch,d.human_principal_id AS recipient
         FROM workflow_decision_routings r
         JOIN workflow_m5_case_births b USING(assistance_case_id,domain_id,workflow_instance_id,node_visit_id)
         JOIN workflow_instances w USING(workflow_instance_id,domain_id)
         JOIN workflow_decision_human_designations d ON d.domain_id=r.domain_id AND d.active
            AND d.human_principal_id::text=r.question_draft->>'recipientDesignationRef'
         WHERE r.assistance_case_id=$1 AND b.managed AND r.created_by_principal_id=$2
           AND r.decision_revision=(SELECT max(decision_revision) FROM workflow_decision_routings WHERE assistance_case_id=$1)
           AND NOT EXISTS (SELECT FROM principals hp WHERE hp.principal_id=d.human_principal_id
                           AND (NOT hp.enabled OR hp.principal_type<>'HUMAN'))
           AND r.classification='PERSONAL_DECISION' AND r.disposition->>'kind'='PERSONAL_DECISION'
           AND r.disposition->>'responsiblePrincipalId'=d.human_principal_id::text
           AND w.current_node_visit_id=b.node_visit_id AND NOT w.cancelled AND w.archived_at IS NULL {lock}"
    )).bind(case_id).bind(actor).fetch_optional(&mut **tx).await.map_err(storage)?.ok_or_else(denied)?;
    verify_evidence(tx, actor, case_id, writing, routing).await
}

/// A successor stays on the original Case and classification revision. Its
/// current version, actual draft, publisher and recipient need a fresh match.
/// This checks facts only. It creates no second escalation or authority.
pub(super) async fn revision_proof(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    case_id: Uuid,
    question_id: Uuid,
    draft: &QuestionDraft,
    refs: &Value,
) -> Result<ApprovedEscalationDraft, AssistanceError> {
    let digest = compute_question_draft_digest(draft).map_err(|_| denied())?;
    let routing = sqlx::query_as::<_, Routing>(
        "SELECT q.source_decision_revision AS decision_revision, $3::jsonb AS evidence_refs,
                $4::jsonb AS question_draft, $5::text AS question_draft_digest,
                w.workflow_state_version, d.designation_epoch, d.human_principal_id AS recipient
         FROM workflow_decision_questions q
         JOIN workflow_m5_case_births b USING(assistance_case_id, domain_id, workflow_instance_id, node_visit_id)
         JOIN workflow_instances w USING(workflow_instance_id, domain_id)
         JOIN workflow_decision_human_designations d ON d.domain_id=q.domain_id
             AND d.human_principal_id=$6 AND d.active
         WHERE q.assistance_case_id=$1 AND q.question_id=$2 AND b.managed
           AND NOT EXISTS (SELECT FROM principals hp WHERE hp.principal_id=d.human_principal_id
                           AND (NOT hp.enabled OR hp.principal_type<>'HUMAN'))
           AND q.source_decision_revision IS NOT NULL AND w.current_node_visit_id=q.node_visit_id
           AND NOT w.cancelled AND w.archived_at IS NULL
         FOR SHARE OF d",
    )
    .bind(case_id)
    .bind(question_id)
    .bind(refs)
    .bind(sqlx::types::Json(draft))
    .bind(digest)
    .bind(draft.recipient_designation_ref)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?
    .ok_or_else(denied)?;
    verify_evidence(tx, actor, case_id, true, routing).await
}

// New publications need genuinely distinguishable alternatives. Preserve
// the ADH convention: DECLINE is a reserved action only if explicitly
// listed. Do not invent it, or retroactively revalidate historical options.
fn publishable_options(options: &[DecisionOption]) -> bool {
    let mut labels = std::collections::HashSet::new();
    validate_options(options).is_ok()
        && options.iter().any(|o| o.option_id != "DECLINE")
        && options.iter().all(|o| {
            o.option_id.trim() == o.option_id
                && labels.insert(o.label.trim())
        })
}

async fn verify_evidence(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    case_id: Uuid,
    writing: bool,
    routing: Routing,
) -> Result<ApprovedEscalationDraft, AssistanceError> {
    let draft: QuestionDraft =
        serde_json::from_value(routing.question_draft).map_err(|_| denied())?;
    if draft.prompt.trim().is_empty()
        || !publishable_options(&draft.options)
        || draft.recipient_designation_ref != routing.recipient
        || compute_question_draft_digest(&draft).map_err(|_| denied())?
            != routing.question_draft_digest
    {
        return Err(denied());
    }
    let refs: Vec<Reference> =
        serde_json::from_value(routing.evidence_refs.clone()).map_err(|_| denied())?;
    if refs.is_empty() {
        return Err(denied());
    }
    let mut seen = std::collections::HashSet::new();
    let mut versions = Vec::with_capacity(refs.len());
    let mut deadline = None;
    for reference in refs {
        if reference.source_type.trim().is_empty()
            || reference.id.trim().is_empty()
            || !seen.insert((reference.source_type.clone(), reference.id.clone()))
        {
            return Err(denied());
        }
        // Membership is necessary but never sufficient. Re-fetch this exact
        // verifier permission and all four independent observations under the
        // domain publication fence. The draft hash has already been recomputed
        // from the actual prompt, recipient, options and consequences above.
        let (edition, until): (Value, Option<DateTime<Utc>>) = sqlx::query_as(
            "SELECT jsonb_build_object('sourceType',s.source_type,'id',s.source_id,
                    'version',s.source_version,'authorityRef',a.authority_ref,
                    'eligibilityEpoch',a.eligibility_epoch,'acceptanceRef',s.acceptance_ref,
                    'attemptResultRef',s.attempt_result_ref,'nonCoverageRef',s.non_coverage_ref,
                    'necessityRef',s.necessity_ref),
                    LEAST(s.expires_at,a.expires_at,proof.deadline)
             FROM workflow_m5_escalation_sources s
             JOIN workflow_m5_escalation_authorities a
               ON a.authority_ref=s.authority_ref AND a.domain_id=s.domain_id
              AND a.assistance_case_id=s.assistance_case_id AND a.node_visit_id=s.node_visit_id
              AND a.workflow_instance_id=s.workflow_instance_id AND a.decision_revision=s.decision_revision
              AND a.verifier_id=s.verified_by AND a.owner_id=s.owner_id
              AND a.source_type=s.source_type AND a.source_id=s.source_id AND a.source_version=s.source_version
              AND a.human_principal_id=s.human_principal_id AND a.designation_epoch=s.designation_epoch
              AND a.workflow_state_version=s.workflow_state_version AND a.question_draft_digest=s.question_draft_digest
              AND NOT a.revoked AND a.valid_from<=clock_timestamp()
             JOIN workflow_m5_epochs g ON g.domain_id=a.domain_id AND g.eligibility_epoch=a.eligibility_epoch
             JOIN principals p ON p.principal_id=a.verifier_id AND p.enabled
             JOIN domain_role_bindings b ON b.principal_id=p.principal_id AND b.domain_id=a.domain_id
                 AND b.enabled AND b.role_key='DOMAIN_MEMBER'
             JOIN workflow_assistance_cases c ON c.assistance_case_id=a.assistance_case_id
              AND c.workflow_instance_id=a.workflow_instance_id AND c.node_visit_id=a.node_visit_id
             JOIN workflow_m5_case_births birth ON birth.assistance_case_id=c.assistance_case_id
              AND birth.request_command_id=c.request_command_id
             JOIN workflow_command_receipts rc ON rc.command_id=c.request_command_id
              AND rc.principal_id=c.requested_by_principal_id AND rc.command_type='REQUEST_WORKFLOW_ASSISTANCE'
              AND rc.receipt_status='COMPLETED' AND rc.response_status BETWEEN 200 AND 299
             JOIN workflow_events ev ON ev.event_id=a.request_event_id AND ev.command_id=rc.command_id
              AND ev.event_type='ASSISTANCE_REQUESTED' AND ev.workflow_instance_id=a.workflow_instance_id
              AND ev.source_node_visit_id=a.node_visit_id AND ev.target_node_visit_id=a.node_visit_id
              AND ev.actor_principal_id=c.requested_by_principal_id
              AND ev.event_data->>'assistanceCaseId'=c.assistance_case_id::text
              AND ev.event_data->>'payloadDigest'=c.request_payload_digest
             JOIN workflow_instances w ON w.workflow_instance_id=a.workflow_instance_id
              AND w.domain_id=a.domain_id AND w.current_context_revision_id=a.context_revision_id
             JOIN workflow_context_revisions ctx ON ctx.workflow_instance_id=w.workflow_instance_id
              AND ctx.context_revision_id=a.context_revision_id
             JOIN LATERAL (
                 SELECT min(f.expires_at) AS deadline
                 FROM (VALUES
                    (s.acceptance_ref,'ACCEPTANCE',c.request_payload_digest,'VERIFY_ORIGINAL_GOAL','GOAL_CONFIRMED'),
                    (s.attempt_result_ref,'ATTEMPT_RESULT',a.question_draft_digest,'EVALUATE_OPTIONS','NO_DELEGABLE_OPTION'),
                    (s.non_coverage_ref,'NON_COVERAGE',ctx.payload_digest,'CHECK_PRIOR_DECISIONS','NO_APPLICABLE_DECISION'),
                    (s.necessity_ref,'NECESSITY',a.question_draft_digest,'CHECK_HUMAN_REQUIREMENT',s.need)
                 ) AS required(id,kind,subject,operation,outcome)
                 JOIN workflow_m5_escalation_facts f ON f.proof_ref=required.id AND f.kind=required.kind
                  AND f.authority_ref=a.authority_ref AND f.domain_id=a.domain_id
                  AND f.subject_digest=required.subject AND f.operation=required.operation AND f.outcome=required.outcome
                  AND NOT f.revoked AND f.valid_from<=clock_timestamp()
                 HAVING count(*)=4
             ) proof ON true
             WHERE s.assistance_case_id=$1 AND s.decision_revision=$2 AND s.source_type=$3 AND s.source_id=$4
               AND s.owner_id=$5 AND s.workflow_state_version=$6 AND s.question_draft_digest=$7
               AND s.human_principal_id=$8 AND s.designation_epoch=$9 AND NOT s.revoked
               AND s.valid_from<=clock_timestamp()
               AND NOT EXISTS (SELECT 1 FROM workflow_m5_escalation_authorities newer
                    WHERE newer.assistance_case_id=a.assistance_case_id AND newer.decision_revision=a.decision_revision
                      AND newer.source_type=a.source_type AND newer.source_id=a.source_id
                      AND newer.source_version>a.source_version)",
        )
        .bind(case_id)
        .bind(routing.decision_revision)
        .bind(&reference.source_type)
        .bind(&reference.id)
        .bind(actor)
        .bind(routing.workflow_state_version)
        .bind(&routing.question_draft_digest)
        .bind(routing.recipient)
        .bind(routing.designation_epoch)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
        .ok_or_else(denied)?;
        if let Some(end) = until {
            deadline = Some(deadline.map_or(end, |old: DateTime<Utc>| old.min(end)));
        }
        versions.push(edition);
    }
    let lock = if writing { " FOR SHARE OF e" } else { "" };
    let (authority_epoch, issued_at): (i64, DateTime<Utc>) = sqlx::query_as(&format!(
        "SELECT e.authority_epoch,clock_timestamp() FROM workflow_m5_epochs e
         JOIN workflow_m5_case_births b USING(domain_id) WHERE b.assistance_case_id=$1 {lock}"
    ))
    .bind(case_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)?;
    let limit = issued_at + Duration::seconds(60);
    let expires_at = deadline.map_or(limit, |end| limit.min(end));
    if issued_at >= expires_at {
        return Err(denied());
    }
    Ok(ApprovedEscalationDraft {
        decision_revision: routing.decision_revision,
        draft,
        draft_digest: routing.question_draft_digest,
        evidence_summary: routing.evidence_refs,
        designation_epoch: routing.designation_epoch,
        version: routing.workflow_state_version,
        source_versions: Value::Array(versions),
        authority_epoch,
        issued_at,
        expires_at,
    })
}

pub(crate) async fn can_escalate(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    case_id: Uuid,
) -> Result<bool, AssistanceError> {
    match birth(tx, case_id).await? {
        None => Ok(false),
        Some(false) => Ok(true),
        Some(true) => match current_proof(tx, actor, case_id, false).await {
            Ok(_) => Ok(true),
            Err(AssistanceError::DecisionRoutingGuardFailed(_)) => Ok(false),
            Err(error) => Err(error),
        },
    }
}

pub(crate) async fn verify_escalation_guard_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    case_id: Uuid,
    payload: &AssistancePayload,
) -> Result<Option<ApprovedEscalationDraft>, AssistanceError> {
    match birth(tx, case_id).await? {
        None => return Err(AssistanceError::UnprovenCaseBirth),
        Some(false) => {
            legacy_t7(tx, case_id).await?;
            return Ok(None);
        }
        Some(true) => {}
    }
    let proof = current_proof(tx, actor, case_id, true).await?;
    let binding = payload
        .supporting_payload
        .as_ref()
        .and_then(|s| s.get("decisionRouting"));
    if binding
        != Some(
            &json!({"decisionRevision":proof.decision_revision,"questionDraftDigest":proof.draft_digest}),
        )
    {
        return Err(denied());
    }
    Ok(Some(proof))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_explicit_choice_is_valid_but_indistinguishable_choices_are_not() {
        let choose = DecisionOption {
            option_id: "approve".into(),
            label: "Publish".into(),
            consequence: "Start publication".into(),
        };
        assert!(publishable_options(std::slice::from_ref(&choose)));
        let mut other = choose.clone();
        other.option_id = "another".into();
        other.label = " Publish ".into();
        assert!(!publishable_options(&[choose.clone(), other.clone()]));
        other.label = "Do not publish".into();
        other.option_id = "DECLINE".into();
        other.consequence = "Keep draft".into();
        assert!(publishable_options(&[choose, other]));
    }
}
