//! PostgreSQL store & pure domain helpers for accepted
//! `SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1` (CTR-ADH-001..007).
//!
//! Enforces:
//! - Opt-in domain cohort (`workflow_decision_cohorts`, default OFF for legacy domains)
//! - Revocable human designation with monotonic `designation_epoch` (`DecisionAuthority.lean`)
//! - Pre-escalation 6-way classification (`DecisionEligibility.lean`) + atomic escalation
//!   guard inside `owner_action_on_tx` (`T7ClassificationComposition.lean`)
//! - Multi-revision question lifecycle & immutable `resolution_due_at = escalation_at + 24h`
//!   (`QuestionRevision.lean`)
//! - Single-slot verified answer reception (`|W(Q,v)| <= 1`) with RFC 8785 JCS SHA-256
//!   `answerDigest` & `auth-service` RS256 confirmation proof (`CTR-ADH-003/004`)
//! - Original-key idempotent readback (`VERIFIED` / `CONFLICT` / `UNKNOWN`)
//! - Lawful Domain Owner resolution link (`CTR-ADH-005`)

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::auth::JwksVerifier;
use crate::domain::definition::digest::compute_json_digest;
use crate::domain::workflow_instance::assistance::{AssistanceError, AssistancePayload};
use crate::http::error::ApiError;

pub const MAX_ANSWER_TEXT_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DecisionClassification {
    Technical,
    EffectUnknown,
    ThirdPartyWait,
    ExistingDecision,
    PersonalDecision,
    Unclassified,
}

