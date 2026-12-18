//! CTR-WTE-004 — `/execution-unrunnable` fast-feedback application entry.
//!
//! Authorization lives in the HTTP adapter (`workflow.execute` scope +
//! direct token + server-side `GLOBAL_SCHEDULER_READ` check, mirroring wake
//! and system execution escalations). This module owns the closed
//! `errorCode` set, the canonical request hash, and the pure context gate
//! mirrored by the Lean model in `formal/timer_escalation/WorkflowTimer.lean`.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::store::postgres::workflow_instance_repository::execution_unrunnable::record_execution_unrunnable_tx;

pub const COMMAND_TYPE_EXECUTION_UNRUNNABLE: &str = "EXECUTION_UNRUNNABLE";
pub const EXECUTION_UNRUNNABLE_ERROR_CODES: [&str; 2] = ["AGENT_NOT_FOUND", "AGENT_DISABLED"];
/// Fast-feedback wakes use generation 1. A later visit has a distinct
/// `nodeVisitId`, so `(instance, visit, reason, generation)` remains unique
/// per unresolved visit.
pub const FAST_FEEDBACK_GENERATION: i32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionUnrunnableError {
    InvalidPayload(String),
    EscalationDisabled,
    StaleVisit,
    InactiveInstance,
    NonBusinessInstance,
    InstanceMismatch,
    PayloadMismatch,
    CommandStillProcessing,
    InternalConsistency(String),
    StorageError(String),
}

impl std::fmt::Display for ExecutionUnrunnableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPayload(detail) => {
                write!(f, "invalid execution-unrunnable payload: {detail}")
            }
            Self::EscalationDisabled => write!(f, "workflow timer escalation is disabled"),
            Self::StaleVisit => write!(f, "node visit is not the current visit"),
            Self::InactiveInstance => write!(f, "workflow instance is not active"),
            Self::NonBusinessInstance => write!(f, "workflow instance is not BUSINESS class"),
            Self::InstanceMismatch => {
                write!(f, "node visit does not belong to the workflow instance")
            }
            Self::PayloadMismatch => {
                write!(f, "idempotency key was reused with a different payload")
            }
            Self::CommandStillProcessing => {
                write!(f, "command with this idempotency key is still processing")
            }
            Self::InternalConsistency(detail) => {
                write!(f, "internal consistency error: {detail}")
            }
            Self::StorageError(detail) => write!(f, "storage error: {detail}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastFeedbackConflict {
    StaleVisit,
    InactiveInstance,
    NonBusiness,
    InstanceMismatch,
}

impl From<FastFeedbackConflict> for ExecutionUnrunnableError {
    fn from(value: FastFeedbackConflict) -> Self {
        match value {
            FastFeedbackConflict::StaleVisit => Self::StaleVisit,
            FastFeedbackConflict::InactiveInstance => Self::InactiveInstance,
            FastFeedbackConflict::NonBusiness => Self::NonBusinessInstance,
            FastFeedbackConflict::InstanceMismatch => Self::InstanceMismatch,
        }
    }
}

pub fn is_valid_unrunnable_error_code(code: &str) -> bool {
    EXECUTION_UNRUNNABLE_ERROR_CODES.contains(&code)
}

/// Pure mirror of the formal `validateFeedback` gate: current visit first,
/// then active instance, then BUSINESS class, then visit/instance binding.
#[allow(clippy::too_many_arguments)]
pub fn validate_fast_feedback_context(
    execution_class: &str,
    cancelled: bool,
    archived: bool,
    current_node_visit_id: Option<Uuid>,
    requested_node_visit_id: Uuid,
    node_type: Option<&str>,
    visit_instance_matches: bool,
) -> Result<(), FastFeedbackConflict> {
    if current_node_visit_id != Some(requested_node_visit_id) {
        return Err(FastFeedbackConflict::StaleVisit);
    }
    if cancelled || archived || node_type == Some("TERMINAL") {
        return Err(FastFeedbackConflict::InactiveInstance);
    }
    if execution_class != "BUSINESS" {
        return Err(FastFeedbackConflict::NonBusiness);
    }
    if !visit_instance_matches || node_type.is_none() {
        return Err(FastFeedbackConflict::InstanceMismatch);
    }
    Ok(())
}

