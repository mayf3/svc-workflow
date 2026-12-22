//! POST /internal/v1/workflow-instances/{workflowInstanceId}/execution-escalations
//!
//! WORKFLOW_EXECUTION_CONTROL_V1 system ingress (CTR-SWEC-004): the
//! execution runtime reports an exhausted attempt policy; the CURRENT visit
//! opens OWNER_PENDING assistance for the enabled Domain Owner. Human escalation
//! remains an explicit Domain Owner assistance action.
//! Gate mirrors wake exactly: `workflow.execute` scope + direct token +
//! server-side `GLOBAL_SCHEDULER_READ` binding (fail-closed; denied attempts
//! get the same durable security audit). Idempotent: an open case on the
//! visit replays as escalated=false with the existing case id.

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use uuid::Uuid;

use crate::application::workflow_instance::execution_escalation::{
    compute_escalation_request_hash, create_system_execution_escalation,
};
use crate::auth::AuthenticatedPrincipal;
use crate::http::dto::ExecutionEscalationResponse;
use crate::http::error::ApiError;
use crate::http::AppState;
use crate::store::postgres::workflow_instance_repository::execution_escalation::SystemEscalationCommand;

use super::{idempotency_key, require_scope, wake};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HumanRequiredBody {
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    reason: String,
    attempt_count: Option<i64>,
    last_attempt_id: Option<Uuid>,
    dispatch_intent_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExecutionEscalationBody {
    node_visit_id: Uuid,
    reason: String,
    attempt_count: Option<i64>,
    last_attempt_id: Option<Uuid>,
    dispatch_intent_id: Option<Uuid>,
}

pub(crate) async fn create(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path(workflow_instance_id): Path<Uuid>,
    headers: HeaderMap,
    payload: Result<Json<ExecutionEscalationBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<ExecutionEscalationResponse>, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    crate::http::handlers::definitions::require_direct_token(&principal)?;
    wake::require_global_scheduler_read(&state, &principal).await?;

    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let idempotency_key = idempotency_key(&headers)?;
    let request_hash = compute_escalation_request_hash(
        &workflow_instance_id,
        &body.node_visit_id,
        &body.reason,
        body.attempt_count,
        body.last_attempt_id,
        body.dispatch_intent_id,
    )
    .map_err(ApiError::from_assistance)?;

    let outcome = create_system_execution_escalation(
        &state.pool,
        SystemEscalationCommand {
            principal_id: principal.principal_id.into_uuid(),
            idempotency_key,
            request_hash,
            workflow_instance_id,
            node_visit_id: body.node_visit_id,
            reason: body.reason,
            attempt_count: body.attempt_count,
            last_attempt_id: body.last_attempt_id,
            dispatch_intent_id: body.dispatch_intent_id,
        },
    )
    .await
    .map_err(ApiError::from_assistance)?;

    Ok(Json(ExecutionEscalationResponse {
        escalated: outcome.escalated,
        assistance_case_id: outcome.assistance_case_id,
        owner_principal_id: outcome.owner_principal_id,
        workflow_state_version: outcome.workflow_state_version,
        event_sequence: outcome.event_sequence,
    }))
}

/// POST /internal/v1/execution-escalations/human-required
///
/// Module 14 (ActiveDispatchAndHumanRoutingLiveness) direct human routing:
/// a machine-classified `needsHumanAction` event (login expired, 409 dispute,
/// owner decision, ambiguous external side effect after readback) must land
/// in `HUMAN_REQUIRED` with an immediate Human Request — never parked in
/// `OWNER_PENDING` waiting for the patrol.
///
/// Flow: open (or replay) the system OWNER_PENDING case, then escalate it to
/// `HUMAN_REQUIRED` in the same request. Escalation authority follows the
/// normal assistance contract (caller must be the domain owner of the case);
/// for callers without that authority the response reports
/// `degraded: "owner_pending_owner_wake_queued"` — the owner wake and forum
/// Human Request are still queued by the ingress, so the event never sits
/// silently, it simply routes through the owner instead of straight to human.
pub(crate) async fn human_required(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    headers: HeaderMap,
    payload: Result<Json<HumanRequiredBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    crate::http::handlers::definitions::require_direct_token(&principal)?;
    wake::require_global_scheduler_read(&state, &principal).await?;

    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    let idempotency_key = idempotency_key(&headers)?;
    let request_hash = compute_escalation_request_hash(
        &body.workflow_instance_id,
        &body.node_visit_id,
        &body.reason,
        body.attempt_count,
        body.last_attempt_id,
        body.dispatch_intent_id,
    )
    .map_err(ApiError::from_assistance)?;

    let opened = create_system_execution_escalation(
        &state.pool,
        SystemEscalationCommand {
            principal_id: principal.principal_id.into_uuid(),
            idempotency_key,
            request_hash,
            workflow_instance_id: body.workflow_instance_id,
            node_visit_id: body.node_visit_id,
            reason: body.reason.clone(),
            attempt_count: body.attempt_count,
            last_attempt_id: body.last_attempt_id,
            dispatch_intent_id: body.dispatch_intent_id,
        },
    )
    .await
    .map_err(ApiError::from_assistance)?;

    // Replay of an already-terminal/escalated case: nothing further to do.
    if !opened.escalated {
        return Ok(Json(serde_json::json!({
            "humanRequired": false,
            "degraded": "replayed_existing_case",
            "assistanceCaseId": opened.assistance_case_id,
            "ownerPrincipalId": opened.owner_principal_id,
        })));
    }

    let case_id = opened
        .assistance_case_id
        .ok_or_else(|| ApiError::internal("escalation opened without case id"))?;
    let escalation = crate::application::workflow_instance::assistance::escalate_assistance_to_human(
        &state.pool,
        crate::domain::workflow_instance::assistance::EscalateAssistanceCommand {
            principal_id: principal.principal_id,
            idempotency_key: format!("{idempotency_key}:escalate"),
            command_schema_version: "v1".to_string(),
            assistance_case_id: crate::domain::ids::AssistanceCaseId::from_uuid(case_id),
            expected_workflow_state_version: opened.workflow_state_version,
            escalation: crate::domain::workflow_instance::assistance::AssistancePayload {
                message: format!("Module 14 direct human routing: {}", body.reason),
                supporting_payload: Some(serde_json::json!({
                    "source": "execution_escalations_human_required",
                    "faultClass": "human_only_policy_or_auth",
                })),
            },
        },
    )
    .await;

    match escalation {
        Ok(_) => Ok(Json(serde_json::json!({
            "humanRequired": true,
            "assistanceCaseId": case_id,
            "ownerPrincipalId": opened.owner_principal_id,
        }))),
        Err(e) if e.status_code() == 403 => Ok(Json(serde_json::json!({
            "humanRequired": false,
            "degraded": "owner_pending_owner_wake_queued",
            "assistanceCaseId": case_id,
            "ownerPrincipalId": opened.owner_principal_id,
        }))),
        Err(e) => Err(ApiError::from_assistance(e)),
    }
}