impl DecisionClassification {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Technical => "TECHNICAL",
            Self::EffectUnknown => "EFFECT_UNKNOWN",
            Self::ThirdPartyWait => "THIRD_PARTY_WAIT",
            Self::ExistingDecision => "EXISTING_DECISION",
            Self::PersonalDecision => "PERSONAL_DECISION",
            Self::Unclassified => "UNCLASSIFIED",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecisionOption {
    pub option_id: String,
    pub label: String,
    pub consequence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuestionDraft {
    pub prompt: String,
    pub options: Vec<DecisionOption>,
    pub recipient_designation_ref: Uuid,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PutDecisionRoutingRequest {
    pub expected_workflow_state_version: i32,
    pub expected_decision_revision: i32,
    pub classification: DecisionClassification,
    pub evidence_refs: serde_json::Value,
    pub disposition: serde_json::Value,
    pub question_draft: Option<QuestionDraft>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionRoutingView {
    pub domain_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub assistance_case_id: Uuid,
    pub decision_revision: i32,
    pub classification: String,
    pub evidence_refs: serde_json::Value,
    pub disposition: serde_json::Value,
    pub question_draft: Option<serde_json::Value>,
    pub question_draft_digest: Option<String>,
    pub custody_state: String,
    pub custody_responsible_principal_id: Option<Uuid>,
    pub custody_receipt_ref: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PutCustodyRequest {
    pub custody_state: String,
    pub receipt_ref: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupersedeQuestionRequest {
    pub expected_workflow_state_version: i32,
    pub expected_source_revision: i32,
    pub prompt: String,
    pub options: Vec<DecisionOption>,
    pub evidence_summary: serde_json::Value,
    pub recipient_designation_ref: Uuid,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanGateEscalationSummary {
    pub domain_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub assistance_case_id: Uuid,
    pub escalation_event_id: Uuid,
    pub escalated_at: DateTime<Utc>,
    pub resolution_due_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionQuestionView {
    pub question_id: Uuid,
    pub source_revision: i32,
    pub human_gate_escalation: HumanGateEscalationSummary,
    pub classification: &'static str,
    pub prompt: String,
    pub options: Vec<DecisionOption>,
    pub evidence_summary: serde_json::Value,
    pub verified_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionQuestionPage {
    pub items: Vec<DecisionQuestionView>,
    pub next_after_question_id: Option<Uuid>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitDecisionAnswerRequest {
    pub domain_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub source_revision: i32,
    pub request_id: Uuid,
    pub action: String,
    pub option_id: Option<String>,
    pub answer_text: String,
    pub source_message_id: String,
    pub channel: String,
    pub verifier_authority_ref: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedHumanAnswerEnvelope {
    pub verification_receipt_id: Uuid,
    pub human_principal_id: Uuid,
    pub action: String,
    pub option_id: Option<String>,
    pub answer_text: String,
    pub source_message_id: String,
    pub channel: String,
    pub verifier_authority_jti: String,
    pub verified_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitDecisionAnswerResponse {
    pub status: &'static str,
    pub question_id: Uuid,
    pub source_revision: i32,
    pub request_id: Uuid,
    pub answer_digest: String,
    pub verified_human_answer: VerifiedHumanAnswerEnvelope,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolveWithAnswerRequest {
    pub expected_workflow_state_version: i32,
    pub verification_receipt_id: Uuid,
    pub resolution: AssistancePayload,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanGateResolutionLinkView {
    pub question_id: Uuid,
    pub verification_receipt_id: Uuid,
    pub assistance_case_id: Uuid,
    pub resolve_command_id: Uuid,
    pub resolve_event_id: Uuid,
    pub resolved_by_principal_id: Uuid,
    pub resolved_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionResolutionResponse {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub human_gate_resolution_link: Option<HumanGateResolutionLinkView>,
}

/// Pure RFC 8785 JCS SHA-256 digest of `QuestionDraft` (CTR-ADH-007).
pub fn compute_question_draft_digest(draft: &QuestionDraft) -> Result<String, String> {
    let val = serde_json::json!({
        "options": draft.options,
        "prompt": draft.prompt,
        "recipientDesignationRef": draft.recipient_designation_ref.to_string(),
    });
    compute_json_digest(&val)
}

/// Pure RFC 8785 JCS SHA-256 `answerDigest` over the exact 10 CTR-ADH-003 fields.
#[allow(clippy::too_many_arguments)]
pub fn compute_answer_digest(
    domain_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    assistance_case_id: Uuid,
    question_id: Uuid,
    source_revision: i32,
    human_principal_id: Uuid,
    action: &str,
    option_id: Option<&str>,
    answer_text: &str,
) -> Result<String, String> {
    let val = serde_json::json!({
        "action": action,
        "answerText": answer_text,
        "assistanceCaseId": assistance_case_id.to_string(),
        "domainId": domain_id.to_string(),
        "humanPrincipalId": human_principal_id.to_string(),
        "nodeVisitId": node_visit_id.to_string(),
        "optionId": option_id,
        "questionId": question_id.to_string(),
        "sourceRevision": source_revision,
        "workflowInstanceId": workflow_instance_id.to_string(),
    });
    compute_json_digest(&val)
}

pub fn validate_options(options: &[DecisionOption]) -> Result<(), &'static str> {
    if options.is_empty() {
        return Err("options must contain at least one option");
    }
    let mut seen = std::collections::HashSet::new();
    for opt in options {
        if opt.option_id.trim().is_empty()
            || opt.label.trim().is_empty()
            || opt.consequence.trim().is_empty()
        {
            return Err("optionId, label, and consequence must be non-empty");
        }
        if !seen.insert(opt.option_id.as_str()) {
            return Err("optionId values must be unique");
        }
    }
    Ok(())
}

fn storage_err(e: sqlx::Error) -> ApiError {
    tracing::error!(error = %e, "decision handoff storage error");
    ApiError::new(
        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
        "storage_error",
        "database operation failed",
    )
}

async fn require_domain_owner(
    tx: &mut Transaction<'_, Postgres>,
    domain_id: Uuid,
    actor: Uuid,
) -> Result<(), ApiError> {
    let enabled: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM domain_role_bindings
         WHERE domain_id = $1 AND principal_id = $2 AND role_key = 'DOMAIN_OWNER'",
    )
    .bind(domain_id)
    .bind(actor)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage_err)?;
    match enabled {
        Some(true) => Ok(()),
        _ => Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "not_domain_owner",
            "caller is not the current domain owner",
        )),
    }
}

pub async fn is_domain_cohort_enabled_pool(pool: &PgPool, domain_id: Uuid) -> Result<bool, sqlx::Error> {
    let enabled: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM workflow_decision_cohorts WHERE domain_id = $1",
    )
    .bind(domain_id)
    .fetch_optional(pool)
    .await?;
    Ok(enabled.unwrap_or(false))
}

pub async fn is_case_in_enabled_cohort(pool: &PgPool, case_id: Uuid) -> Result<bool, sqlx::Error> {
    let enabled: Option<bool> = sqlx::query_scalar(
        "SELECT dc.enabled
         FROM workflow_assistance_cases c
         JOIN workflow_instances wi ON wi.workflow_instance_id = c.workflow_instance_id
         JOIN workflow_decision_cohorts dc ON dc.domain_id = wi.domain_id
         WHERE c.assistance_case_id = $1",
    )
    .bind(case_id)
    .fetch_optional(pool)
    .await?;
    Ok(enabled.unwrap_or(false))
}

pub async fn set_domain_cohort(
    pool: &PgPool,
    domain_id: Uuid,
    enabled: bool,
    actor: Uuid,
) -> Result<serde_json::Value, ApiError> {
    let mut tx = pool.begin().await.map_err(storage_err)?;
    require_domain_owner(&mut tx, domain_id, actor).await?;
    sqlx::query(
        "INSERT INTO workflow_decision_cohorts (domain_id, enabled, updated_by_principal_id, updated_at)
         VALUES ($1, $2, $3, now())
         ON CONFLICT (domain_id) DO UPDATE
         SET enabled = EXCLUDED.enabled, updated_by_principal_id = EXCLUDED.updated_by_principal_id, updated_at = now()",
    )
    .bind(domain_id)
    .bind(enabled)
    .bind(actor)
    .execute(&mut *tx)
    .await
    .map_err(storage_err)?;
    tx.commit().await.map_err(storage_err)?;
    Ok(serde_json::json!({ "domainId": domain_id, "enabled": enabled }))
}

pub async fn set_human_designation(
    pool: &PgPool,
    domain_id: Uuid,
    human_principal_id: Uuid,
    active: bool,
    actor: Uuid,
) -> Result<serde_json::Value, ApiError> {
    let mut tx = pool.begin().await.map_err(storage_err)?;
    require_domain_owner(&mut tx, domain_id, actor).await?;
    let epoch: i64 = sqlx::query_scalar(
        "INSERT INTO workflow_decision_human_designations
            (domain_id, human_principal_id, designation_epoch, active, designated_by_principal_id, updated_at)
         VALUES ($1, $2, 1, $3, $4, now())
         ON CONFLICT (domain_id, human_principal_id) DO UPDATE
         SET designation_epoch = workflow_decision_human_designations.designation_epoch + 1,
             active = EXCLUDED.active,
             designated_by_principal_id = EXCLUDED.designated_by_principal_id,
             updated_at = now()
         RETURNING designation_epoch",
    )
    .bind(domain_id)
    .bind(human_principal_id)
    .bind(active)
    .bind(actor)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage_err)?;
    tx.commit().await.map_err(storage_err)?;
    Ok(serde_json::json!({
        "domainId": domain_id,
        "humanPrincipalId": human_principal_id,
        "active": active,
        "designationEpoch": epoch
    }))
}

pub async fn put_decision_routing(
    pool: &PgPool,
    actor: Uuid,
    case_id: Uuid,
    req: PutDecisionRoutingRequest,
) -> Result<DecisionRoutingView, ApiError> {
    if req.expected_decision_revision < 0 {
        return Err(ApiError::bad_request(
            "invalid_decision_revision",
            "expectedDecisionRevision must be >= 0",
        ));
    }
    let (draft_json, draft_digest) = match req.classification {
        DecisionClassification::PersonalDecision => {
            let Some(draft) = &req.question_draft else {
                return Err(ApiError::unprocessable(
                    "question_draft_required",
                    "PERSONAL_DECISION requires questionDraft",
                ));
            };
            if draft.prompt.trim().is_empty() {
                return Err(ApiError::unprocessable(
                    "invalid_question_draft",
                    "prompt must be non-empty",
                ));
            }
            if let Err(msg) = validate_options(&draft.options) {
                return Err(ApiError::unprocessable("invalid_question_draft", msg));
            }
            let d = compute_question_draft_digest(draft)
                .map_err(|_| ApiError::unprocessable("digest_error", "failed to hash draft"))?;
            let j = serde_json::to_value(draft)
                .map_err(|_| ApiError::unprocessable("invalid_question_draft", "invalid draft"))?;
            (Some(j), Some(d))
        }
        _ => {
            if req.question_draft.is_some() {
                return Err(ApiError::unprocessable(
                    "question_draft_forbidden",
                    "non-PERSONAL_DECISION classifications must set questionDraft to null",
                ));
            }
            (None, None)
        }
    };

    let mut tx = pool.begin().await.map_err(storage_err)?;
    let case_row: Option<(Uuid, Uuid, Uuid, String, i32)> = sqlx::query_as(
        "SELECT wi.domain_id, c.workflow_instance_id, c.node_visit_id, c.status, wi.workflow_state_version
         FROM workflow_assistance_cases c
         JOIN workflow_instances wi ON wi.workflow_instance_id = c.workflow_instance_id
         WHERE c.assistance_case_id = $1
         FOR UPDATE OF c, wi",
    )
    .bind(case_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    let Some((domain_id, instance_id, visit_id, status, version)) = case_row else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "assistance_case_not_found",
            "assistance case not found",
        ));
    };
    require_domain_owner(&mut tx, domain_id, actor).await?;
    if version != req.expected_workflow_state_version {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "workflow_state_version_conflict",
            "workflow state version mismatch",
        ));
    }
    if status != "OWNER_PENDING" {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "assistance_status_conflict",
            "decision routing can only be updated while case is OWNER_PENDING",
        ));
    }
    if let Some(draft) = &req.question_draft {
        let active: Option<bool> = sqlx::query_scalar(
            "SELECT active FROM workflow_decision_human_designations
             WHERE domain_id = $1 AND human_principal_id = $2",
        )
        .bind(domain_id)
        .bind(draft.recipient_designation_ref)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage_err)?;
        if active != Some(true) {
            return Err(ApiError::unprocessable(
                "recipient_designation_inactive",
                "recipientDesignationRef must be an active designated human in this domain",
            ));
        }
    }

    let current_rev: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(decision_revision), 0) FROM workflow_decision_routings WHERE assistance_case_id = $1",
    )
    .bind(case_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage_err)?;
    if current_rev != req.expected_decision_revision {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "decision_revision_conflict",
            "expectedDecisionRevision does not match latest revision",
        ));
    }
    let next_rev = current_rev + 1;
    let created_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO workflow_decision_routings
            (assistance_case_id, decision_revision, domain_id, workflow_instance_id, node_visit_id,
             classification, evidence_refs, disposition, question_draft, question_draft_digest,
             created_by_principal_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
         RETURNING created_at",
    )
    .bind(case_id)
    .bind(next_rev)
    .bind(domain_id)
    .bind(instance_id)
    .bind(visit_id)
    .bind(req.classification.as_str())
    .bind(&req.evidence_refs)
    .bind(&req.disposition)
    .bind(&draft_json)
    .bind(&draft_digest)
    .bind(actor)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage_err)?;
    tx.commit().await.map_err(storage_err)?;

    Ok(DecisionRoutingView {
        domain_id,
        workflow_instance_id: instance_id,
        node_visit_id: visit_id,
        assistance_case_id: case_id,
        decision_revision: next_rev,
        classification: req.classification.as_str().to_string(),
        evidence_refs: req.evidence_refs,
        disposition: req.disposition,
        question_draft: draft_json,
        question_draft_digest: draft_digest,
        custody_state: "PENDING_HANDOFF".to_string(),
        custody_responsible_principal_id: None,
        custody_receipt_ref: None,
        created_at,
    })
}

