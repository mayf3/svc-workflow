//! CTR-OF-004: single-publish, one-way revocation and replay for
//! independently approved M5 escalation source editions.
//!
//! Runs under the existing domain publication barrier in the original lock
//! order. All checks are performed inside the main-database transaction and
//! no business command, Event, question, witness or notification is created.

use super::{compute_question_draft_digest, validate_options, QuestionDraft};
use crate::domain::definition::digest::compute_json_digest;
use crate::domain::workflow_instance::escalation_import::{
    EscalationImportError, ImportDisposition, ImportJobPolicy, ImportReceipt, Observation,
    Original, PublishInput, PublishApproval, RevokeInput, RevokeApproval,
};
use crate::store::postgres::publication;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use uuid::Uuid;

fn storage(error: sqlx::Error) -> EscalationImportError {
    EscalationImportError::StorageError(error.to_string())
}

fn internal(message: &str) -> EscalationImportError {
    EscalationImportError::InternalConsistency(message.to_string())
}

#[derive(FromRow)]
struct LoginFacts {
    database_name: String,
    session_role_name: String,
    current_role_name: String,
}

async fn verify_login_identity(
    tx: &mut Transaction<'_, Postgres>,
    policy: &ImportJobPolicy,
    approval_database: &str,
    approval_role: &str,
) -> Result<(), EscalationImportError> {
    let facts: LoginFacts = sqlx::query_as(
        "SELECT current_database()::text AS database_name,
                session_user::text AS session_role_name,
                current_user::text AS current_role_name",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)?;
    if facts.session_role_name != facts.current_role_name {
        return Err(EscalationImportError::IdentityMismatch(
            "session_user must equal current_user".into(),
        ));
    }
    if facts.database_name != policy.database || facts.database_name != approval_database {
        return Err(EscalationImportError::IdentityMismatch(
            "connected database differs from the protected job policy or approval".into(),
        ));
    }
    if facts.current_role_name != policy.role || facts.current_role_name != approval_role {
        return Err(EscalationImportError::IdentityMismatch(
            "connected role differs from the protected job policy or approval".into(),
        ));
    }
    Ok(())
}

#[derive(FromRow, Clone)]
struct ImportRow {
    authority_ref: Uuid,
    domain_id: Uuid,
    source_version: i64,
    approval_digest: String,
    original_digest: String,
    disposition: String,
    disposition_at: DateTime<Utc>,
}

fn receipt_from_row(
    row: &ImportRow,
    expires_at: DateTime<Utc>,
    now: DateTime<Utc>,
    replayed: bool,
) -> Result<ImportReceipt, EscalationImportError> {
    let disposition = ImportDisposition::parse(&row.disposition)
        .ok_or_else(|| internal("unknown stored import disposition"))?;
    Ok(ImportReceipt {
        authority_ref: row.authority_ref,
        domain_id: row.domain_id,
        source_version: row.source_version,
        approval_digest: row.approval_digest.clone(),
        original_digest: row.original_digest.clone(),
        disposition,
        disposition_at: row.disposition_at,
        revoked: disposition == ImportDisposition::Revoked,
        expired: now >= expires_at,
        replayed,
    })
}

async fn load_import_for_update(
    tx: &mut Transaction<'_, Postgres>,
    authority_ref: Uuid,
) -> Result<Option<ImportRow>, EscalationImportError> {
    sqlx::query_as::<_, ImportRow>(
        "SELECT authority_ref, domain_id, source_version, approval_digest,
                original_digest, disposition, disposition_at
         FROM workflow_m5_escalation_imports
         WHERE authority_ref = $1
         FOR UPDATE",
    )
    .bind(authority_ref)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)
}

async fn authority_expires_at(
    tx: &mut Transaction<'_, Postgres>,
    authority_ref: Uuid,
) -> Result<Option<DateTime<Utc>>, EscalationImportError> {
    sqlx::query_scalar(
        "SELECT expires_at FROM workflow_m5_escalation_authorities WHERE authority_ref = $1",
    )
    .bind(authority_ref)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)
}

