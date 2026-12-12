//! HTTP handlers for accepted `SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1` (CTR-ADH-001..007).

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use uuid::Uuid;

use crate::auth::{AuthenticatedDecisionHuman, AuthenticatedPrincipal};
use crate::http::error::ApiError;
use crate::http::AppState;
use crate::store::postgres::decision_handoff::{
    self, PutCustodyRequest, PutDecisionRoutingRequest, ResolveWithAnswerRequest,
    SubmitDecisionAnswerRequest, SupersedeQuestionRequest,
};

fn require_scope(principal: &AuthenticatedPrincipal, scope: &str) -> Result<(), ApiError> {
    if principal.has_scope(scope) {
        Ok(())
    } else {
        Err(ApiError::forbidden())
    }
}

fn parse_uuid(raw: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw).map_err(|_| ApiError::bad_request("invalid_uuid", "invalid UUID path parameter"))
}

fn idempotency_key(headers: &HeaderMap) -> Result<String, ApiError> {
    let val = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::bad_request("missing_idempotency_key", "Idempotency-Key header is required"))?;
    Ok(val.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SetCohortBody {
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SetHumanDesignationBody {
    pub human_principal_id: Uuid,
    pub active: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ListDecisionQuestionsQuery {
    pub domain_id: Uuid,
    pub limit: Option<i64>,
    pub after_question_id: Option<Uuid>,
}

pub(crate) async fn set_domain_cohort(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(domain_id): Path<String>,
    payload: Result<Json<SetCohortBody>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let domain_id = parse_uuid(&domain_id)?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let result =
        decision_handoff::set_domain_cohort(&state.pool, domain_id, body.enabled, principal.principal_id.into_uuid()).await?;
    Ok((StatusCode::OK, Json(result)))
}

pub(crate) async fn set_human_designation(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(domain_id): Path<String>,
    payload: Result<Json<SetHumanDesignationBody>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let domain_id = parse_uuid(&domain_id)?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let result = decision_handoff::set_human_designation(
        &state.pool,
        domain_id,
        body.human_principal_id,
        body.active,
        principal.principal_id.into_uuid(),
    )
    .await?;
    Ok((StatusCode::OK, Json(result)))
}

pub(crate) async fn put_decision_routing(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(case_id): Path<String>,
    headers: HeaderMap,
    payload: Result<Json<PutDecisionRoutingRequest>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let case_id = parse_uuid(&case_id)?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let key = idempotency_key(&headers)?;
    let result = decision_handoff::put_decision_routing_with_key(
        &state.pool,
        principal.principal_id.into_uuid(),
        case_id,
        &key,
        body,
    )
    .await?;
    Ok((StatusCode::OK, Json(result)))
}

pub(crate) async fn get_decision_routing(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(case_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.read")?;
    let case_id = parse_uuid(&case_id)?;
    let result = decision_handoff::get_decision_routing(
        &state.pool,
        principal.principal_id.into_uuid(),
        case_id,
    )
    .await?;
    Ok((StatusCode::OK, Json(result)))
}

pub(crate) async fn put_custody(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path((case_id, decision_revision, request_id)): Path<(String, i32, String)>,
    payload: Result<Json<PutCustodyRequest>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let case_id = parse_uuid(&case_id)?;
    let request_id = parse_uuid(&request_id)?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let result = decision_handoff::put_custody(
        &state.pool,
        principal.principal_id.into_uuid(),
        case_id,
        decision_revision,
        request_id,
        body,
    )
    .await?;
    Ok((StatusCode::OK, Json(result)))
}

/// CTR-ADH-002: Scoped discovery for authenticated designated HUMAN ONLY.
pub(crate) async fn list_decision_questions(
    State(state): State<AppState>,
    AuthenticatedDecisionHuman(human): AuthenticatedDecisionHuman,
    query: Result<Query<ListDecisionQuestionsQuery>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&human, "workflow.decision.read")?;
    let Query(q) = query.map_err(ApiError::from_query_rejection)?;
    let page = decision_handoff::list_decision_questions(
        &state.pool,
        human.principal_id.into_uuid(),
        q.domain_id,
        q.limit.unwrap_or(50),
        q.after_question_id,
    )
    .await?;
    Ok((StatusCode::OK, Json(page)))
}

/// CTR-ADH-002: Exact-key read for authenticated designated HUMAN ONLY.
pub(crate) async fn get_decision_question(
    State(state): State<AppState>,
    AuthenticatedDecisionHuman(human): AuthenticatedDecisionHuman,
    Path((case_id, question_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&human, "workflow.decision.read")?;
    let case_id = parse_uuid(&case_id)?;
    let question_id = parse_uuid(&question_id)?;
    let view = decision_handoff::get_decision_question(
        &state.pool,
        human.principal_id.into_uuid(),
        case_id,
        question_id,
    )
    .await?;
    Ok((StatusCode::OK, Json(view)))
}

/// CTR-ADH-002: Domain Owner revision supersede (`v -> v + 1`).
pub(crate) async fn supersede_decision_question(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path((case_id, question_id)): Path<(String, String)>,
    headers: HeaderMap,
    payload: Result<Json<SupersedeQuestionRequest>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let case_id = parse_uuid(&case_id)?;
    let question_id = parse_uuid(&question_id)?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let key = idempotency_key(&headers)?;
    let view = decision_handoff::supersede_decision_question(
        &state.pool,
        principal.principal_id.into_uuid(),
        case_id,
        question_id,
        &key,
        body,
    )
    .await?;
    Ok((StatusCode::OK, Json(view)))
}

/// CTR-ADH-003 & CTR-ADH-004: Authenticated designated HUMAN submits signed verified answer.
pub(crate) async fn submit_decision_answer(
    State(state): State<AppState>,
    AuthenticatedDecisionHuman(human): AuthenticatedDecisionHuman,
    Path((case_id, question_id)): Path<(String, String)>,
    payload: Result<Json<SubmitDecisionAnswerRequest>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&human, "workflow.decision.answer")?;
    let case_id = parse_uuid(&case_id)?;
    let question_id = parse_uuid(&question_id)?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let resp = decision_handoff::submit_decision_answer(
        &state.pool,
        &state.auth_verifier,
        human.principal_id.into_uuid(),
        case_id,
        question_id,
        body,
    )
    .await?;
    Ok((StatusCode::OK, Json(resp)))
}

/// CTR-ADH-004: Original-key readback (`200 VERIFIED`, `409 CONFLICT`, or `202 UNKNOWN`).
pub(crate) async fn readback_decision_answer(
    State(state): State<AppState>,
    AuthenticatedDecisionHuman(human): AuthenticatedDecisionHuman,
    Path((case_id, question_id, request_id)): Path<(String, String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&human, "workflow.decision.read")?;
    let case_id = parse_uuid(&case_id)?;
    let question_id = parse_uuid(&question_id)?;
    let request_id = parse_uuid(&request_id)?;
    let (status, body) = decision_handoff::readback_decision_answer(
        &state.pool,
        human.principal_id.into_uuid(),
        case_id,
        question_id,
        request_id,
    )
    .await?;
    Ok((status, Json(body)))
}

/// CTR-ADH-005: Domain Owner lawful resolution linked atomically to `verificationReceiptId`.
pub(crate) async fn resolve_with_decision_answer(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path((case_id, question_id, request_id)): Path<(String, String, String)>,
    headers: HeaderMap,
    payload: Result<Json<ResolveWithAnswerRequest>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let idempotency_key = idempotency_key(&headers)?;
    let case_id = parse_uuid(&case_id)?;
    let question_id = parse_uuid(&question_id)?;
    let request_id = parse_uuid(&request_id)?;
    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let resp = decision_handoff::resolve_with_decision_answer(
        &state.pool,
        principal.principal_id.into_uuid(),
        case_id,
        question_id,
        request_id,
        idempotency_key,
        body,
    )
    .await?;
    Ok((StatusCode::OK, Json(resp)))
}

/// CTR-ADH-005: Read resolution status (`RESOLVED` + link or `AWAITING_RESOLUTION`).
pub(crate) async fn get_decision_resolution(
    State(state): State<AppState>,
    AuthenticatedDecisionHuman(human): AuthenticatedDecisionHuman,
    Path((case_id, question_id, request_id)): Path<(String, String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&human, "workflow.decision.read")?;
    let case_id = parse_uuid(&case_id)?;
    let question_id = parse_uuid(&question_id)?;
    let request_id = parse_uuid(&request_id)?;
    let resp = decision_handoff::get_decision_resolution(
        &state.pool,
        human.principal_id.into_uuid(),
        case_id,
        question_id,
        request_id,
    )
    .await?;
    Ok((StatusCode::OK, Json(resp)))
}
