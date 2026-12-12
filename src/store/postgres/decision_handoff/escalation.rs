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

// Enter the same serialization domain as the configuration and invalidation
// writers *before* taking business locks. Scope is rechecked on locked facts.
pub(crate) async fn lock_instance_domain(
    tx: &mut Transaction<'_, Postgres>,
    instance: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT workflow_m5_writer(domain_id) FROM workflow_instances WHERE workflow_instance_id=$1")
        .bind(instance).execute(&mut **tx).await?;
    Ok(())
}

pub(crate) async fn lock_case_domain(
    tx: &mut Transaction<'_, Postgres>,
    case_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT workflow_m5_writer(w.domain_id) FROM workflow_assistance_cases c
         JOIN workflow_instances w USING(workflow_instance_id) WHERE c.assistance_case_id=$1",
    )
    .bind(case_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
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
           AND r.classification='PERSONAL_DECISION' AND r.disposition->>'kind'='PERSONAL_DECISION'
           AND r.disposition->>'responsiblePrincipalId'=d.human_principal_id::text
           AND w.current_node_visit_id=b.node_visit_id AND NOT w.cancelled AND w.archived_at IS NULL {lock}"
    )).bind(case_id).bind(actor).fetch_optional(&mut **tx).await.map_err(storage)?.ok_or_else(denied)?;
    let draft: QuestionDraft =
        serde_json::from_value(routing.question_draft).map_err(|_| denied())?;
    if draft.prompt.trim().is_empty()
        || validate_options(&draft.options).is_err()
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
        // Source rows are independently published, sealed per R and revision,
        // revocable under the same domain barrier and never derived from the DTO.
        let (version,until):(i64,Option<DateTime<Utc>>)=sqlx::query_as(
            "SELECT s.source_version,s.expires_at FROM workflow_m5_escalation_sources s
             JOIN principals p ON p.principal_id=s.verified_by AND p.enabled
             JOIN domain_role_bindings b ON b.principal_id=p.principal_id AND b.domain_id=s.domain_id
                 AND b.enabled AND b.role_key='DOMAIN_MEMBER'
             WHERE s.assistance_case_id=$1 AND s.decision_revision=$2 AND s.source_type=$3 AND s.source_id=$4
               AND s.owner_id=$5 AND s.workflow_state_version=$6 AND s.question_draft_digest=$7
               AND s.human_principal_id=$8 AND s.designation_epoch=$9 AND NOT s.revoked
               AND s.valid_from<=clock_timestamp()",
        ).bind(case_id).bind(routing.decision_revision).bind(&reference.source_type).bind(&reference.id)
          .bind(actor).bind(routing.workflow_state_version).bind(&routing.question_draft_digest)
          .bind(routing.recipient).bind(routing.designation_epoch)
          .fetch_optional(&mut **tx).await.map_err(storage)?.ok_or_else(denied)?;
        if let Some(end) = until {
            deadline = Some(deadline.map_or(end, |old: DateTime<Utc>| old.min(end)));
        }
        versions
            .push(json!({"sourceType":reference.source_type,"id":reference.id,"version":version}));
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
        None => {
            return Err(AssistanceError::StorageError(
                "unproven assistance birth".into(),
            ))
        }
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