async fn db_now(tx: &mut Transaction<'_, Postgres>) -> Result<DateTime<Utc>, EscalationImportError> {
    sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)
}

#[derive(FromRow)]
struct CaseFacts {
    status: String,
    requested_by_principal_id: Uuid,
    request_payload: Value,
    request_payload_digest: String,
    request_command_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    workflow_state_version: i32,
    current_node_visit_id: Option<Uuid>,
    current_context_revision_id: Option<Uuid>,
    cancelled: bool,
    archived_at: Option<DateTime<Utc>>,
    domain_id: Uuid,
    birth_managed: bool,
    birth_request_command_id: Uuid,
    birth_domain_id: Uuid,
    birth_instance_id: Uuid,
    birth_visit_id: Uuid,
    context_payload: Value,
    context_payload_digest: String,
}

#[derive(FromRow)]
struct RoutingFacts {
    decision_revision: i32,
    classification: String,
    created_by_principal_id: Uuid,
    domain_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    disposition: Value,
    question_draft: Option<Value>,
    question_draft_digest: Option<String>,
    evidence_refs: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EvidenceReference {
    source_type: String,
    id: String,
}

async fn verify_publish_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    approval: &PublishApproval,
    original: &Original,
) -> Result<DateTime<Utc>, EscalationImportError> {
    // Domain row is the owner-replacement serialization point.
    let domain_enabled: Option<bool> =
        sqlx::query_scalar("SELECT enabled FROM domains WHERE domain_id = $1 FOR SHARE")
            .bind(approval.domain_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(storage)?;
    if domain_enabled != Some(true) {
        return Err(EscalationImportError::CaseNotEligible(
            "domain is missing or disabled".into(),
        ));
    }

    let owners: Vec<Uuid> = sqlx::query_scalar(
        "SELECT b.principal_id
         FROM domain_role_bindings b
         JOIN principals p ON p.principal_id = b.principal_id AND p.enabled = TRUE
         WHERE b.domain_id = $1 AND b.role_key = 'DOMAIN_OWNER' AND b.enabled = TRUE
         ORDER BY b.principal_id
         FOR SHARE OF b, p",
    )
    .bind(approval.domain_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(storage)?;
    if owners.len() != 1 || owners[0] != approval.owner_id {
        return Err(EscalationImportError::CaseNotEligible(
            "approval owner is not the unique current enabled Domain Owner".into(),
        ));
    }

    let designation: Option<(bool, i64, bool)> = sqlx::query_as(
        "SELECT d.active, d.designation_epoch, p.enabled
         FROM workflow_decision_human_designations d
         JOIN principals p ON p.principal_id = d.human_principal_id
         WHERE d.domain_id = $1 AND d.human_principal_id = $2
         FOR SHARE OF d, p",
    )
    .bind(approval.domain_id)
    .bind(approval.human_principal_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    if designation != Some((true, approval.designation_epoch, true)) {
        return Err(EscalationImportError::CaseNotEligible(
            "human designation is not active at the approved epoch".into(),
        ));
    }

    let verifier: Option<(bool, bool)> = sqlx::query_as(
        "SELECT b.enabled, p.enabled
         FROM domain_role_bindings b
         JOIN principals p ON p.principal_id = b.principal_id
         WHERE b.domain_id = $1 AND b.principal_id = $2 AND b.role_key = 'DOMAIN_MEMBER'
         FOR SHARE OF b, p",
    )
    .bind(approval.domain_id)
    .bind(approval.verifier_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    if verifier != Some((true, true)) {
        return Err(EscalationImportError::CaseNotEligible(
            "verifier is not an enabled independent DOMAIN_MEMBER".into(),
        ));
    }

    let epoch: Option<i64> = sqlx::query_scalar(
        "SELECT eligibility_epoch FROM workflow_m5_epochs WHERE domain_id = $1 FOR SHARE",
    )
    .bind(approval.domain_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    if epoch != Some(approval.eligibility_epoch) {
        return Err(EscalationImportError::CaseNotEligible(
            "approval eligibilityEpoch does not match the current domain epoch".into(),
        ));
    }

    let case: Option<CaseFacts> = sqlx::query_as(
        "SELECT c.status, c.requested_by_principal_id, c.request_payload,
                c.request_payload_digest, c.request_command_id, c.workflow_instance_id,
                c.node_visit_id, w.workflow_state_version, w.current_node_visit_id,
                w.current_context_revision_id, w.cancelled, w.archived_at, w.domain_id,
                b.managed AS birth_managed,
                b.request_command_id AS birth_request_command_id,
                b.domain_id AS birth_domain_id,
                b.workflow_instance_id AS birth_instance_id,
                b.node_visit_id AS birth_visit_id,
                ctx.payload AS context_payload,
                ctx.payload_digest AS context_payload_digest
         FROM workflow_assistance_cases c
         JOIN workflow_instances w ON w.workflow_instance_id = c.workflow_instance_id
         JOIN workflow_m5_case_births b
           ON b.assistance_case_id = c.assistance_case_id
          AND b.domain_id = w.domain_id
          AND b.workflow_instance_id = c.workflow_instance_id
          AND b.node_visit_id = c.node_visit_id
          AND b.request_command_id = c.request_command_id
          AND b.rule_version = 1
         JOIN workflow_context_revisions ctx
           ON ctx.context_revision_id = w.current_context_revision_id
          AND ctx.workflow_instance_id = w.workflow_instance_id
         WHERE c.assistance_case_id = $1
         FOR SHARE OF c, w, b, ctx",
    )
    .bind(approval.assistance_case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let case = case.ok_or_else(|| {
        EscalationImportError::CaseNotEligible(
            "original managed Case coordinates, Visit or context do not match".into(),
        )
    })?;

    if case.status != "OWNER_PENDING" {
        return Err(EscalationImportError::CaseNotEligible(
            "original Case is not OWNER_PENDING".into(),
        ));
    }
    if case.cancelled || case.archived_at.is_some() {
        return Err(EscalationImportError::CaseNotEligible(
            "original instance is cancelled or archived".into(),
        ));
    }
    if case.current_node_visit_id != Some(approval.node_visit_id)
        || case.node_visit_id != approval.node_visit_id
        || case.workflow_instance_id != approval.workflow_instance_id
        || case.domain_id != approval.domain_id
        || !case.birth_managed
        || case.birth_request_command_id != approval.request_command_id
        || case.birth_domain_id != approval.domain_id
        || case.birth_instance_id != approval.workflow_instance_id
        || case.birth_visit_id != approval.node_visit_id
        || case.request_command_id != approval.request_command_id
        || case.workflow_state_version != approval.workflow_state_version
        || case.current_context_revision_id != Some(approval.context_revision_id)
    {
        return Err(EscalationImportError::CaseNotEligible(
            "approval coordinates do not match the current managed Case snapshot".into(),
        ));
    }
    if approval.verifier_id == case.requested_by_principal_id {
        return Err(EscalationImportError::CaseNotEligible(
            "verifier must differ from the original requester".into(),
        ));
    }

    let receipt_ok: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1
            FROM workflow_command_receipts rc
            JOIN workflow_events ev ON ev.command_id = rc.command_id
            WHERE rc.command_id = $1
              AND rc.principal_id = $2
              AND rc.command_type = 'REQUEST_WORKFLOW_ASSISTANCE'
              AND rc.receipt_status = 'COMPLETED'
              AND rc.response_status BETWEEN 200 AND 299
              AND ev.event_id = $3
              AND ev.event_type = 'ASSISTANCE_REQUESTED'
              AND ev.workflow_instance_id = $4
              AND ev.source_node_visit_id = $5
              AND ev.target_node_visit_id = $5
              AND ev.actor_principal_id = $2
              AND ev.event_data->>'assistanceCaseId' = $6
              AND ev.event_data->>'payloadDigest' = $7
        )",
    )
    .bind(case.request_command_id)
    .bind(case.requested_by_principal_id)
    .bind(approval.request_event_id)
    .bind(approval.workflow_instance_id)
    .bind(approval.node_visit_id)
    .bind(approval.assistance_case_id.to_string())
    .bind(&case.request_payload_digest)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)?;
    if !receipt_ok {
        return Err(EscalationImportError::EvidenceMismatch(
            "original successful assistance receipt/Event does not match".into(),
        ));
    }

    let routing: Option<RoutingFacts> = sqlx::query_as(
        "SELECT decision_revision, classification, created_by_principal_id,
                domain_id, workflow_instance_id, node_visit_id, disposition,
                question_draft, question_draft_digest, evidence_refs
         FROM workflow_decision_routings
         WHERE assistance_case_id = $1
         ORDER BY decision_revision DESC
         LIMIT 1
         FOR SHARE",
    )
    .bind(approval.assistance_case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let routing = routing.ok_or_else(|| {
        EscalationImportError::RoutingNotApplicable("no current decision routing".into())
    })?;
    let human_principal_text = approval.human_principal_id.to_string();
    if routing.decision_revision != approval.decision_revision
        || routing.classification != "PERSONAL_DECISION"
        || routing.created_by_principal_id != approval.owner_id
        || routing.domain_id != approval.domain_id
        || routing.workflow_instance_id != approval.workflow_instance_id
        || routing.node_visit_id != approval.node_visit_id
        || routing.disposition.get("kind").and_then(Value::as_str) != Some("PERSONAL_DECISION")
        || routing
            .disposition
            .get("responsiblePrincipalId")
            .and_then(Value::as_str)
            != Some(human_principal_text.as_str())
    {
        return Err(EscalationImportError::RoutingNotApplicable(
            "latest routing revision is not the Owner's personal decision".into(),
        ));
    }

    let references: Vec<EvidenceReference> = serde_json::from_value(routing.evidence_refs.clone())
        .map_err(|_| {
            EscalationImportError::RoutingNotApplicable(
                "routing evidence references do not match the closed shape".into(),
            )
        })?;
    if !references
        .iter()
        .any(|reference| reference.source_type == approval.source_type && reference.id == approval.source_id)
    {
        return Err(EscalationImportError::RoutingNotApplicable(
            "routing does not list this exact source locator".into(),
        ));
    }

    let draft_value = routing.question_draft.ok_or_else(|| {
        EscalationImportError::RoutingNotApplicable("routing has no question draft".into())
    })?;
    let draft: QuestionDraft = serde_json::from_value(draft_value).map_err(|_| {
        EscalationImportError::RoutingNotApplicable(
            "routing question draft does not match the closed shape".into(),
        )
    })?;
    if draft.prompt.trim().is_empty() || validate_options(&draft.options).is_err() {
        return Err(EscalationImportError::RoutingNotApplicable(
            "routing question draft is not valid".into(),
        ));
    }
    if draft.recipient_designation_ref != approval.human_principal_id {
        return Err(EscalationImportError::RoutingNotApplicable(
            "routing question draft recipient differs from the designated human".into(),
        ));
    }
    let recomputed_draft_digest = compute_question_draft_digest(&draft).map_err(|_| {
        EscalationImportError::RoutingNotApplicable(
            "routing question draft digest cannot be recomputed".into(),
        )
    })?;
    if recomputed_draft_digest != approval.question_draft_digest
        || routing.question_draft_digest.as_deref() != Some(approval.question_draft_digest.as_str())
    {
        return Err(EscalationImportError::EvidenceMismatch(
            "questionDraftDigest does not match the recomputed current routing draft".into(),
        ));
    }

    let request_subject = compute_json_digest(&case.request_payload).map_err(|_| {
        EscalationImportError::EvidenceMismatch("request payload digest cannot be recomputed".into())
    })?;
    if request_subject != case.request_payload_digest {
        return Err(EscalationImportError::EvidenceMismatch(
            "stored original request payload digest does not match its payload".into(),
        ));
    }
    let context_subject = compute_json_digest(&case.context_payload).map_err(|_| {
        EscalationImportError::EvidenceMismatch("context payload digest cannot be recomputed".into())
    })?;
    if context_subject != case.context_payload_digest {
        return Err(EscalationImportError::EvidenceMismatch(
            "stored current context digest does not match its payload".into(),
        ));
    }

    if original.acceptance.subject_digest != request_subject {
        return Err(EscalationImportError::EvidenceMismatch(
            "ACCEPTANCE subjectDigest does not match the original request payload".into(),
        ));
    }
    if original.attempt_result.subject_digest != recomputed_draft_digest {
        return Err(EscalationImportError::EvidenceMismatch(
            "ATTEMPT_RESULT subjectDigest does not match the recomputed question draft".into(),
        ));
    }
    if original.non_coverage.subject_digest != case.context_payload_digest {
        return Err(EscalationImportError::EvidenceMismatch(
            "NON_COVERAGE subjectDigest does not match the instance context digest".into(),
        ));
    }
    if original.necessity.subject_digest != recomputed_draft_digest {
        return Err(EscalationImportError::EvidenceMismatch(
            "NECESSITY subjectDigest does not match the recomputed question draft".into(),
        ));
    }

    let locator_occupied: bool = sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM workflow_m5_escalation_sources
            WHERE assistance_case_id = $1 AND decision_revision = $2
              AND source_type = $3 AND source_id = $4
         ) OR EXISTS (
            SELECT 1 FROM workflow_m5_escalation_authorities
            WHERE assistance_case_id = $1 AND decision_revision = $2
              AND source_type = $3 AND source_id = $4
         )",
    )
    .bind(approval.assistance_case_id)
    .bind(approval.decision_revision)
    .bind(&approval.source_type)
    .bind(&approval.source_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)?;
    if locator_occupied {
        return Err(EscalationImportError::LocatorOccupied(
            "the source locator is already occupied".into(),
        ));
    }

    let proof_refs: Vec<Uuid> = original.observations().iter().map(|o| o.proof_ref).collect();
    let reused: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_m5_escalation_facts WHERE proof_ref = ANY($1)",
    )
    .bind(&proof_refs)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage)?;
    if reused != 0 {
        return Err(EscalationImportError::ProofReused(
            "a proofRef has already been used".into(),
        ));
    }

    let now = db_now(tx).await?;
    if now < approval.valid_from || now >= approval.expires_at {
        return Err(EscalationImportError::WindowInvalid(
            "database clock is outside validFrom <= now < expiresAt".into(),
        ));
    }
    Ok(now)
}