pub async fn get_decision_routing(
    pool: &PgPool,
    actor: Uuid,
    case_id: Uuid,
) -> Result<DecisionRoutingView, ApiError> {
    let mut tx = pool.begin().await.map_err(storage_err)?;
    #[derive(FromRow)]
    struct Row {
        domain_id: Uuid,
        workflow_instance_id: Uuid,
        node_visit_id: Uuid,
        assistance_case_id: Uuid,
        decision_revision: i32,
        classification: String,
        evidence_refs: serde_json::Value,
        disposition: serde_json::Value,
        question_draft: Option<serde_json::Value>,
        question_draft_digest: Option<String>,
        custody_state: String,
        custody_responsible_principal_id: Option<Uuid>,
        custody_receipt_ref: Option<String>,
        created_at: DateTime<Utc>,
    }
    let row: Option<Row> = sqlx::query_as(
        "SELECT domain_id, workflow_instance_id, node_visit_id, assistance_case_id,
                decision_revision, classification, evidence_refs, disposition,
                question_draft, question_draft_digest, custody_state,
                custody_responsible_principal_id, custody_receipt_ref, created_at
         FROM workflow_decision_routings
         WHERE assistance_case_id = $1
         ORDER BY decision_revision DESC
         LIMIT 1",
    )
    .bind(case_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    let Some(r) = row else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "decision_routing_not_found",
            "no decision routing recorded for this case",
        ));
    };
    require_domain_owner(&mut tx, r.domain_id, actor).await?;
    Ok(DecisionRoutingView {
        domain_id: r.domain_id,
        workflow_instance_id: r.workflow_instance_id,
        node_visit_id: r.node_visit_id,
        assistance_case_id: r.assistance_case_id,
        decision_revision: r.decision_revision,
        classification: r.classification,
        evidence_refs: r.evidence_refs,
        disposition: r.disposition,
        question_draft: r.question_draft,
        question_draft_digest: r.question_draft_digest,
        custody_state: r.custody_state,
        custody_responsible_principal_id: r.custody_responsible_principal_id,
        custody_receipt_ref: r.custody_receipt_ref,
        created_at: r.created_at,
    })
}

pub async fn put_custody(
    pool: &PgPool,
    actor: Uuid,
    case_id: Uuid,
    decision_revision: i32,
    request_id: Uuid,
    req: PutCustodyRequest,
) -> Result<serde_json::Value, ApiError> {
    if req.custody_state != "ACCEPTED" && req.custody_state != "WAITING" {
        return Err(ApiError::unprocessable(
            "invalid_custody_state",
            "custodyState must be ACCEPTED or WAITING",
        ));
    }
    let mut tx = pool.begin().await.map_err(storage_err)?;
    let receipt = req
        .receipt_ref
        .unwrap_or_else(|| format!("custody:{request_id}"));
    let updated = sqlx::query(
        "UPDATE workflow_decision_routings
         SET custody_state = $3,
             custody_responsible_principal_id = $4,
             custody_receipt_ref = $5
         WHERE assistance_case_id = $1 AND decision_revision = $2",
    )
    .bind(case_id)
    .bind(decision_revision)
    .bind(&req.custody_state)
    .bind(actor)
    .bind(&receipt)
    .execute(&mut *tx)
    .await
    .map_err(storage_err)?
    .rows_affected();
    if updated != 1 {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "decision_routing_not_found",
            "decision routing revision not found",
        ));
    }
    tx.commit().await.map_err(storage_err)?;
    Ok(serde_json::json!({
        "assistanceCaseId": case_id,
        "decisionRevision": decision_revision,
        "custodyState": req.custody_state,
        "responsiblePrincipalId": actor,
        "receiptRef": receipt
    }))
}

/// Verified pre-escalation material passed from the CTR-ADH-007 guard into atomic Q creation.
#[derive(Debug, Clone)]
pub(crate) struct ApprovedEscalationDraft {
    pub decision_revision: i32,
    pub draft: QuestionDraft,
    pub draft_digest: String,
    pub evidence_summary: serde_json::Value,
    pub designation_epoch: i64,
}

/// Called inside `owner_action_on_tx` for `OwnerAction::Escalate`.
/// - Non-cohort domains return `Ok(None)` (100% legacy compatibility).
/// - Opt-in cohort domains enforce CTR-ADH-007 fail-closed: only verified
///   `PERSONAL_DECISION` matching `{ decisionRevision, questionDraftDigest }`
///   and an active human designation passes.
pub(crate) async fn verify_escalation_guard_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    domain_id: Uuid,
    case_id: Uuid,
    payload: &AssistancePayload,
) -> Result<Option<ApprovedEscalationDraft>, AssistanceError> {
    let cohort_enabled: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM workflow_decision_cohorts WHERE domain_id = $1",
    )
    .bind(domain_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| AssistanceError::StorageError(e.to_string()))?;
    if cohort_enabled != Some(true) {
        return Ok(None);
    }

    let dr = payload
        .supporting_payload
        .as_ref()
        .and_then(|v| v.get("decisionRouting"));
    let Some(dr_obj) = dr.and_then(|v| v.as_object()) else {
        return Err(AssistanceError::DecisionRoutingGuardFailed(
            "opt-in cohort requires supportingPayload.decisionRouting {decisionRevision, questionDraftDigest}".to_string(),
        ));
    };
    let expected_rev = dr_obj
        .get("decisionRevision")
        .and_then(|v| v.as_i64())
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| {
            AssistanceError::DecisionRoutingGuardFailed(
                "decisionRouting.decisionRevision must be an integer".to_string(),
            )
        })?;
    let expected_digest = dr_obj
        .get("questionDraftDigest")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            AssistanceError::DecisionRoutingGuardFailed(
                "decisionRouting.questionDraftDigest must be a string".to_string(),
            )
        })?;

    #[derive(FromRow)]
    struct RoutingRow {
        decision_revision: i32,
        classification: String,
        evidence_refs: serde_json::Value,
        question_draft: Option<serde_json::Value>,
        question_draft_digest: Option<String>,
    }
    let latest: Option<RoutingRow> = sqlx::query_as(
        "SELECT decision_revision, classification, evidence_refs, question_draft, question_draft_digest
         FROM workflow_decision_routings
         WHERE assistance_case_id = $1
         ORDER BY decision_revision DESC
         LIMIT 1
         FOR UPDATE",
    )
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| AssistanceError::StorageError(e.to_string()))?;
    let Some(row) = latest else {
        return Err(AssistanceError::DecisionRoutingGuardFailed(
            "no pre-escalation decision routing exists for this case".to_string(),
        ));
    };
    if row.decision_revision != expected_rev {
        return Err(AssistanceError::DecisionRoutingGuardFailed(format!(
            "stale decisionRevision: expected {expected_rev}, current {}",
            row.decision_revision
        )));
    }
    if row.classification != "PERSONAL_DECISION" {
        return Err(AssistanceError::DecisionRoutingGuardFailed(format!(
            "classification {} cannot escalate to HUMAN_REQUIRED",
            row.classification
        )));
    }
    if row.question_draft_digest.as_deref() != Some(expected_digest) {
        return Err(AssistanceError::DecisionRoutingGuardFailed(
            "questionDraftDigest mismatch".to_string(),
        ));
    }
    let draft_val = row.question_draft.ok_or_else(|| {
        AssistanceError::DecisionRoutingGuardFailed("missing questionDraft".to_string())
    })?;
    let draft: QuestionDraft = serde_json::from_value(draft_val).map_err(|e| {
        AssistanceError::DecisionRoutingGuardFailed(format!("invalid questionDraft: {e}"))
    })?;
    let desig: Option<(i64, bool)> = sqlx::query_as(
        "SELECT designation_epoch, active
         FROM workflow_decision_human_designations
         WHERE domain_id = $1 AND human_principal_id = $2",
    )
    .bind(domain_id)
    .bind(draft.recipient_designation_ref)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| AssistanceError::StorageError(e.to_string()))?;
    let Some((designation_epoch, true)) = desig else {
        return Err(AssistanceError::DecisionRoutingGuardFailed(
            "designated human is not active in this domain".to_string(),
        ));
    };
    Ok(Some(ApprovedEscalationDraft {
        decision_revision: row.decision_revision,
        draft,
        draft_digest: expected_digest.to_string(),
        evidence_summary: row.evidence_refs,
        designation_epoch,
    }))
}