/// Canonical request hash over the idempotency-independent closed payload.
#[allow(clippy::too_many_arguments)]
pub fn compute_execution_unrunnable_request_hash(
    workflow_instance_id: &Uuid,
    node_visit_id: &Uuid,
    target_agent_id: &str,
    error_code: &str,
    observed_at: &DateTime<Utc>,
) -> Result<String, ExecutionUnrunnableError> {
    let envelope = serde_json::json!({
        "commandType": COMMAND_TYPE_EXECUTION_UNRUNNABLE,
        "workflowInstanceId": workflow_instance_id,
        "nodeVisitId": node_visit_id,
        "targetAgentId": target_agent_id,
        "errorCode": error_code,
        "observedAt": observed_at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
    });
    jcs_canonicalize::sha256_jcs_hex(&envelope).map_err(|error| {
        ExecutionUnrunnableError::InternalConsistency(format!(
            "request hash computation failed: {error}"
        ))
    })
}

/// Outcome returned to Core. Stored in the command receipt on acceptance so
/// a same-key/same-payload replay returns the original wake identity with
/// `replayed=true` and no state change.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionUnrunnableOutcome {
    pub accepted: bool,
    pub replayed: bool,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub reason: String,
    pub generation: i32,
    pub request_id: String,
}

#[derive(Debug, Clone)]
pub struct ExecutionUnrunnableCommand {
    pub principal_id: Uuid,
    pub idempotency_key: String,
    pub request_hash: String,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub target_agent_id: String,
    pub error_code: String,
    pub observed_at: DateTime<Utc>,
    /// False in shadow mode and on rollback. No timer, outbox or receipt
    /// mutation is allowed until fast feedback is enabled (CTR-WTE-008).
    pub wake_emission_enabled: bool,
}

