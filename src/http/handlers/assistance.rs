//! Workflow Assistance V1 HTTP adapter.

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use uuid::Uuid;

use crate::application::workflow_instance::assistance::{
    adopt_stock_owner_intake as adopt_stock_owner_intake_command, escalate_assistance_to_human,
    get_assistance_case, get_human_required_assistance_case, list_assistance,
    list_human_required_assistance, request_assistance, resolve_assistance, AssistanceCursor,
    AssistanceListView,
};
use crate::auth::AuthenticatedPrincipal;
use crate::domain::ids::{AssistanceCaseId, NodeVisitId, WorkflowInstanceId};
use crate::domain::workflow_instance::assistance::{
    AdoptStockOwnerIntakeCommand, AssistanceCaseStatus, AssistanceError, AssistancePayload,
    EscalateAssistanceCommand, RequestAssistanceCommand, ResolveAssistanceCommand,
};
use crate::http::error::ApiError;
use crate::http::AppState;

use super::{idempotency_key, require_scope};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RequestAssistanceBody {
    current_node_visit_id: Uuid,
    expected_workflow_state_version: i32,
    request: AssistancePayload,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct EscalateAssistanceBody {
    expected_workflow_state_version: i32,
    escalation: AssistancePayload,
    #[serde(default)]
    intent_cancel_ref: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AdoptStockOwnerIntakeBody {
    current_node_visit_id: Uuid,
    expected_workflow_state_version: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ResolveAssistanceBody {
    expected_workflow_state_version: i32,
    resolution: RawResolutionPayload,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawResolutionPayload {
    message: String,
    supporting_payload: Option<Box<serde_json::value::RawValue>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AssistanceQuery {
    before_created_at: Option<String>,
    before_escalated_at: Option<String>,
    before_id: Option<Uuid>,
    limit: Option<u32>,
    status: Option<AssistanceCaseStatus>,
}

fn path_id(value: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(value).map_err(|_| {
        ApiError::bad_request("invalid_path_parameter", "path identifier must be a UUID")
    })
}

fn cursor(
    query: &AssistanceQuery,
    human_required: bool,
) -> Result<Option<AssistanceCursor>, ApiError> {
    let raw_at = if human_required {
        if query.before_created_at.is_some() {
            return Err(ApiError::unprocessable(
                "invalid_cursor",
                "human-required uses beforeEscalatedAt",
            ));
        }
        query.before_escalated_at.as_ref()
    } else {
        if query.before_escalated_at.is_some() {
            return Err(ApiError::unprocessable(
                "invalid_cursor",
                "this view uses beforeCreatedAt",
            ));
        }
        query.before_created_at.as_ref()
    };
    match (raw_at, query.before_id) {
        (None, None) => Ok(None),
        (Some(at), Some(id)) => {
            let at = chrono::DateTime::parse_from_rfc3339(at)
                .map_err(|_| {
                    ApiError::unprocessable("invalid_cursor", "cursor time must be RFC 3339")
                })?
                .with_timezone(&chrono::Utc);
            Ok(Some(AssistanceCursor { at, id }))
        }
        _ => Err(ApiError::unprocessable(
            "invalid_cursor",
            "cursor time and beforeId must be supplied together",
        )),
    }
}

pub(crate) async fn request(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(instance_id): Path<String>,
    headers: HeaderMap,
    payload: Result<Json<RequestAssistanceBody>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let idempotency_key = idempotency_key(&headers)?;
    let instance_id = path_id(&instance_id)?;
    let Json(payload) = payload.map_err(ApiError::from_json_rejection)?;
    let result = request_assistance(
        &state.pool,
        RequestAssistanceCommand {
            principal_id: principal.principal_id,
            idempotency_key,
            command_schema_version: "v1".to_string(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(instance_id),
            current_node_visit_id: NodeVisitId::from_uuid(payload.current_node_visit_id),
            expected_workflow_state_version: payload.expected_workflow_state_version,
            request: payload.request,
        },
        state.execution_control.max_assistance_per_node,
    )
    .await
    .map_err(ApiError::from_assistance)?;
    let status = if result.replayed {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((status, Json(result)))
}

pub(crate) async fn adopt_stock_owner_intake(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(case_id): Path<String>,
    headers: HeaderMap,
    payload: Result<Json<AdoptStockOwnerIntakeBody>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let idempotency_key = idempotency_key(&headers)?;
    let case_id = path_id(&case_id)?;
    let Json(payload) = payload.map_err(ApiError::from_json_rejection)?;
    let result = adopt_stock_owner_intake_command(
        &state.pool,
        AdoptStockOwnerIntakeCommand {
            principal_id: principal.principal_id,
            idempotency_key,
            command_schema_version: "v1".to_string(),
            assistance_case_id: AssistanceCaseId::from_uuid(case_id),
            current_node_visit_id: NodeVisitId::from_uuid(payload.current_node_visit_id),
            expected_workflow_state_version: payload.expected_workflow_state_version,
        },
    )
    .await
    .map_err(ApiError::from_assistance)?;
    Ok((StatusCode::OK, Json(result)))
}

pub(crate) async fn escalate(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(case_id): Path<String>,
    headers: HeaderMap,
    payload: Result<Json<EscalateAssistanceBody>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let idempotency_key = idempotency_key(&headers)?;
    let case_id = path_id(&case_id)?;
    let Json(mut payload) = payload.map_err(ApiError::from_json_rejection)?;
    if let Some(intent) = payload.intent_cancel_ref {
        let mut object = payload
            .escalation
            .supporting_payload
            .take()
            .unwrap_or_else(|| serde_json::json!({}));
        if let Some(map) = object.as_object_mut() {
            map.insert(
                "intentCancelRef".into(),
                serde_json::Value::String(intent.to_string()),
            );
        }
        payload.escalation.supporting_payload = Some(object);
    }
    // ── WPBC-T7 ↔ CTR-ADH-007 组合围栏（T7ClassificationComposition.lean）──
    // 受管 opt-in cohort 内由 `owner_action_on_tx` 执行更强的六分类原子围栏
    // （rounds>=kMax 或 oracle 不可用均绝不放行无证 HUMAN_REQUIRED，而经核验
    // 的 PERSONAL_DECISION 立即出卡、不受 rounds<kMax 误杀）；非 cohort 域保持
    // 既有 WPBC-T7 行为不变。
    let in_decision_cohort =
        crate::store::postgres::decision_handoff::is_case_in_enabled_cohort(&state.pool, case_id)
            .await
            .unwrap_or(false);
    if !in_decision_cohort {
    if let Some(cfg) = crate::t7_oracle::T7OracleConfig::from_env() {
        match crate::t7_oracle::node_context_for_case(&state.pool, case_id).await {
            Ok(Some((node_key, rounds))) => {
                match crate::t7_oracle::check_escalate(&cfg, &node_key, rounds).await {
                    crate::t7_oracle::T7Verdict::Locked { effect, rounds, k_max } => {
                        tracing::warn!(
                            case = %case_id, node = %node_key, %effect, rounds, k_max,
                            "escalate-to-human rejected by Lean T7 oracle (t3_escalation_locked) — zero assistance-case writes, zero wakes"
                        );
                        return Err(ApiError::new(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "t3_escalation_locked",
                            "T7 oracle: pure-internal node below kMax must not escalate to a human — advance with explicit assumptions or submit to internal review",
                        ));
                    }
                    crate::t7_oracle::T7Verdict::Allow { effect } => {
                        tracing::info!(case = %case_id, node = %node_key, effect = %effect, "T7 oracle allowed escalation (irreversible-external or rounds exhausted)");
                    }
                    other => {
                        tracing::warn!(case = %case_id, detail = ?other, "T7 oracle unavailable — fail-safe pass-through for external gates (audited)");
                    }
                }
            }
            Ok(None) => {
                tracing::warn!(case = %case_id, "T7 oracle: case node context unresolvable — fail-safe pass-through (audited)");
            }
            Err(e) => {
                tracing::warn!(case = %case_id, error = %e, "T7 oracle node-context query failed — fail-safe pass-through (audited)");
            }
        }
    }
    }
    let result = escalate_assistance_to_human(
        &state.pool,
        EscalateAssistanceCommand {
            principal_id: principal.principal_id,
            idempotency_key,
            command_schema_version: "v1".to_string(),
            assistance_case_id: AssistanceCaseId::from_uuid(case_id),
            expected_workflow_state_version: payload.expected_workflow_state_version,
            escalation: payload.escalation,
        },
    )
    .await
    .map_err(ApiError::from_assistance)?;
    Ok((StatusCode::OK, Json(result)))
}

pub(crate) async fn resolve(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(case_id): Path<String>,
    headers: HeaderMap,
    payload: Result<Json<ResolveAssistanceBody>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let idempotency_key = idempotency_key(&headers)?;
    let case_id = path_id(&case_id)?;
    let Json(payload) = payload.map_err(ApiError::from_json_rejection)?;
    let linked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM workflow_governance_child_bindings WHERE assistance_case_id=$1)")
        .bind(case_id).fetch_one(&state.pool).await.map_err(|_|ApiError::from_assistance(AssistanceError::StorageError("linked review read failed".into())))?;
    if linked {
        if let Some(raw) = payload.resolution.supporting_payload.as_ref() {
            crate::domain::workflow_instance::governance_child::validate_review_json(raw.get())
                .map_err(|_| {
                    ApiError::bad_request(
                        "invalid_json",
                        "governanceChildReview must be a closed unique reference",
                    )
                })?;
        }
    }
    let resolution = AssistancePayload {
        message: payload.resolution.message,
        supporting_payload: payload
            .resolution
            .supporting_payload
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()
            .map_err(|_| ApiError::bad_request("invalid_json", "invalid supportingPayload"))?,
    };
    let result = resolve_assistance(
        &state.pool,
        ResolveAssistanceCommand {
            principal_id: principal.principal_id,
            idempotency_key,
            command_schema_version: "v1".to_string(),
            assistance_case_id: AssistanceCaseId::from_uuid(case_id),
            expected_workflow_state_version: payload.expected_workflow_state_version,
            resolution,
        },
    )
    .await
    .map_err(ApiError::from_assistance)?;
    Ok((StatusCode::OK, Json(result)))
}

async fn list(
    state: AppState,
    principal: AuthenticatedPrincipal,
    query: Result<Query<AssistanceQuery>, QueryRejection>,
    view: AssistanceListView,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.read")?;
    let Query(query) = query.map_err(ApiError::from_query_rejection)?;
    if !matches!(view, AssistanceListView::RequestedByMe) && query.status.is_some() {
        return Err(ApiError::unprocessable(
            "invalid_filter",
            "status is only supported by requested-by-me",
        ));
    }
    let before = cursor(&query, false)?;
    let page = list_assistance(
        &state.pool,
        principal.principal_id.into_uuid(),
        view,
        query.status,
        before,
        query.limit.unwrap_or(50),
    )
    .await
    .map_err(ApiError::from_assistance)?;
    Ok(Json(page))
}

pub(crate) async fn owner_inbox(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    query: Result<Query<AssistanceQuery>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    list(state, principal, query, AssistanceListView::OwnerInbox).await
}

pub(crate) async fn human_required(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    query: Result<Query<AssistanceQuery>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.read")?;
    let Query(query) = query.map_err(ApiError::from_query_rejection)?;
    if query.status.is_some() {
        return Err(ApiError::unprocessable(
            "invalid_filter",
            "status is not supported by human-required",
        ));
    }
    let before = cursor(&query, true)?;
    let page = list_human_required_assistance(
        &state.pool,
        principal.principal_id.into_uuid(),
        before,
        query.limit.unwrap_or(50),
    )
    .await
    .map_err(ApiError::from_assistance)?;
    Ok(Json(page))
}

pub(crate) async fn requested_by_me(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    query: Result<Query<AssistanceQuery>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    list(state, principal, query, AssistanceListView::RequestedByMe).await
}

pub(crate) async fn detail(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(case_id): Path<String>,
) -> Result<Response, ApiError> {
    require_scope(&principal, "workflow.read")?;
    let actor = principal.principal_id.into_uuid();
    let case_id = path_id(&case_id)?;
    match get_assistance_case(&state.pool, actor, case_id).await {
        Ok(detail) => Ok(Json(detail).into_response()),
        Err(AssistanceError::AssistanceCaseNotFoundOrNotVisible) => {
            let minimal = get_human_required_assistance_case(&state.pool, actor, case_id)
                .await
                .map_err(ApiError::from_assistance)?;
            Ok(Json(minimal).into_response())
        }
        Err(error) => Err(ApiError::from_assistance(error)),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BindGovernanceChildBody {
    governance_child_instance_id: Uuid,
    acceptance_transition_id: Uuid,
    expected_workflow_state_version: i32,
}
pub(crate) async fn bind_governance_child(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(case_id): Path<String>,
    headers: HeaderMap,
    payload: Result<Json<BindGovernanceChildBody>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let key = idempotency_key(&headers)?;
    let case_id = path_id(&case_id)?;
    let Json(p) = payload.map_err(ApiError::from_json_rejection)?;
    let value = crate::application::workflow_instance::assistance::bind_governance_child(
        &state.pool,
        crate::domain::workflow_instance::assistance::BindGovernanceChildCommand {
            principal_id: principal.principal_id,
            idempotency_key: key,
            command_schema_version: "v1".into(),
            assistance_case_id: AssistanceCaseId::from_uuid(case_id),
            governance_child_instance_id: WorkflowInstanceId::from_uuid(
                p.governance_child_instance_id,
            ),
            acceptance_transition_id: crate::domain::ids::TransitionId::from_uuid(
                p.acceptance_transition_id,
            ),
            expected_workflow_state_version: p.expected_workflow_state_version,
        },
    )
    .await
    .map_err(ApiError::from_assistance)?;
    Ok((StatusCode::OK, Json(value)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CreateAndBindBody {
    definition_version_id: Uuid,
    context_payload: serde_json::Value,
    acceptance_transition_id: Uuid,
    expected_workflow_state_version: i32,
}
pub(crate) async fn create_and_bind(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(case): Path<String>,
    headers: HeaderMap,
    payload: Result<Json<CreateAndBindBody>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    let key = idempotency_key(&headers)?;
    let case = path_id(&case)?;
    let Json(p) = payload.map_err(ApiError::from_json_rejection)?;
    let admission =
        crate::store::postgres::admission_gate::AdmissionGate::new(state.admission_client.as_ref())
            .with_pool(Some(&state.pool));
    let value=crate::application::workflow_instance::assistance::create_and_bind_governance_child(&state.pool,admission,crate::domain::workflow_instance::governance_child::CreateAndBindGovernanceChildCommand{principal_id:principal.principal_id,idempotency_key:key,command_schema_version:"v1".into(),assistance_case_id:AssistanceCaseId::from_uuid(case),definition_version_id:crate::domain::ids::DefinitionVersionId::from_uuid(p.definition_version_id),context_payload:p.context_payload,acceptance_transition_id:crate::domain::ids::TransitionId::from_uuid(p.acceptance_transition_id),expected_workflow_state_version:p.expected_workflow_state_version}).await.map_err(ApiError::from_assistance)?;
    Ok((StatusCode::CREATED, Json(value)))
}