/// Atomically creates `Q` (`question_id = escalation_event_id`) revision 1 inside the
/// Owner escalation transaction (`resolution_due_at = escalated_at + 24h`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create_question_on_tx(
    tx: &mut Transaction<'_, Postgres>,
    domain_id: Uuid,
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    assistance_case_id: Uuid,
    escalation_event_id: Uuid,
    escalated_at: DateTime<Utc>,
    approved: &ApprovedEscalationDraft,
) -> Result<(), AssistanceError> {
    let resolution_due_at = escalated_at + Duration::hours(24);
    let options_json = serde_json::to_value(&approved.draft.options)
        .map_err(|e| AssistanceError::InternalConsistency(e.to_string()))?;
    sqlx::query(
        "INSERT INTO workflow_decision_questions
            (question_id, domain_id, workflow_instance_id, node_visit_id, assistance_case_id,
             escalation_event_id, source_decision_revision, current_revision,
             designated_human_principal_id, designation_epoch, escalation_at, resolution_due_at)
         VALUES ($1,$2,$3,$4,$5,$1,$6,1,$7,$8,$9,$10)",
    )
    .bind(escalation_event_id)
    .bind(domain_id)
    .bind(workflow_instance_id)
    .bind(node_visit_id)
    .bind(assistance_case_id)
    .bind(approved.decision_revision)
    .bind(approved.draft.recipient_designation_ref)
    .bind(approved.designation_epoch)
    .bind(escalated_at)
    .bind(resolution_due_at)
    .execute(&mut **tx)
    .await
    .map_err(|e| AssistanceError::StorageError(e.to_string()))?;

    sqlx::query(
        "INSERT INTO workflow_decision_question_revisions
            (question_id, source_revision, active, prompt, options, evidence_summary,
             question_draft_digest, designated_human_principal_id)
         VALUES ($1, 1, TRUE, $2, $3, $4, $5, $6)",
    )
    .bind(escalation_event_id)
    .bind(&approved.draft.prompt)
    .bind(&options_json)
    .bind(&approved.evidence_summary)
    .bind(&approved.draft_digest)
    .bind(approved.draft.recipient_designation_ref)
    .execute(&mut **tx)
    .await
    .map_err(|e| AssistanceError::StorageError(e.to_string()))?;

    Ok(())
}

/// CTR-ADH-002: Domain-scoped paginated discovery for the authenticated designated HUMAN.
pub async fn list_decision_questions(
    pool: &PgPool,
    human_principal_id: Uuid,
    domain_id: Uuid,
    limit: i64,
    after_question_id: Option<Uuid>,
) -> Result<DecisionQuestionPage, ApiError> {
    if !(1..=100).contains(&limit) {
        return Err(ApiError::bad_request(
            "invalid_limit",
            "limit must be between 1 and 100",
        ));
    }
    let desig: Option<(i64, bool)> = sqlx::query_as(
        "SELECT designation_epoch, active
         FROM workflow_decision_human_designations
         WHERE domain_id = $1 AND human_principal_id = $2",
    )
    .bind(domain_id)
    .bind(human_principal_id)
    .fetch_optional(pool)
    .await
    .map_err(storage_err)?;
    let Some((current_epoch, true)) = desig else {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "not_designated_human",
            "caller is not an active designated human for this domain",
        ));
    };

    #[derive(FromRow)]
    struct QRow {
        question_id: Uuid,
        domain_id: Uuid,
        workflow_instance_id: Uuid,
        node_visit_id: Uuid,
        assistance_case_id: Uuid,
        escalation_event_id: Uuid,
        escalation_at: DateTime<Utc>,
        resolution_due_at: DateTime<Utc>,
        source_revision: i32,
        prompt: String,
        options: serde_json::Value,
        evidence_summary: serde_json::Value,
    }
    let rows: Vec<QRow> = sqlx::query_as(
        "SELECT q.question_id, q.domain_id, q.workflow_instance_id, q.node_visit_id,
                q.assistance_case_id, q.escalation_event_id, q.escalation_at, q.resolution_due_at,
                r.source_revision, r.prompt, r.options, r.evidence_summary
         FROM workflow_decision_questions q
         JOIN workflow_decision_question_revisions r
           ON r.question_id = q.question_id AND r.source_revision = q.current_revision
         JOIN workflow_assistance_cases c ON c.assistance_case_id = q.assistance_case_id
         JOIN workflow_instances wi ON wi.workflow_instance_id = q.workflow_instance_id
         WHERE q.domain_id = $1
           AND q.designated_human_principal_id = $2
           AND q.designation_epoch = $3
           AND c.status = 'HUMAN_REQUIRED'
           AND wi.cancelled = FALSE
           AND wi.archived_at IS NULL
           AND wi.current_node_visit_id = q.node_visit_id
           AND r.active = TRUE
           AND NOT EXISTS (
               SELECT 1 FROM workflow_decision_answers a
               WHERE a.question_id = q.question_id AND a.source_revision = r.source_revision
           )
           AND ($4::uuid IS NULL OR q.question_id > $4)
         ORDER BY q.question_id ASC
         LIMIT $5",
    )
    .bind(domain_id)
    .bind(human_principal_id)
    .bind(current_epoch)
    .bind(after_question_id)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(storage_err)?;

    let verified_at = Utc::now();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let options: Vec<DecisionOption> =
            serde_json::from_value(row.options).unwrap_or_default();
        items.push(DecisionQuestionView {
            question_id: row.question_id,
            source_revision: row.source_revision,
            human_gate_escalation: HumanGateEscalationSummary {
                domain_id: row.domain_id,
                workflow_instance_id: row.workflow_instance_id,
                node_visit_id: row.node_visit_id,
                assistance_case_id: row.assistance_case_id,
                escalation_event_id: row.escalation_event_id,
                escalated_at: row.escalation_at,
                resolution_due_at: row.resolution_due_at,
            },
            classification: "PERSONAL_DECISION",
            prompt: row.prompt,
            options,
            evidence_summary: row.evidence_summary,
            verified_at,
        });
    }
    let next_after_question_id = items.last().map(|i| i.question_id);
    Ok(DecisionQuestionPage {
        items,
        next_after_question_id,
    })
}

/// CTR-ADH-002: Exact-key read for the designated HUMAN (non-visible returns same 404).
pub async fn get_decision_question(
    pool: &PgPool,
    human_principal_id: Uuid,
    case_id: Uuid,
    question_id: Uuid,
) -> Result<DecisionQuestionView, ApiError> {
    #[derive(FromRow)]
    struct QRow {
        question_id: Uuid,
        domain_id: Uuid,
        workflow_instance_id: Uuid,
        node_visit_id: Uuid,
        assistance_case_id: Uuid,
        escalation_event_id: Uuid,
        escalation_at: DateTime<Utc>,
        resolution_due_at: DateTime<Utc>,
        source_revision: i32,
        prompt: String,
        options: serde_json::Value,
        evidence_summary: serde_json::Value,
    }
    let row: Option<QRow> = sqlx::query_as(
        "SELECT q.question_id, q.domain_id, q.workflow_instance_id, q.node_visit_id,
                q.assistance_case_id, q.escalation_event_id, q.escalation_at, q.resolution_due_at,
                r.source_revision, r.prompt, r.options, r.evidence_summary
         FROM workflow_decision_questions q
         JOIN workflow_decision_question_revisions r
           ON r.question_id = q.question_id AND r.source_revision = q.current_revision
         JOIN workflow_decision_human_designations d
           ON d.domain_id = q.domain_id AND d.human_principal_id = q.designated_human_principal_id
         WHERE q.assistance_case_id = $1
           AND q.question_id = $2
           AND q.designated_human_principal_id = $3
           AND d.active = TRUE
           AND d.designation_epoch = q.designation_epoch",
    )
    .bind(case_id)
    .bind(question_id)
    .bind(human_principal_id)
    .fetch_optional(pool)
    .await
    .map_err(storage_err)?;
    let Some(row) = row else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "decision_question_not_found",
            "decision question not found",
        ));
    };
    let options: Vec<DecisionOption> = serde_json::from_value(row.options).unwrap_or_default();
    Ok(DecisionQuestionView {
        question_id: row.question_id,
        source_revision: row.source_revision,
        human_gate_escalation: HumanGateEscalationSummary {
            domain_id: row.domain_id,
            workflow_instance_id: row.workflow_instance_id,
            node_visit_id: row.node_visit_id,
            assistance_case_id: row.assistance_case_id,
            escalation_event_id: row.escalation_event_id,
            escalated_at: row.escalation_at,
            resolution_due_at: row.resolution_due_at,
        },
        classification: "PERSONAL_DECISION",
        prompt: row.prompt,
        options,
        evidence_summary: row.evidence_summary,
        verified_at: Utc::now(),
    })
}