async fn insert_authority(
    tx: &mut Transaction<'_, Postgres>,
    approval: &PublishApproval,
) -> Result<(), EscalationImportError> {
    let affected = sqlx::query(
        "INSERT INTO workflow_m5_escalation_authorities
            (authority_ref, domain_id, assistance_case_id, workflow_instance_id, node_visit_id,
             decision_revision, source_type, source_id, source_version, verifier_id, owner_id,
             eligibility_epoch, request_event_id, context_revision_id, workflow_state_version,
             question_draft_digest, human_principal_id, designation_epoch, valid_from, expires_at,
             revoked)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,FALSE)",
    )
    .bind(approval.authority_ref)
    .bind(approval.domain_id)
    .bind(approval.assistance_case_id)
    .bind(approval.workflow_instance_id)
    .bind(approval.node_visit_id)
    .bind(approval.decision_revision)
    .bind(&approval.source_type)
    .bind(&approval.source_id)
    .bind(approval.source_version)
    .bind(approval.verifier_id)
    .bind(approval.owner_id)
    .bind(approval.eligibility_epoch)
    .bind(approval.request_event_id)
    .bind(approval.context_revision_id)
    .bind(approval.workflow_state_version)
    .bind(&approval.question_draft_digest)
    .bind(approval.human_principal_id)
    .bind(approval.designation_epoch)
    .bind(approval.valid_from)
    .bind(approval.expires_at)
    .execute(&mut **tx)
    .await
    .map_err(storage)?
    .rows_affected();
    if affected != 1 {
        return Err(internal("authority insert affected unexpected row count"));
    }
    Ok(())
}

