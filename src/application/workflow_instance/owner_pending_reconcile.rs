//! OWNER_PENDING TTL reconcile — application orchestration (Formal Module 12).
//!
//! Drives the bounded-exit decision table over open assistance cases:
//! wake within SLA, tier-1 arbiter reassignment past 4h, deterministic TTL
//! exit past 24h (internal faults VOID + exit wake, human-only DEFERRED
//! marker), and HUMAN_REQUIRED escalation for `human_only_policy_or_auth`
//! faults only. Internal faults NEVER reach HUMAN_REQUIRED — enforced by the
//! pure decision table and pinned by unit tests.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::ids::{AssistanceCaseId, PrincipalId};
use crate::domain::workflow_instance::assistance::{AssistanceError, AssistancePayload};
use crate::domain::workflow_instance::assistance::EscalateAssistanceCommand;
use crate::domain::workflow_instance::owner_pending_ttl::{
    classify_fault, decide_owner_pending_action, deterministic_exit_state, ACTION_AUTO_EXIT,
    ACTION_ESCALATE_TO_HUMAN_INBOX, ACTION_NOOP, ACTION_REASSIGN_AND_WAKE_ARBITER,
    ACTION_WAKE_DOMAIN_OWNER, FAULT_HUMAN_ONLY, T_MAX_SECONDS,
};
use crate::store::postgres::workflow_instance_repository::owner_pending_reconcile as store;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileOutcome {
    pub assistance_case_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub domain_id: Uuid,
    pub status: String,
    pub fault_class: String,
    pub age_hours: f64,
    /// created_at + t_max: the bounded-exit deadline (RFC 3339).
    pub ttl_expires_at: String,
    pub action: String,
    pub notify_target: String,
    /// What actually happened on this pass (idempotent, replay-safe).
    pub result: String,
    /// Stable key for this case's current decision (not an execution receipt).
    /// It lets report consumers reconcile repeated reads without treating the
    /// wall-clock age as an identity.
    pub decision_key: String,
}

/// Honor an explicit faultClass when the producer supplied a valid one;
/// otherwise classify from message + supportingPayload.reason keywords
/// (same keyword table as the governance reconciler).
fn extract_fault_class(row: &store::OwnerPendingCaseRow) -> String {
    let supporting = row.request_payload.get("supportingPayload");
    if let Some(fc) = supporting
        .and_then(|v| v.get("faultClass"))
        .and_then(|v| v.as_str())
    {
        let valid = matches!(
            fc,
            "missing_upstream_input"
                | "stale_definition_or_superseded"
                | "domain_arbiter_resolvable"
                | "human_only_policy_or_auth"
        );
        if valid {
            return fc.to_string();
        }
    }
    let mut reason = row
        .request_payload
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if let Some(r) = supporting.and_then(|v| v.get("reason")).and_then(|v| v.as_str()) {
        reason.push(' ');
        reason.push_str(r);
    }
    classify_fault(&reason, false, false).to_string()
}

fn outcome(
    row: &store::OwnerPendingCaseRow,
    fault_class: &str,
    age_hours: f64,
    action: &str,
    notify: &str,
    result: &str,
) -> ReconcileOutcome {
    let ttl = row.created_at + chrono::Duration::seconds(T_MAX_SECONDS);
    let decision_key = format!("owner-pending:{}:{}:{}", row.case_id, fault_class, action);
    ReconcileOutcome {
        assistance_case_id: row.case_id,
        workflow_instance_id: row.instance_id,
        domain_id: row.domain_id,
        status: row.status.clone(),
        fault_class: fault_class.to_string(),
        age_hours: (age_hours * 100.0).round() / 100.0,
        ttl_expires_at: ttl.to_rfc3339(),
        action: action.to_string(),
        notify_target: notify.to_string(),
        result: result.to_string(),
        decision_key,
    }
}

fn age_hours_of(row: &store::OwnerPendingCaseRow) -> f64 {
    let now: DateTime<Utc> = Utc::now();
    (now - row.created_at).num_seconds().max(0) as f64 / 3600.0
}