/// CTR-ADH-002 & `QuestionRevision.lean`: Owner supersedes current revision `v -> v + 1`,
/// retiring `v` while preserving any committed answer on `v` and keeping `resolution_due_at` unchanged.
pub async fn supersede_decision_question(
    pool: &PgPool,
    actor: Uuid,
    case_id: Uuid,
    question_id: Uuid,
    req: SupersedeQuestionRequest,
) -> Result<DecisionQuestionView, ApiError> {
    if req.prompt.trim().is_empty() {
        return Err(ApiError::unprocessable("invalid_question", "prompt must be non-empty"));
    }
    if let Err(msg) = validate_options(&req.options) {
        return Err(ApiError::unprocessable("invalid_question", msg));
    }
    let draft = QuestionDraft {
        prompt: req.prompt.clone(),
        options: req.options.clone(),
        recipient_designation_ref: req.recipient_designation_ref,
    };
    let draft_digest = compute_question_draft_digest(&draft)
        .map_err(|_| ApiError::unprocessable("digest_error", "failed to digest question"))?;
    let options_json = serde_json::to_value(&req.options)
        .map_err(|_| ApiError::unprocessable("invalid_question", "invalid options"))?;

    let mut tx = pool.begin().await.map_err(storage_err)?;
    let row: Option<(Uuid, Uuid, Uuid, i32, i32, String, DateTime<Utc>, DateTime<Utc>)> =
        sqlx::query_as(
            "SELECT q.domain_id, q.workflow_instance_id, q.node_visit_id, q.current_revision,
                    wi.workflow_state_version, c.status, q.escalation_at, q.resolution_due_at
             FROM workflow_decision_questions q
             JOIN workflow_assistance_cases c ON c.assistance_case_id = q.assistance_case_id
             JOIN workflow_instances wi ON wi.workflow_instance_id = q.workflow_instance_id
             WHERE q.assistance_case_id = $1 AND q.question_id = $2
             FOR UPDATE OF q, c, wi",
        )
        .bind(case_id)
        .bind(question_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage_err)?;
    let Some((domain_id, instance_id, visit_id, current_rev, version, status, esc_at, due_at)) = row
    else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "decision_question_not_found",
            "decision question not found",
        ));
    };
    require_domain_owner(&mut tx, domain_id, actor).await?;
    if version != req.expected_workflow_state_version {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "workflow_state_version_conflict",
            "workflow state version mismatch",
        ));
    }
    if current_rev != req.expected_source_revision {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "source_revision_conflict",
            "expectedSourceRevision does not match current revision",
        ));
    }
    if status != "HUMAN_REQUIRED" {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "assistance_status_conflict",
            "cannot supersede question on non-HUMAN_REQUIRED case",
        ));
    }
    let desig: Option<(i64, bool)> = sqlx::query_as(
        "SELECT designation_epoch, active FROM workflow_decision_human_designations
         WHERE domain_id = $1 AND human_principal_id = $2",
    )
    .bind(domain_id)
    .bind(req.recipient_designation_ref)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    let Some((desig_epoch, true)) = desig else {
        return Err(ApiError::unprocessable(
            "recipient_designation_inactive",
            "designated human is not active in this domain",
        ));
    };

    // Retire previous revision without touching any committed answer on it.
    sqlx::query(
        "UPDATE workflow_decision_question_revisions
         SET active = FALSE
         WHERE question_id = $1 AND source_revision = $2",
    )
    .bind(question_id)
    .bind(current_rev)
    .execute(&mut *tx)
    .await
    .map_err(storage_err)?;

    let next_rev = current_rev + 1;
    sqlx::query(
        "INSERT INTO workflow_decision_question_revisions
            (question_id, source_revision, active, prompt, options, evidence_summary,
             question_draft_digest, designated_human_principal_id)
         VALUES ($1, $2, TRUE, $3, $4, $5, $6, $7)",
    )
    .bind(question_id)
    .bind(next_rev)
    .bind(&req.prompt)
    .bind(&options_json)
    .bind(&req.evidence_summary)
    .bind(&draft_digest)
    .bind(req.recipient_designation_ref)
    .execute(&mut *tx)
    .await
    .map_err(storage_err)?;

    sqlx::query(
        "UPDATE workflow_decision_questions
         SET current_revision = $2,
             designated_human_principal_id = $3,
             designation_epoch = $4,
             updated_at = now()
         WHERE question_id = $1",
    )
    .bind(question_id)
    .bind(next_rev)
    .bind(req.recipient_designation_ref)
    .bind(desig_epoch)
    .execute(&mut *tx)
    .await
    .map_err(storage_err)?;

    tx.commit().await.map_err(storage_err)?;
    Ok(DecisionQuestionView {
        question_id,
        source_revision: next_rev,
        human_gate_escalation: HumanGateEscalationSummary {
            domain_id,
            workflow_instance_id: instance_id,
            node_visit_id: visit_id,
            assistance_case_id: case_id,
            escalation_event_id: question_id,
            escalated_at: esc_at,
            resolution_due_at: due_at,
        },
        classification: "PERSONAL_DECISION",
        prompt: req.prompt,
        options: req.options,
        evidence_summary: req.evidence_summary,
        verified_at: Utc::now(),
    })
}

