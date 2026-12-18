//! POST /internal/v1/workflow-execution/execution-unrunnable (CTR-WTE-004).
//!
//! Core reports deterministic `AGENT_NOT_FOUND` / `AGENT_DISABLED` so Svc can
//! immediately enqueue one HR_ESCALATION_WAKE and cancel redundant visit
//! timers instead of waiting for the SLA to expire. Gate mirrors wake and
//! system execution escalations: `workflow.execute` scope + direct token +
//! server-side enabled `GLOBAL_SCHEDULER_READ` binding.

use axum::extract::State;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use uuid::Uuid;

use crate::application::workflow_instance::execution_unrunnable::{
    compute_execution_unrunnable_request_hash, is_valid_unrunnable_error_code,
    record_execution_unrunnable, ExecutionUnrunnableCommand, ExecutionUnrunnableOutcome,
};
use crate::auth::AuthenticatedPrincipal;
use crate::http::error::ApiError;
use crate::http::handlers::wake;
use crate::http::AppState;

use super::require_scope;

const MAX_TARGET_AGENT_ID_CHARS: usize = 256;
const MAX_IDEMPOTENCY_KEY_CHARS: usize = 512;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExecutionUnrunnableBody {
    workflow_instance_id: Uuid,
    node_visit_id: Uuid,
    target_agent_id: String,
    error_code: String,
    idempotency_key: String,
    observed_at: String,
}

fn validate_target_agent_id(value: &str) -> Result<(), ApiError> {
    if value.trim().is_empty()
        || value.chars().count() > MAX_TARGET_AGENT_ID_CHARS
        || value.chars().any(char::is_control)
    {
        return Err(ApiError::bad_request(
            "invalid_target_agent_id",
            "targetAgentId must be 1-256 non-control characters",
        ));
    }
    Ok(())
}

fn validate_idempotency_key(value: &str) -> Result<(), ApiError> {
    if value.trim().is_empty()
        || value.chars().count() > MAX_IDEMPOTENCY_KEY_CHARS
        || value.chars().any(char::is_control)
    {
        return Err(ApiError::bad_request(
            "invalid_idempotency_key",
            "idempotencyKey must be 1-512 non-control characters",
        ));
    }
    Ok(())
}

fn parse_observed_at(value: &str) -> Result<DateTime<Utc>, ApiError> {
    DateTime::parse_from_rfc3339(value)
        .map(|parsed| parsed.with_timezone(&Utc))
        .map_err(|_| {
            ApiError::bad_request(
                "invalid_observed_at",
                "observedAt must be an RFC3339 timestamp",
            )
        })
}

pub(crate) async fn report(
    State(state): State<AppState>,
    principal: AuthenticatedPrincipal,
    payload: Result<Json<ExecutionUnrunnableBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<ExecutionUnrunnableOutcome>, ApiError> {
    require_scope(&principal, "workflow.execute")?;
    crate::http::handlers::definitions::require_direct_token(&principal)?;
    wake::require_global_scheduler_read(&state, &principal).await?;

    let Json(body) = payload.map_err(ApiError::from_json_rejection)?;
    if !is_valid_unrunnable_error_code(&body.error_code) {
        return Err(ApiError::bad_request(
            "invalid_error_code",
            "errorCode must be AGENT_NOT_FOUND or AGENT_DISABLED",
        ));
    }
    validate_target_agent_id(&body.target_agent_id)?;
    validate_idempotency_key(&body.idempotency_key)?;
    let observed_at = parse_observed_at(&body.observed_at)?;

    let request_hash = compute_execution_unrunnable_request_hash(
        &body.workflow_instance_id,
        &body.node_visit_id,
        &body.target_agent_id,
        &body.error_code,
        &observed_at,
    )
    .map_err(ApiError::from_execution_unrunnable)?;

    let outcome = record_execution_unrunnable(
        &state.pool,
        ExecutionUnrunnableCommand {
            principal_id: principal.principal_id.into_uuid(),
            idempotency_key: body.idempotency_key,
            request_hash,
            workflow_instance_id: body.workflow_instance_id,
            node_visit_id: body.node_visit_id,
            target_agent_id: body.target_agent_id,
            error_code: body.error_code,
            observed_at,
            wake_emission_enabled: crate::timer_reconciler::timer_escalation_enabled(),
        },
    )
    .await
    .map_err(ApiError::from_execution_unrunnable)?;

    Ok(Json(outcome))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_code_set_is_closed() {
        assert!(is_valid_unrunnable_error_code("AGENT_NOT_FOUND"));
        assert!(is_valid_unrunnable_error_code("AGENT_DISABLED"));
        assert!(!is_valid_unrunnable_error_code("SLA_EXHAUSTED"));
        assert!(!is_valid_unrunnable_error_code("agent_not_found"));
        assert!(!is_valid_unrunnable_error_code(""));
    }

    #[test]
    fn body_field_validation_rejects_blank_and_oversized_values() {
        assert!(validate_target_agent_id("agent-7").is_ok());
        assert!(validate_target_agent_id("").is_err());
        assert!(validate_target_agent_id("   ").is_err());
        assert!(validate_target_agent_id(&"a".repeat(257)).is_err());
        assert!(validate_target_agent_id("agent\n7").is_err());
        assert!(validate_idempotency_key("key-1").is_ok());
        assert!(validate_idempotency_key("").is_err());
        assert!(validate_idempotency_key(&"k".repeat(513)).is_err());
        assert!(validate_idempotency_key("key\t1").is_err());
    }

    #[test]
    fn observed_at_requires_rfc3339_and_normalizes_to_utc() {
        let parsed = parse_observed_at("2026-12-18T12:34:56.789Z").unwrap();
        assert_eq!(parsed.to_rfc3339(), "2026-12-18T12:34:56.789+00:00");
        assert!(parse_observed_at("2026-12-18 12:34:56").is_err());
        assert!(parse_observed_at("not-a-timestamp").is_err());
    }
}