pub async fn record_execution_unrunnable(
    pool: &PgPool,
    command: ExecutionUnrunnableCommand,
) -> Result<ExecutionUnrunnableOutcome, ExecutionUnrunnableError> {
    if !is_valid_unrunnable_error_code(&command.error_code) {
        return Err(ExecutionUnrunnableError::InvalidPayload(
            "errorCode is outside the closed set AGENT_NOT_FOUND | AGENT_DISABLED".to_string(),
        ));
    }
    record_execution_unrunnable_tx(pool, command).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit() -> Uuid {
        Uuid::parse_str("22222222-2222-2222-2222-222222222222").unwrap()
    }

    #[test]
    fn validate_fast_feedback_context_matches_formal_gate_order() {
        assert_eq!(
            validate_fast_feedback_context(
                "BUSINESS",
                false,
                false,
                Some(visit()),
                visit(),
                Some("TASK"),
                true,
            ),
            Ok(())
        );
        // Current visit mismatch is always a stale visit.
        assert_eq!(
            validate_fast_feedback_context(
                "BUSINESS",
                false,
                false,
                Some(Uuid::new_v4()),
                visit(),
                Some("TASK"),
                true,
            ),
            Err(FastFeedbackConflict::StaleVisit)
        );
        // Terminal/cancelled/archived instances are inactive.
        for (cancelled, archived, node_type) in [
            (true, false, Some("TASK")),
            (false, true, Some("TASK")),
            (false, false, Some("TERMINAL")),
        ] {
            assert_eq!(
                validate_fast_feedback_context(
                    "BUSINESS",
                    cancelled,
                    archived,
                    Some(visit()),
                    visit(),
                    node_type,
                    true,
                ),
                Err(FastFeedbackConflict::InactiveInstance)
            );
        }
        // Non-BUSINESS class is rejected.
        assert_eq!(
            validate_fast_feedback_context(
                "NON_BUSINESS_TEST",
                false,
                false,
                Some(visit()),
                visit(),
                Some("TASK"),
                true,
            ),
            Err(FastFeedbackConflict::NonBusiness)
        );
        // Visit/instance binding mismatch is rejected.
        assert_eq!(
            validate_fast_feedback_context(
                "BUSINESS",
                false,
                false,
                Some(visit()),
                visit(),
                Some("TASK"),
                false,
            ),
            Err(FastFeedbackConflict::InstanceMismatch)
        );
    }

    #[tokio::test]
    async fn disabled_fast_feedback_preserves_timers_and_receipts_before_db_access() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy_with(sqlx::postgres::PgConnectOptions::new());
        pool.close().await;
        let mut command = ExecutionUnrunnableCommand {
            principal_id: Uuid::new_v4(),
            idempotency_key: "same-key".into(),
            request_hash: "0".repeat(64),
            workflow_instance_id: Uuid::new_v4(),
            node_visit_id: visit(),
            target_agent_id: "agent-7".into(),
            error_code: "AGENT_DISABLED".into(),
            observed_at: Utc::now(),
            wake_emission_enabled: false,
        };
        // Only phase 2 may reach the closed pool. A false ACK would consume
        // the idempotency key and lose the report on a subsequent retry.
        for enabled in [false, true, false] {
            command.wake_emission_enabled = enabled;
            let error = record_execution_unrunnable(&pool, command.clone())
                .await
                .unwrap_err();
            if enabled {
                assert!(matches!(error, ExecutionUnrunnableError::StorageError(_)));
            } else {
                assert_eq!(error, ExecutionUnrunnableError::EscalationDisabled);
            }
        }
    }

    #[test]
    fn request_hash_covers_every_payload_field_and_is_stable() {
        let instance = Uuid::parse_str("11111111-1111-1111-1111-111111111111").unwrap();
        let visit = visit();
        let observed = DateTime::parse_from_rfc3339("2026-12-18T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let base = compute_execution_unrunnable_request_hash(
            &instance,
            &visit,
            "agent-7",
            "AGENT_NOT_FOUND",
            &observed,
        )
        .unwrap();
        assert_eq!(base.len(), 64);
        assert!(base
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_eq!(
            base,
            compute_execution_unrunnable_request_hash(
                &instance,
                &visit,
                "agent-7",
                "AGENT_NOT_FOUND",
                &observed
            )
            .unwrap()
        );
        // Equivalent UTC instant in another offset hashes identically.
        let same_instant = DateTime::parse_from_rfc3339("2026-12-18T12:00:00+00:00")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(
            base,
            compute_execution_unrunnable_request_hash(
                &instance,
                &visit,
                "agent-7",
                "AGENT_NOT_FOUND",
                &same_instant
            )
            .unwrap()
        );
        // Any payload field change yields a different hash.
        let other_visit = Uuid::new_v4();
        let other_time = observed + chrono::Duration::seconds(1);
        for hash in [
            compute_execution_unrunnable_request_hash(
                &Uuid::new_v4(),
                &visit,
                "agent-7",
                "AGENT_NOT_FOUND",
                &observed,
            )
            .unwrap(),
            compute_execution_unrunnable_request_hash(
                &instance,
                &other_visit,
                "agent-7",
                "AGENT_NOT_FOUND",
                &observed,
            )
            .unwrap(),
            compute_execution_unrunnable_request_hash(
                &instance,
                &visit,
                "agent-8",
                "AGENT_NOT_FOUND",
                &observed,
            )
            .unwrap(),
            compute_execution_unrunnable_request_hash(
                &instance,
                &visit,
                "agent-7",
                "AGENT_DISABLED",
                &observed,
            )
            .unwrap(),
            compute_execution_unrunnable_request_hash(
                &instance,
                &visit,
                "agent-7",
                "AGENT_NOT_FOUND",
                &other_time,
            )
            .unwrap(),
        ] {
            assert_ne!(hash, base);
        }
    }

    #[test]
    fn outcome_serialization_is_closed_camel_case() {
        let outcome = ExecutionUnrunnableOutcome {
            accepted: true,
            replayed: false,
            workflow_instance_id: Uuid::nil(),
            node_visit_id: Uuid::nil(),
            reason: "AGENT_DISABLED".to_string(),
            generation: FAST_FEEDBACK_GENERATION,
            request_id: "wfhr-test".to_string(),
        };
        let value = serde_json::to_value(&outcome).unwrap();
        let object = value.as_object().unwrap();
        assert_eq!(object.len(), 7);
        assert_eq!(value["accepted"], true);
        assert_eq!(value["replayed"], false);
        assert_eq!(value["reason"], "AGENT_DISABLED");
        assert_eq!(value["generation"], 1);
        assert!(value.get("workflow_instance_id").is_none());
    }
}