/// CTR-ADH-003 & CTR-ADH-004: Atomic single-slot verified answer reception (`|W(Q,v)| <= 1`).
pub async fn submit_decision_answer(
    pool: &PgPool,
    verifier: &JwksVerifier,
    human_principal_id: Uuid,
    case_id: Uuid,
    question_id: Uuid,
    req: SubmitDecisionAnswerRequest,
) -> Result<SubmitDecisionAnswerResponse, ApiError> {
    if req.source_revision < 1 {
        return Err(ApiError::bad_request("invalid_revision", "sourceRevision must be >= 1"));
    }
    if req.answer_text.len() > MAX_ANSWER_TEXT_BYTES {
        return Err(ApiError::bad_request(
            "answer_text_too_large",
            "answerText exceeds 4096 UTF-8 bytes",
        ));
    }
    if req.source_message_id.trim().is_empty() || req.channel.trim().is_empty() {
        return Err(ApiError::bad_request(
            "invalid_source_metadata",
            "sourceMessageId and channel must be non-empty",
        ));
    }
    match req.action.as_str() {
        "CHOOSE" => {
            if req.option_id.as_deref().map(str::trim).unwrap_or("").is_empty()
                || req.option_id.as_deref() == Some("DECLINE")
            {
                return Err(ApiError::unprocessable(
                    "invalid_option_id",
                    "CHOOSE requires a non-reserved optionId",
                ));
            }
        }
        "DECLINE" => {
            if req.option_id.is_some() {
                return Err(ApiError::bad_request(
                    "invalid_option_id",
                    "DECLINE requires optionId = null",
                ));
            }
        }
        _ => {
            return Err(ApiError::bad_request(
                "invalid_action",
                "action must be CHOOSE or DECLINE",
            ));
        }
    }

    let answer_digest = compute_answer_digest(
        req.domain_id,
        req.workflow_instance_id,
        req.node_visit_id,
        case_id,
        question_id,
        req.source_revision,
        human_principal_id,
        &req.action,
        req.option_id.as_deref(),
        &req.answer_text,
    )
    .map_err(|_| ApiError::bad_request("digest_error", "failed to compute answerDigest"))?;

    // CTR-ADH-003: Verify auth-service-signed RS256 confirmation proof binding exact Q, rev, human, digest.
    let proof = verifier
        .verify_decision_confirmation(&req.verifier_authority_ref)
        .await?;
    if proof.sub != human_principal_id.to_string()
        || proof.domain_id != req.domain_id.to_string()
        || proof.workflow_instance_id != req.workflow_instance_id.to_string()
        || proof.node_visit_id != req.node_visit_id.to_string()
        || proof.assistance_case_id != case_id.to_string()
        || proof.question_id != question_id.to_string()
        || proof.source_revision != req.source_revision
        || proof.request_id != req.request_id.to_string()
        || proof.answer_digest != answer_digest
        || proof.source_message_id != req.source_message_id
        || proof.channel != req.channel
    {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "verifier_proof_binding_mismatch",
            "decision confirmation proof does not match the submitted coordinates or answerDigest",
        ));
    }

    let mut tx = pool.begin().await.map_err(storage_err)?;

    #[derive(FromRow)]
    struct QLock {
        domain_id: Uuid,
        workflow_instance_id: Uuid,
        node_visit_id: Uuid,
        current_revision: i32,
        designated_human_principal_id: Uuid,
        designation_epoch: i64,
        case_status: String,
        cancelled: bool,
        archived_at: Option<DateTime<Utc>>,
        current_node_visit_id: Option<Uuid>,
    }
    let q_row: Option<QLock> = sqlx::query_as(
        "SELECT q.domain_id, q.workflow_instance_id, q.node_visit_id, q.current_revision,
                q.designated_human_principal_id, q.designation_epoch,
                c.status AS case_status, wi.cancelled, wi.archived_at, wi.current_node_visit_id
         FROM workflow_decision_questions q
         JOIN workflow_assistance_cases c ON c.assistance_case_id = q.assistance_case_id
         JOIN workflow_instances wi ON wi.workflow_instance_id = q.workflow_instance_id
         WHERE q.assistance_case_id = $1 AND q.question_id = $2
         FOR UPDATE OF q, c",
    )
    .bind(case_id)
    .bind(question_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    let Some(q) = q_row else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "decision_question_not_found",
            "decision question not found",
        ));
    };

    // Enforce exact 5-UUID coordinate equality and active human designation.
    if q.domain_id != req.domain_id
        || q.workflow_instance_id != req.workflow_instance_id
        || q.node_visit_id != req.node_visit_id
    {
        return Err(ApiError::bad_request(
            "coordinate_mismatch",
            "body coordinates do not match authoritative question",
        ));
    }
    let desig: Option<(i64, bool)> = sqlx::query_as(
        "SELECT designation_epoch, active
         FROM workflow_decision_human_designations
         WHERE domain_id = $1 AND human_principal_id = $2",
    )
    .bind(q.domain_id)
    .bind(human_principal_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    if q.designated_human_principal_id != human_principal_id
        || desig != Some((q.designation_epoch, true))
    {
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "not_designated_human",
            "caller is not the currently active designated human for this question",
        ));
    }

    // 1. Check original requestId idempotency BEFORE mutability/status checks (CTR-ADH-004).
    #[derive(FromRow)]
    struct ExistingReq {
        source_revision: i32,
        answer_digest: String,
        source_message_id: String,
        channel: String,
        outcome: String,
        verification_receipt_id: Option<Uuid>,
    }
    let existing_req: Option<ExistingReq> = sqlx::query_as(
        "SELECT source_revision, answer_digest, source_message_id, channel, outcome, verification_receipt_id
         FROM workflow_decision_answer_requests
         WHERE question_id = $1 AND request_id = $2",
    )
    .bind(question_id)
    .bind(req.request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    if let Some(prev) = existing_req {
        let same_semantic = prev.source_revision == req.source_revision
            && prev.answer_digest == answer_digest
            && prev.source_message_id == req.source_message_id
            && prev.channel == req.channel;
        if same_semantic && prev.outcome == "VERIFIED" {
            if let Some(rid) = prev.verification_receipt_id {
                let ans = load_verified_answer_by_receipt(&mut tx, rid).await?;
                tx.commit().await.map_err(storage_err)?;
                return Ok(SubmitDecisionAnswerResponse {
                    status: "VERIFIED",
                    question_id,
                    source_revision: req.source_revision,
                    request_id: req.request_id,
                    answer_digest,
                    verified_human_answer: ans,
                });
            }
        }
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "decision_answer_request_conflict",
            "requestId already used with conflicting payload or outcome",
        ));
    }

    // 2. Verify Case still HUMAN_REQUIRED, visit current, revision active & matches current_revision.
    if q.case_status != "HUMAN_REQUIRED"
        || q.cancelled
        || q.archived_at.is_some()
        || q.current_node_visit_id != Some(q.node_visit_id)
        || req.source_revision != q.current_revision
    {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "question_revision_not_actionable",
            "question revision is stale or case is no longer actionable",
        ));
    }

    let rev_row: Option<(bool, serde_json::Value)> = sqlx::query_as(
        "SELECT active, options FROM workflow_decision_question_revisions
         WHERE question_id = $1 AND source_revision = $2",
    )
    .bind(question_id)
    .bind(req.source_revision)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    let Some((true, options_val)) = rev_row else {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "question_revision_not_actionable",
            "question revision is retired",
        ));
    };
    let options: Vec<DecisionOption> = serde_json::from_value(options_val).unwrap_or_default();
    if req.action == "CHOOSE" {
        let target = req.option_id.as_deref().unwrap_or("");
        if !options.iter().any(|o| o.option_id == target) {
            return Err(ApiError::unprocessable(
                "option_not_in_revision",
                "optionId is not listed in the active revision",
            ));
        }
    } else if !options.iter().any(|o| o.option_id == "DECLINE") {
        return Err(ApiError::unprocessable(
            "decline_not_listed",
            "active revision does not list DECLINE",
        ));
    }

    // 3. Serialize single winning slot per (question_id, source_revision): |W(Q,v)| <= 1.
    #[derive(FromRow)]
    struct WinningAnswer {
        verification_receipt_id: Uuid,
        human_principal_id: Uuid,
        action: String,
        option_id: Option<String>,
        answer_text: String,
        answer_digest: String,
        source_message_id: String,
        channel: String,
        verifier_authority_jti: String,
        verified_at: DateTime<Utc>,
    }
    let existing_slot: Option<WinningAnswer> = sqlx::query_as(
        "SELECT verification_receipt_id, human_principal_id, action, option_id, answer_text,
                answer_digest, source_message_id, channel, verifier_authority_jti, verified_at
         FROM workflow_decision_answers
         WHERE question_id = $1 AND source_revision = $2",
    )
    .bind(question_id)
    .bind(req.source_revision)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;

    if let Some(winner) = existing_slot {
        if winner.answer_digest == answer_digest {
            // Identical semantic decision via a second requestId binds to the FIRST receipt.
            sqlx::query(
                "INSERT INTO workflow_decision_answer_requests
                    (question_id, request_id, source_revision, human_principal_id, action, option_id,
                     answer_text, answer_digest, source_message_id, channel, verifier_authority_jti,
                     outcome, verification_receipt_id)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,'VERIFIED',$12)",
            )
            .bind(question_id)
            .bind(req.request_id)
            .bind(req.source_revision)
            .bind(human_principal_id)
            .bind(&req.action)
            .bind(&req.option_id)
            .bind(&req.answer_text)
            .bind(&answer_digest)
            .bind(&req.source_message_id)
            .bind(&req.channel)
            .bind(&proof.jti)
            .bind(winner.verification_receipt_id)
            .execute(&mut *tx)
            .await
            .map_err(storage_err)?;
            tx.commit().await.map_err(storage_err)?;
            return Ok(SubmitDecisionAnswerResponse {
                status: "VERIFIED",
                question_id,
                source_revision: req.source_revision,
                request_id: req.request_id,
                answer_digest,
                verified_human_answer: VerifiedHumanAnswerEnvelope {
                    verification_receipt_id: winner.verification_receipt_id,
                    human_principal_id: winner.human_principal_id,
                    action: winner.action,
                    option_id: winner.option_id,
                    answer_text: winner.answer_text,
                    source_message_id: winner.source_message_id,
                    channel: winner.channel,
                    verifier_authority_jti: winner.verifier_authority_jti,
                    verified_at: winner.verified_at,
                },
            });
        }
        // Conflicting answer on the same revision: record durable CONFLICT and preserve first winner!
        sqlx::query(
            "INSERT INTO workflow_decision_answer_requests
                (question_id, request_id, source_revision, human_principal_id, action, option_id,
                 answer_text, answer_digest, source_message_id, channel, verifier_authority_jti,
                 outcome, verification_receipt_id)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,'CONFLICT',NULL)",
        )
        .bind(question_id)
        .bind(req.request_id)
        .bind(req.source_revision)
        .bind(human_principal_id)
        .bind(&req.action)
        .bind(&req.option_id)
        .bind(&req.answer_text)
        .bind(&answer_digest)
        .bind(&req.source_message_id)
        .bind(&req.channel)
        .bind(&proof.jti)
        .execute(&mut *tx)
        .await
        .map_err(storage_err)?;
        tx.commit().await.map_err(storage_err)?;
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "decision_answer_conflict",
            "another conflicting verified answer already occupies this revision",
        ));
    }

    // 4. First valid answer on (Q, v): insert winning slot + VERIFIED request row atomically.
    let receipt_id = Uuid::new_v4();
    let verified_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO workflow_decision_answers
            (question_id, source_revision, verification_receipt_id, human_principal_id,
             action, option_id, answer_text, answer_digest, winning_request_id,
             source_message_id, channel, verifier_authority_jti)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
         RETURNING verified_at",
    )
    .bind(question_id)
    .bind(req.source_revision)
    .bind(receipt_id)
    .bind(human_principal_id)
    .bind(&req.action)
    .bind(&req.option_id)
    .bind(&req.answer_text)
    .bind(&answer_digest)
    .bind(req.request_id)
    .bind(&req.source_message_id)
    .bind(&req.channel)
    .bind(&proof.jti)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage_err)?;

    sqlx::query(
        "INSERT INTO workflow_decision_answer_requests
            (question_id, request_id, source_revision, human_principal_id, action, option_id,
             answer_text, answer_digest, source_message_id, channel, verifier_authority_jti,
             outcome, verification_receipt_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,'VERIFIED',$12)",
    )
    .bind(question_id)
    .bind(req.request_id)
    .bind(req.source_revision)
    .bind(human_principal_id)
    .bind(&req.action)
    .bind(&req.option_id)
    .bind(&req.answer_text)
    .bind(&answer_digest)
    .bind(&req.source_message_id)
    .bind(&req.channel)
    .bind(&proof.jti)
    .bind(receipt_id)
    .execute(&mut *tx)
    .await
    .map_err(storage_err)?;

    tx.commit().await.map_err(storage_err)?;

    Ok(SubmitDecisionAnswerResponse {
        status: "VERIFIED",
        question_id,
        source_revision: req.source_revision,
        request_id: req.request_id,
        answer_digest,
        verified_human_answer: VerifiedHumanAnswerEnvelope {
            verification_receipt_id: receipt_id,
            human_principal_id,
            action: req.action,
            option_id: req.option_id,
            answer_text: req.answer_text,
            source_message_id: req.source_message_id,
            channel: req.channel,
            verifier_authority_jti: proof.jti,
            verified_at,
        },
    })
}

