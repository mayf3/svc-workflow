//! POST /internal/v1/workflow-instances/{workflowInstanceId}/node-visits/{nodeVisitId}/wake
//!
//! Authorized early wake of a DISPATCH_INTENT (VISIT_ACTIVATION_V1).
//! Fail-closed server-side gate: `workflow.execute` scope + direct token +
//! an enabled `GLOBAL_SCHEDULER_READ` binding (verified server-side from
//! `global_role_bindings`; never from the token).

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use uuid::Uuid;

use crate::auth::AuthenticatedPrincipal;
use crate::domain::ids::{NodeVisitId, WorkflowInstanceId};
use crate::domain::workflow_instance::commands::WakeDispatchIntentCommand;
use crate::http::dto::{WakeDispatchIntentRequest, WakeDispatchIntentResponse};
use crate::http::error::ApiError;
use crate::http::handlers::{idempotency_key, require_scope};
use crate::http::AppState;

const WAKE_COMMAND_SCHEMA_VERSION: &str = "v1";

/// Check the same storage authority for each operation. The caller owns
/// its denial event and must not mislabel it as another protected action.
pub(super) async fn has_global_scheduler_read(
    state: &AppState,
    principal: &AuthenticatedPrincipal,
) -> Result<bool, ApiError> {
    let actor = principal.principal_id.into_uuid();
    crate::store::postgres::provisioning_repository::check_global_scheduler_read(
        &state.pool,
        actor,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "scheduler role check failed");
        ApiError::service_unavailable("service_unavailable", "storage is unavailable")
    })
}

/// Fail-closed GLOBAL_SCHEDULER_READ binding check (server-side).
pub(crate) async fn require_global_scheduler_read(
    state: &AppState,
    principal: &AuthenticatedPrincipal,
) -> Result<(), ApiError> {
    let actor = principal.principal_id.into_uuid();
    if !has_global_scheduler_read(state, principal).await? {
        // Authenticated-denied protected activation operation: durable
        // non-sensitive audit (CTR-ARCH-039 / CTR-VAI-014).
        let _ = sqlx::query(
            "INSERT INTO workflow_security_audits
                 (audit_id, principal_id, action, resource_type, details)
             VALUES ($1, $2, 'WAKE_DISPATCH_INTENT_DENIED', 'WAKE', $3)",
        )
        .bind(Uuid::new_v4())
        .bind(actor)
        .bind(serde_json::json!({ "reason": "scheduler_read_role_required" }))
        .execute(&state.pool)
        .await;
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "scheduler_read_role_required",
            "caller must hold the GLOBAL_SCHEDULER_READ role",
        ));
    }
    Ok(())
}

pub(crate) async fn wake(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    Path((workflow_instance_id, node_visit_id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    payload: Result<Json<WakeDispatchIntentRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<WakeDispatchIntentResponse>, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    crate::http::handlers::definitions::require_direct_token(&principal)?;
    require_global_scheduler_read(&state, &principal).await?;

    let Json(req) = payload.map_err(ApiError::from_json_rejection)?;
    let idempotency_key = idempotency_key(&headers)?;

    let command = WakeDispatchIntentCommand {
        principal_id: principal.principal_id,
        idempotency_key,
        command_schema_version: WAKE_COMMAND_SCHEMA_VERSION.to_string(),
        workflow_instance_id: WorkflowInstanceId::from_uuid(workflow_instance_id),
        node_visit_id: NodeVisitId::from_uuid(node_visit_id),
        expected_workflow_state_version: req.expected_workflow_state_version,
        cause: req.cause,
    };

    let result =
        crate::application::workflow_instance::wake::wake_dispatch_intent(&state.pool, command)
            .await
            .map_err(ApiError::from_wake)?;

    Ok(Json(WakeDispatchIntentResponse {
        wake_applied: result.wake_applied,
        reason: result.reason,
        workflow_instance_id: result.workflow_instance_id,
        node_visit_id: result.node_visit_id,
        workflow_state_version: result.workflow_state_version,
        event_sequence: result.event_sequence,
        next_eligible_at: result.next_eligible_at.map(|t| t.to_rfc3339()),
    }))
}