async fn insert_fact(
    tx: &mut Transaction<'_, Postgres>,
    approval: &PublishApproval,
    observation: &Observation,
) -> Result<(), EscalationImportError> {
    let affected = sqlx::query(
        "INSERT INTO workflow_m5_escalation_facts
            (proof_ref, authority_ref, domain_id, kind, subject_digest, operation, outcome,
             valid_from, expires_at, revoked)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,FALSE)",
    )
    .bind(observation.proof_ref)
    .bind(approval.authority_ref)
    .bind(approval.domain_id)
    .bind(observation.kind.as_str())
    .bind(&observation.subject_digest)
    .bind(observation.operation.as_str())
    .bind(observation.outcome.as_str())
    .bind(approval.valid_from)
    .bind(approval.expires_at)
    .execute(&mut **tx)
    .await
    .map_err(storage)?
    .rows_affected();
    if affected != 1 {
        return Err(internal("fact insert affected unexpected row count"));
    }
    Ok(())
}

async fn insert_source(
    tx: &mut Transaction<'_, Postgres>,
    approval: &PublishApproval,
    original: &Original,
) -> Result<(), EscalationImportError> {
    let affected = sqlx::query(
        "INSERT INTO workflow_m5_escalation_sources
            (assistance_case_id, domain_id, workflow_instance_id, node_visit_id,
             decision_revision, source_type, source_id, source_version, authority_ref,
             verified_by, owner_id, workflow_state_version, question_draft_digest,
             human_principal_id, designation_epoch, need, acceptance_ref, attempt_result_ref,
             non_coverage_ref, necessity_ref, valid_from, expires_at, revoked)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,FALSE)",
    )
    .bind(approval.assistance_case_id)
    .bind(approval.domain_id)
    .bind(approval.workflow_instance_id)
    .bind(approval.node_visit_id)
    .bind(approval.decision_revision)
    .bind(&approval.source_type)
    .bind(&approval.source_id)
    .bind(approval.source_version)
    .bind(approval.authority_ref)
    .bind(approval.verifier_id)
    .bind(approval.owner_id)
    .bind(approval.workflow_state_version)
    .bind(&approval.question_draft_digest)
    .bind(approval.human_principal_id)
    .bind(approval.designation_epoch)
    .bind(original.need())
    .bind(original.acceptance.proof_ref)
    .bind(original.attempt_result.proof_ref)
    .bind(original.non_coverage.proof_ref)
    .bind(original.necessity.proof_ref)
    .bind(approval.valid_from)
    .bind(approval.expires_at)
    .execute(&mut **tx)
    .await
    .map_err(storage)?
    .rows_affected();
    if affected != 1 {
        return Err(internal("source insert affected unexpected row count"));
    }
    Ok(())
}