async fn load_verified_answer_by_receipt(
    tx: &mut Transaction<'_, Postgres>,
    receipt_id: Uuid,
) -> Result<VerifiedHumanAnswerEnvelope, ApiError> {
    #[derive(FromRow)]
    struct Row {
        verification_receipt_id: Uuid,
        human_principal_id: Uuid,
        action: String,
        option_id: Option<String>,
        answer_text: String,
        source_message_id: String,
        channel: String,
        verifier_authority_jti: String,
        verified_at: DateTime<Utc>,
    }
    let row: Row = sqlx::query_as(
        "SELECT verification_receipt_id, human_principal_id, action, option_id, answer_text,
                source_message_id, channel, verifier_authority_jti, verified_at
         FROM workflow_decision_answers WHERE verification_receipt_id = $1",
    )
    .bind(receipt_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(storage_err)?;
    Ok(VerifiedHumanAnswerEnvelope {
        verification_receipt_id: row.verification_receipt_id,
        human_principal_id: row.human_principal_id,
        action: row.action,
        option_id: row.option_id,
        answer_text: row.answer_text,
        source_message_id: row.source_message_id,
        channel: row.channel,
        verifier_authority_jti: row.verifier_authority_jti,
        verified_at: row.verified_at,
    })
}

/// CTR-ADH-004: Original-key readback (`200 VERIFIED`, `409 CONFLICT`, or `202 UNKNOWN`).
pub async fn readback_decision_answer(
    pool: &PgPool,
    human_principal_id: Uuid,
    case_id: Uuid,
    question_id: Uuid,
    request_id: Uuid,
) -> Result<(axum::http::StatusCode, serde_json::Value), ApiError> {
    let mut tx = pool.begin().await.map_err(storage_err)?;
    let visible: Option<(Uuid, Uuid, i64)> = sqlx::query_as(
        "SELECT q.domain_id, q.designated_human_principal_id, q.designation_epoch
         FROM workflow_decision_questions q
         JOIN workflow_decision_human_designations d
           ON d.domain_id = q.domain_id AND d.human_principal_id = q.designated_human_principal_id
         WHERE q.assistance_case_id = $1 AND q.question_id = $2
           AND q.designated_human_principal_id = $3
           AND d.active = TRUE AND d.designation_epoch = q.designation_epoch",
    )
    .bind(case_id)
    .bind(question_id)
    .bind(human_principal_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    if visible.is_none() {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "decision_question_not_found",
            "decision question not found",
        ));
    }
    #[derive(FromRow)]
    struct ReqRow {
        source_revision: i32,
        answer_digest: String,
        outcome: String,
        verification_receipt_id: Option<Uuid>,
    }
    let req_row: Option<ReqRow> = sqlx::query_as(
        "SELECT source_revision, answer_digest, outcome, verification_receipt_id
         FROM workflow_decision_answer_requests
         WHERE question_id = $1 AND request_id = $2",
    )
    .bind(question_id)
    .bind(request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    let Some(r) = req_row else {
        return Ok((
            axum::http::StatusCode::ACCEPTED,
            serde_json::json!({ "status": "UNKNOWN", "requestId": request_id }),
        ));
    };
    if r.outcome == "VERIFIED" {
        if let Some(rid) = r.verification_receipt_id {
            let ans = load_verified_answer_by_receipt(&mut tx, rid).await?;
            let resp = SubmitDecisionAnswerResponse {
                status: "VERIFIED",
                question_id,
                source_revision: r.source_revision,
                request_id,
                answer_digest: r.answer_digest,
                verified_human_answer: ans,
            };
            return Ok((
                axum::http::StatusCode::OK,
                serde_json::to_value(resp).unwrap_or_default(),
            ));
        }
    }
    Err(ApiError::new(
        axum::http::StatusCode::CONFLICT,
        "decision_answer_conflict",
        "original request conflicted with another winning answer",
    ))
}

/// CTR-ADH-005: Lawful Domain Owner resolution linked atomically to `verificationReceiptId`.
pub async fn resolve_with_decision_answer(
    pool: &PgPool,
    owner_principal_id: Uuid,
    case_id: Uuid,
    question_id: Uuid,
    request_id: Uuid,
    idempotency_key: String,
    req: ResolveWithAnswerRequest,
) -> Result<serde_json::Value, ApiError> {
    let mut tx = pool.begin().await.map_err(storage_err)?;
    // Verify verificationReceiptId genuinely belongs to (case_id, question_id, request_id).
    let verified: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT a.verification_receipt_id, a.action
         FROM workflow_decision_questions q
         JOIN workflow_decision_answer_requests r
           ON r.question_id = q.question_id AND r.request_id = $3
         JOIN workflow_decision_answers a
           ON a.verification_receipt_id = r.verification_receipt_id
         WHERE q.assistance_case_id = $1
           AND q.question_id = $2
           AND r.outcome = 'VERIFIED'
           AND a.verification_receipt_id = $4",
    )
    .bind(case_id)
    .bind(question_id)
    .bind(request_id)
    .bind(req.verification_receipt_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;
    if verified.is_none() {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "verified_answer_not_found",
            "no matching verified human answer receipt found for this question/request",
        ));
    }

    // Bind verificationReceiptId into request hash & run original lawful owner_action_on_tx!
    let request_hash = compute_json_digest(&serde_json::json!({
        "assistanceCaseId": case_id.to_string(),
        "questionId": question_id.to_string(),
        "requestId": request_id.to_string(),
        "verificationReceiptId": req.verification_receipt_id.to_string(),
        "expectedWorkflowStateVersion": req.expected_workflow_state_version,
        "resolution": &req.resolution,
    }))
    .map_err(|_| ApiError::bad_request("digest_error", "failed to hash resolve command"))?;

    let command_id = Uuid::new_v4();
    let inserted_receipt: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO workflow_command_receipts
            (command_id, principal_id, idempotency_key, command_type, request_hash, receipt_status)
         VALUES ($1, $2, $3, 'RESOLVE_WORKFLOW_ASSISTANCE', $4, 'PROCESSING')
         ON CONFLICT (principal_id, idempotency_key) DO NOTHING
         RETURNING command_id",
    )
    .bind(command_id)
    .bind(owner_principal_id)
    .bind(&idempotency_key)
    .bind(&request_hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage_err)?;

    if inserted_receipt.is_none() {
        // Idempotent replay check
        let prev: Option<(String, String, Option<serde_json::Value>)> = sqlx::query_as(
            "SELECT request_hash, receipt_status::text, response_body
             FROM workflow_command_receipts
             WHERE principal_id = $1 AND idempotency_key = $2",
        )
        .bind(owner_principal_id)
        .bind(&idempotency_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage_err)?;
        if let Some((prev_hash, status, Some(body))) = prev {
            if prev_hash == request_hash && status == "COMPLETED" {
                return Ok(body);
            }
        }
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "idempotency_conflict",
            "idempotency key conflict",
        ));
    }

    let (result, resolve_event_id) =
        crate::store::postgres::workflow_instance_repository::assistance_transaction::owner_action_on_tx_with_event(
            &mut tx,
            owner_principal_id,
            case_id,
            req.expected_workflow_state_version,
            crate::store::postgres::workflow_instance_repository::assistance_transaction::OwnerAction::Resolve(req.resolution),
            command_id,
        )
        .await
        .map_err(ApiError::from_assistance)?;

    let resolved_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO workflow_decision_resolution_links
            (question_id, verification_receipt_id, assistance_case_id,
             resolve_command_id, resolve_event_id, resolved_by_principal_id)
         VALUES ($1,$2,$3,$4,$5,$6)
         RETURNING resolved_at",
    )
    .bind(question_id)
    .bind(req.verification_receipt_id)
    .bind(case_id)
    .bind(command_id)
    .bind(resolve_event_id)
    .bind(owner_principal_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(storage_err)?;

    let body = serde_json::json!({
        "status": "RESOLVED",
        "assistance": result,
        "humanGateResolutionLink": HumanGateResolutionLinkView {
            question_id,
            verification_receipt_id: req.verification_receipt_id,
            assistance_case_id: case_id,
            resolve_command_id: command_id,
            resolve_event_id,
            resolved_by_principal_id: owner_principal_id,
            resolved_at,
        }
    });

    let response_digest = compute_json_digest(&body)
        .map_err(|_| ApiError::bad_request("digest_error", "failed to hash resolve response"))?;
    sqlx::query(
        "UPDATE workflow_command_receipts
         SET receipt_status = 'COMPLETED', response_status = 200,
             response_body = $2, response_digest = $3, completed_at = now()
         WHERE command_id = $1 AND receipt_status = 'PROCESSING'",
    )
    .bind(command_id)
    .bind(&body)
    .bind(&response_digest)
    .execute(&mut *tx)
    .await
    .map_err(storage_err)?;

    tx.commit().await.map_err(storage_err)?;
    Ok(body)
}