/// Sweep ALL open cases and act per the decision table. `actor` is the
/// authenticated reconcile caller (scheduler/HUMAN operator principal): it is
/// the voiding principal for TTL exits and the escalating principal for
/// human-only tier-1 (which additionally requires DOMAIN OWNER of the case's
/// domain — otherwise the case is honestly reported as skipped).
pub async fn reconcile_owner_pending_cases(
    pool: &PgPool,
    actor: Uuid,
) -> Result<Vec<ReconcileOutcome>, AssistanceError> {
    let rows = store::list_open_owner_pending_cases(pool).await?;
    let mut outcomes = Vec::with_capacity(rows.len());
    for row in &rows {
        let fault_class = extract_fault_class(row);
        let age = age_hours_of(row);
        let Some(decision) =
            decide_owner_pending_action(&row.status, &fault_class, age)
        else {
            outcomes.push(outcome(row, &fault_class, age, "unclassified", "none", "skipped:invalid-fault-class"));
            continue;
        };
        match decision.action {
            ACTION_NOOP => outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), "noop")),
            ACTION_WAKE_DOMAIN_OWNER => {
                let Some(owner) = store::resolve_domain_owner(pool, row.domain_id).await? else {
                    outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), "skipped:domain-owner-missing"));
                    continue;
                };
                let woke = store::queue_tiered_owner_wake(pool, row, owner, "sla", "OWNER_PENDING_WITHIN_SLA_WAKE").await?;
                outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), if woke { "woke-domain-owner" } else { "wake-duplicate" }));
            }
            ACTION_REASSIGN_AND_WAKE_ARBITER => {
                let owner = store::resolve_domain_owner(pool, row.domain_id).await?;
                let Some(owner) = owner else {
                    outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), "skipped:domain-owner-missing"));
                    continue;
                };
                let arbiter = store::resolve_arbiter_for_domain(pool, row.domain_id, owner).await?;
                let woke = store::queue_tiered_owner_wake(pool, row, arbiter, "reassign", "REASSIGNED_TO_ARBITER_TTL").await?;
                outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), if woke { "reassigned-and-woke-arbiter" } else { "wake-duplicate" }));
            }
            ACTION_ESCALATE_TO_HUMAN_INBOX => {
                // human_only_policy_or_auth ONLY. The existing command path
                // enforces DOMAIN OWNER authority; anything else is skipped.
                let command = EscalateAssistanceCommand {
                    principal_id: PrincipalId::from_uuid(actor),
                    idempotency_key: format!("reconcile-escalate:{}", row.case_id),
                    command_schema_version: "v1".to_string(),
                    assistance_case_id: AssistanceCaseId::from_uuid(row.case_id),
                    expected_workflow_state_version: row.workflow_state_version,
                    escalation: AssistancePayload {
                        message: format!(
                            "OWNER_PENDING human-only fault exceeded tier-1 SLA ({}h) — escalating to human inbox (Formal Module 12 tiered reassignment)",
                            crate::domain::workflow_instance::owner_pending_ttl::T_REASSIGN_HOURS
                        ),
                        supporting_payload: Some(serde_json::json!({
                            "faultClass": fault_class,
                            "action": "escalate_to_human_inbox",
                            "ageHours": (age * 100.0).round() / 100.0,
                        })),
                    },
                };
                match crate::application::workflow_instance::assistance::escalate_assistance_to_human(pool, command).await {
                    Ok(_) => outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), "escalated-to-human")),
                    Err(AssistanceError::NotDomainOwner) => outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), "skipped:not-domain-owner")),
                    Err(AssistanceError::WorkflowStateVersionConflict { .. })
                    | Err(AssistanceError::AssistanceStatusConflict) => {
                        outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), "skipped:state-moved"))
                    }
                    Err(e) => outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), &format!("error:{}", e.code()))),
                }
            }
            ACTION_AUTO_EXIT => {
                if fault_class == FAULT_HUMAN_ONLY {
                    // DEFERRED: the human inbox owns the case past t_max; the
                    // runtime stops paging and records the exit on the next
                    // escalation payload — no further principal wake.
                    outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), "deferred-past-ttl"));
                    continue;
                }
                let voided = store::void_owner_pending_case(pool, row.case_id, actor, &fault_class).await?;
                if voided {
                    let owner = store::resolve_domain_owner(pool, row.domain_id).await?;
                    if let Some(owner) = owner {
                        let exit = deterministic_exit_state(&fault_class).unwrap_or("RETURNED_TO_UPSTREAM");
                        store::queue_tiered_owner_wake(pool, row, owner, "exit", &format!("AUTO_EXIT_{exit}")).await?;
                    }
                    outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), "voided-and-exited"));
                } else {
                    outcomes.push(outcome(row, &fault_class, age, decision.action, decision.notify_target.as_str(), "already-closed"));
                }
            }
            other => outcomes.push(outcome(row, &fault_class, age, other, "none", "skipped:unknown-action")),
        }
    }
    Ok(outcomes)
}