async fn insert_audit(
    tx: &mut Transaction<'_, Postgres>,
    authority_ref: Uuid,
    domain_id: Uuid,
    source_version: i64,
    action: &str,
    outcome: &str,
    approval_digest: &str,
    original_digest: &str,
    recorded_at: DateTime<Utc>,
) -> Result<(), EscalationImportError> {
    sqlx::query(
        "INSERT INTO workflow_m5_escalation_import_audits
            (audit_id, authority_ref, domain_id, source_version, action, outcome,
             approval_digest, original_digest, recorded_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(Uuid::new_v4())
    .bind(authority_ref)
    .bind(domain_id)
    .bind(source_version)
    .bind(action)
    .bind(outcome)
    .bind(approval_digest)
    .bind(original_digest)
    .bind(recorded_at)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(())
}

pub async fn publish_escalation_source(
    pool: &PgPool,
    policy: &ImportJobPolicy,
    input: &PublishInput,
) -> Result<ImportReceipt, EscalationImportError> {
    let approval = &input.approval;
    let original = &input.original;
    if original.authority_ref != approval.authority_ref {
        return Err(EscalationImportError::EvidenceMismatch(
            "original authorityRef differs from the approval".into(),
        ));
    }
    policy.check_publish(approval)?;

    let mut tx = pool.begin().await.map_err(storage)?;
    verify_login_identity(&mut tx, policy, &approval.database, &approval.role).await?;
    publication::domain(&mut tx, approval.domain_id)
        .await
        .map_err(storage)?;

    if let Some(existing) = load_import_for_update(&mut tx, approval.authority_ref).await? {
        if existing.domain_id != approval.domain_id
            || existing.source_version != approval.source_version
            || existing.approval_digest != approval.approval_digest
            || existing.original_digest != approval.raw_digest
        {
            return Err(EscalationImportError::IdConflict(
                "the approval ID is already bound to different input".into(),
            ));
        }
        let expires_at = authority_expires_at(&mut tx, approval.authority_ref)
            .await?
            .ok_or_else(|| internal("import credential has no authority row"))?;
        let now = db_now(&mut tx).await?;
        let receipt = receipt_from_row(&existing, expires_at, now, true)?;
        tx.commit().await.map_err(storage)?;
        return Ok(receipt);
    }

    let id_occupied: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM workflow_m5_escalation_authorities WHERE authority_ref = $1)",
    )
    .bind(approval.authority_ref)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage)?;
    if id_occupied {
        return Err(EscalationImportError::IdConflict(
            "the approval ID already exists outside this import entry".into(),
        ));
    }

    let now = verify_publish_on_tx(&mut tx, approval, original).await?;

    insert_authority(&mut tx, approval).await?;
    for observation in original.observations() {
        insert_fact(&mut tx, approval, observation).await?;
    }
    insert_source(&mut tx, approval, original).await?;

    sqlx::query(
        "INSERT INTO workflow_m5_escalation_imports
            (authority_ref, domain_id, source_version, approval_digest, original_digest,
             disposition, disposition_at)
         VALUES ($1,$2,$3,$4,$5,'PUBLISHED',$6)",
    )
    .bind(approval.authority_ref)
    .bind(approval.domain_id)
    .bind(approval.source_version)
    .bind(&approval.approval_digest)
    .bind(&approval.raw_digest)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(storage)?;

    insert_audit(
        &mut tx,
        approval.authority_ref,
        approval.domain_id,
        approval.source_version,
        "PUBLISH",
        "PUBLISHED",
        &approval.approval_digest,
        &approval.raw_digest,
        now,
    )
    .await?;

    tx.commit().await.map_err(storage)?;
    Ok(ImportReceipt {
        authority_ref: approval.authority_ref,
        domain_id: approval.domain_id,
        source_version: approval.source_version,
        approval_digest: approval.approval_digest.clone(),
        original_digest: approval.raw_digest.clone(),
        disposition: ImportDisposition::Published,
        disposition_at: now,
        revoked: false,
        expired: now >= approval.expires_at,
        replayed: false,
    })
}