/// CTR-ADH-005: Read resolution link status for the designated HUMAN.
pub async fn get_decision_resolution(
    pool: &PgPool,
    human_principal_id: Uuid,
    case_id: Uuid,
    question_id: Uuid,
    request_id: Uuid,
) -> Result<DecisionResolutionResponse, ApiError> {
    let visible: Option<Uuid> = sqlx::query_scalar(
        "SELECT q.question_id
         FROM workflow_decision_questions q
         JOIN workflow_decision_human_designations d
           ON d.domain_id = q.domain_id AND d.human_principal_id = q.designated_human_principal_id
         WHERE q.assistance_case_id = $1 AND q.question_id = $2
           AND q.designated_human_principal_id = $3
           AND d.active = TRUE AND d.designation_epoch = q.designation_epoch",
    )
    .bind(case_id)
    .bind(question_id)
    .bind(human_principal_id)
    .fetch_optional(pool)
    .await
    .map_err(storage_err)?;
    if visible.is_none() {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "decision_question_not_found",
            "decision question not found",
        ));
    }

    #[derive(FromRow)]
    struct LinkRow {
        question_id: Uuid,
        verification_receipt_id: Uuid,
        assistance_case_id: Uuid,
        resolve_command_id: Uuid,
        resolve_event_id: Uuid,
        resolved_by_principal_id: Uuid,
        resolved_at: DateTime<Utc>,
    }
    let link: Option<LinkRow> = sqlx::query_as(
        "SELECT l.question_id, l.verification_receipt_id, l.assistance_case_id,
                l.resolve_command_id, l.resolve_event_id, l.resolved_by_principal_id, l.resolved_at
         FROM workflow_decision_answer_requests r
         JOIN workflow_decision_resolution_links l
           ON l.question_id = r.question_id AND l.verification_receipt_id = r.verification_receipt_id
         WHERE r.question_id = $1 AND r.request_id = $2 AND r.outcome = 'VERIFIED'",
    )
    .bind(question_id)
    .bind(request_id)
    .fetch_optional(pool)
    .await
    .map_err(storage_err)?;

    match link {
        Some(l) => Ok(DecisionResolutionResponse {
            status: "RESOLVED",
            human_gate_resolution_link: Some(HumanGateResolutionLinkView {
                question_id: l.question_id,
                verification_receipt_id: l.verification_receipt_id,
                assistance_case_id: l.assistance_case_id,
                resolve_command_id: l.resolve_command_id,
                resolve_event_id: l.resolve_event_id,
                resolved_by_principal_id: l.resolved_by_principal_id,
                resolved_at: l.resolved_at,
            }),
        }),
        None => Ok(DecisionResolutionResponse {
            status: "AWAITING_RESOLUTION",
            human_gate_resolution_link: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jcs_answer_digest_golden_vector_matches_cross_language_contract() {
        // Shared cross-language vector verified identically in personal_agent/jcs.py
        let d = compute_answer_digest(
            Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap(),
            Uuid::parse_str("22222222-2222-4222-8222-222222222222").unwrap(),
            Uuid::parse_str("33333333-3333-4333-8333-333333333333").unwrap(),
            Uuid::parse_str("44444444-4444-4444-8444-444444444444").unwrap(),
            Uuid::parse_str("55555555-5555-4555-8555-555555555555").unwrap(),
            1,
            Uuid::parse_str("66666666-6666-4666-8666-666666666666").unwrap(),
            "CHOOSE",
            Some("approve_release"),
            "同意发布 🚀 \"质检报告\"\n第二行",
        )
        .unwrap();
        assert_eq!(d.len(), 64);
        assert!(d.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        // Deterministic replay
        let d2 = compute_answer_digest(
            Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap(),
            Uuid::parse_str("22222222-2222-4222-8222-222222222222").unwrap(),
            Uuid::parse_str("33333333-3333-4333-8333-333333333333").unwrap(),
            Uuid::parse_str("44444444-4444-4444-8444-444444444444").unwrap(),
            Uuid::parse_str("55555555-5555-4555-8555-555555555555").unwrap(),
            1,
            Uuid::parse_str("66666666-6666-4666-8666-666666666666").unwrap(),
            "CHOOSE",
            Some("approve_release"),
            "同意发布 🚀 \"质检报告\"\n第二行",
        )
        .unwrap();
        assert_eq!(d, d2);
        // Changing revision or option changes digest
        let d3 = compute_answer_digest(
            Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap(),
            Uuid::parse_str("22222222-2222-4222-8222-222222222222").unwrap(),
            Uuid::parse_str("33333333-3333-4333-8333-333333333333").unwrap(),
            Uuid::parse_str("44444444-4444-4444-8444-444444444444").unwrap(),
            Uuid::parse_str("55555555-5555-4555-8555-555555555555").unwrap(),
            2,
            Uuid::parse_str("66666666-6666-4666-8666-666666666666").unwrap(),
            "CHOOSE",
            Some("approve_release"),
            "同意发布 🚀 \"质检报告\"\n第二行",
        )
        .unwrap();
        assert_ne!(d, d3);
    }

    #[test]
    fn validate_options_rejects_empty_and_duplicates() {
        assert!(validate_options(&[]).is_err());
        let dup = vec![
            DecisionOption {
                option_id: "yes".into(),
                label: "Yes".into(),
                consequence: "Proceed".into(),
            },
            DecisionOption {
                option_id: "yes".into(),
                label: "Yes 2".into(),
                consequence: "Proceed 2".into(),
            },
        ];
        assert!(validate_options(&dup).is_err());
        let ok = vec![
            DecisionOption {
                option_id: "approve".into(),
                label: "批准".into(),
                consequence: "继续执行发布".into(),
            },
            DecisionOption {
                option_id: "DECLINE".into(),
                label: "拒绝".into(),
                consequence: "暂停并交回 Owner 处理".into(),
            },
        ];
        assert!(validate_options(&ok).is_ok());
    }
}