/// Report-only variant (GET): classify + decide + TTL, zero side effects.
pub async fn owner_pending_report(
    pool: &PgPool,
) -> Result<Vec<ReconcileOutcome>, AssistanceError> {
    let rows = store::list_open_owner_pending_cases(pool).await?;
    let mut outcomes = Vec::with_capacity(rows.len());
    for row in &rows {
        let fault_class = extract_fault_class(row);
        let age = age_hours_of(row);
        let (action, notify) = decide_owner_pending_action(&row.status, &fault_class, age)
            .map(|d| (d.action.to_string(), d.notify_target.as_str().to_string()))
            .unwrap_or_else(|| ("unclassified".to_string(), "none".to_string()));
        outcomes.push(outcome(row, &fault_class, age, &action, &notify, "report-only"));
    }
    Ok(outcomes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::workflow_instance::owner_pending_ttl::FAULT_MISSING_UPSTREAM_INPUT;
    use chrono::TimeZone;

    fn row(payload: serde_json::Value) -> store::OwnerPendingCaseRow {
        store::OwnerPendingCaseRow {
            case_id: Uuid::from_u128(1),
            instance_id: Uuid::from_u128(2),
            domain_id: Uuid::from_u128(3),
            visit_id: Uuid::from_u128(4),
            status: "OWNER_PENDING".to_string(),
            requested_by: Uuid::from_u128(5),
            request_payload: payload,
            created_at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
            workflow_state_version: 7,
            execution_class: "BUSINESS".to_string(),
        }
    }

    #[test]
    fn explicit_fault_class_is_preferred_and_decision_key_is_stable() {
        let case = row(serde_json::json!({
            "message": "missing upstream input",
            "supportingPayload": {"faultClass": FAULT_HUMAN_ONLY}
        }));
        let fault = extract_fault_class(&case);
        assert_eq!(fault, FAULT_HUMAN_ONLY);

        let first = outcome(&case, &fault, 5.0, ACTION_ESCALATE_TO_HUMAN_INBOX, "human_inbox", "report-only");
        let second = outcome(&case, &fault, 6.0, ACTION_ESCALATE_TO_HUMAN_INBOX, "human_inbox", "report-only");
        assert_eq!(first.decision_key, second.decision_key);
        assert_eq!(first.decision_key, "owner-pending:00000000-0000-0000-0000-000000000001:human_only_policy_or_auth:escalate_to_human_inbox");
    }

    #[test]
    fn invalid_fault_class_falls_back_to_message_and_reason() {
        let case = row(serde_json::json!({
            "message": "the upstream outline is missing",
            "supportingPayload": {"faultClass": "not-a-real-class", "reason": "missing input"}
        }));
        assert_eq!(extract_fault_class(&case), FAULT_MISSING_UPSTREAM_INPUT);
    }

    #[test]
    fn unsupported_fault_class_is_reported_as_unclassified_without_side_effects() {
        let case = row(serde_json::json!({"message": "unrecognized failure"}));
        let fault = extract_fault_class(&case);
        assert_eq!(fault, crate::domain::workflow_instance::owner_pending_ttl::FAULT_DOMAIN_ARBITER_RESOLVABLE);
        assert!(decide_owner_pending_action(&case.status, "not-supported", 100.0).is_none());
    }
}