pub async fn revoke_escalation_source(
    pool: &PgPool,
    policy: &ImportJobPolicy,
    input: &RevokeInput,
) -> Result<ImportReceipt, EscalationImportError> {
    let approval = &input.approval;
    policy.check_revoke(approval)?;

    let mut tx = pool.begin().await.map_err(storage)?;
    verify_login_identity(&mut tx, policy, &approval.database, &approval.role).await?;
    publication::domain(&mut tx, approval.domain_id)
        .await
        .map_err(storage)?;

    let existing = load_import_for_update(&mut tx, approval.authority_ref)
        .await?
        .ok_or_else(|| {
            EscalationImportError::NotFound(
                "no existing import credential matches the revoke locator".into(),
            )
        })?;
    if existing.domain_id != approval.domain_id
        || existing.source_version != approval.source_version
    {
        return Err(EscalationImportError::NotFound(
            "no existing import version matches domainId/authorityRef/sourceVersion".into(),
        ));
    }

    let authority: Option<(Uuid, Uuid, i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT workflow_instance_id, verifier_id, source_version, expires_at
         FROM workflow_m5_escalation_authorities
         WHERE authority_ref = $1 AND domain_id = $2
         FOR UPDATE",
    )
    .bind(approval.authority_ref)
    .bind(approval.domain_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage)?;
    let (instance_id, verifier_id, authority_version, expires_at) = authority
        .ok_or_else(|| internal("import credential has no authority row"))?;
    if instance_id != policy.workflow_instance_id || verifier_id != policy.verifier_id {
        return Err(EscalationImportError::JobPolicyMismatch(
            "existing import lies outside the protected job policy scope".into(),
        ));
    }
    if authority_version != approval.source_version {
        return Err(EscalationImportError::NotFound(
            "existing import version differs from the authority version".into(),
        ));
    }
    if existing.disposition == "REVOKED" {
        let now = db_now(&mut tx).await?;
        let receipt = receipt_from_row(&existing, expires_at, now, true)?;
        tx.commit().await.map_err(storage)?;
        return Ok(receipt);
    }
    if existing.disposition != "PUBLISHED" {
        return Err(internal("unknown stored import disposition"));
    }

    let now = db_now(&mut tx).await?;
    let updated_import = sqlx::query(
        "UPDATE workflow_m5_escalation_imports
         SET disposition = 'REVOKED', disposition_at = $2
         WHERE authority_ref = $1 AND disposition = 'PUBLISHED'",
    )
    .bind(approval.authority_ref)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(storage)?
    .rows_affected();
    let updated_authority = sqlx::query(
        "UPDATE workflow_m5_escalation_authorities
         SET revoked = TRUE
         WHERE authority_ref = $1 AND revoked = FALSE",
    )
    .bind(approval.authority_ref)
    .execute(&mut *tx)
    .await
    .map_err(storage)?
    .rows_affected();
    let updated_facts = sqlx::query(
        "UPDATE workflow_m5_escalation_facts
         SET revoked = TRUE
         WHERE authority_ref = $1 AND revoked = FALSE",
    )
    .bind(approval.authority_ref)
    .execute(&mut *tx)
    .await
    .map_err(storage)?
    .rows_affected();
    let updated_sources = sqlx::query(
        "UPDATE workflow_m5_escalation_sources
         SET revoked = TRUE
         WHERE authority_ref = $1 AND revoked = FALSE",
    )
    .bind(approval.authority_ref)
    .execute(&mut *tx)
    .await
    .map_err(storage)?
    .rows_affected();
    if updated_import != 1 || updated_authority != 1 || updated_facts != 4 || updated_sources != 1
    {
        return Err(internal(
            "revocation did not match exactly one authority, four facts and one source",
        ));
    }

    insert_audit(
        &mut tx,
        approval.authority_ref,
        approval.domain_id,
        approval.source_version,
        "REVOKE",
        "REVOKED",
        &approval.approval_digest,
        &existing.original_digest,
        now,
    )
    .await?;

    tx.commit().await.map_err(storage)?;
    Ok(ImportReceipt {
        authority_ref: existing.authority_ref,
        domain_id: existing.domain_id,
        source_version: existing.source_version,
        approval_digest: existing.approval_digest,
        original_digest: existing.original_digest,
        disposition: ImportDisposition::Revoked,
        disposition_at: now,
        revoked: true,
        expired: now >= expires_at,
        replayed: false,
    })
}
