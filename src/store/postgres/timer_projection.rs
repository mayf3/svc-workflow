//! CTR-WTE-007. An exact-instance status read, including fast feedback
//! escalations which need not have an originating timer. Never return
//! persisted payloads, free-form error text or unchecked request identities.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use super::timers::{TimerKind, TimerState};
use super::{outbox, workflow_instance_repository::query_visibility};
use crate::application::workflow_instance::query_types::WorkflowQueryError;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TimerProjection {
    timers: Vec<Status>,
    hr_escalations: Vec<Status>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    workflow_instance_id: Uuid,
    node_visit_id: Option<Uuid>,
    timer_kind: Option<&'static str>,
    state: &'static str,
    next_fire_at: Option<DateTime<Utc>>,
    attempt_count: i32,
    last_error_code: Option<String>,
    hr_escalation_request_id: Option<String>,
}

// Deliberately separate from TimerRow and OutboxRow. Neither the database
// records nor their unconstrained strings are serializable through this API.
#[derive(FromRow)]
struct TimerFields {
    node_visit_id: Uuid,
    timer_kind: String,
    state: String,
    next_fire_at: DateTime<Utc>,
    attempt_count: i32,
    last_error_code: Option<String>,
    escalation_reason: Option<String>,
    generation: i32,
}

#[derive(FromRow)]
struct WakeFields {
    node_visit_id: Option<Uuid>,
    event_key: String,
    reason: Option<String>,
    generation: Option<String>,
    next_attempt_at: DateTime<Utc>,
    attempt_count: i32,
    last_error: Option<String>,
    delivered: bool,
    dead_lettered: bool,
}

impl WakeFields {
    // A dead letter can itself contain invalid coordinates or a raw secret.
    // Keep the delivery status visible, but publish only verified identities.
    fn identity(&self, instance: Uuid) -> Option<(Uuid, String)> {
        let visit = self.node_visit_id?;
        let reason = self.reason.as_deref()?;
        let generation = self.generation.as_deref()?.parse::<i32>().ok()?;
        if generation < 1
            || !outbox::is_valid_hr_escalation_reason(reason)
            || self.last_error.as_deref() == Some("HR_WAKE_INVALID_PAYLOAD")
        {
            return None;
        }
        let id = outbox::hr_escalation_request_id(instance, visit, reason, generation);
        (id == self.event_key).then_some((visit, id))
    }
}

fn redacted_error(error: Option<String>) -> Option<String> {
    error.map(|code| match code.as_str() {
        "MAX_ATTEMPTS"
        | "PROCESSING_ERROR"
        | "HR_WAKE_STALE_VISIT"
        | "HR_WAKE_INVALID_PAYLOAD"
        | "HR_WAKE_RETRY"
        | "HR_WAKE_REJECTED" => code,
        reason if outbox::is_valid_hr_escalation_reason(reason) => code,
        _ => "REDACTED".to_owned(),
    })
}

fn inconsistent() -> WorkflowQueryError {
    WorkflowQueryError::InternalConsistency("invalid timer or escalation record".into())
}

fn project(
    instance: Uuid,
    rows: Vec<TimerFields>,
    wakes: Vec<WakeFields>,
) -> Result<TimerProjection, WorkflowQueryError> {
    let mut hr_escalations = Vec::with_capacity(wakes.len());
    for wake in wakes {
        let (node_visit_id, request_id) = wake.identity(instance).unzip();
        let state = match (wake.delivered, wake.dead_lettered) {
            (false, false) => "PENDING",
            (true, false) => "DELIVERED",
            (false, true) => "DEAD_LETTERED",
            (true, true) => "UNKNOWN",
        };
        hr_escalations.push(Status {
            workflow_instance_id: instance,
            node_visit_id,
            timer_kind: None,
            state,
            next_fire_at: (!wake.delivered && !wake.dead_lettered).then_some(wake.next_attempt_at),
            attempt_count: wake.attempt_count,
            last_error_code: if request_id.is_none() {
                Some("HR_WAKE_INVALID_PAYLOAD".into())
            } else {
                redacted_error(wake.last_error)
            },
            hr_escalation_request_id: request_id,
        });
    }

    // A computed request ID alone is not evidence that a wake was enqueued.
    let known: HashSet<_> = hr_escalations
        .iter()
        .filter_map(|wake| wake.hr_escalation_request_id.as_deref())
        .collect();
    let mut timers = Vec::with_capacity(rows.len());
    for row in rows {
        let kind = TimerKind::parse(&row.timer_kind).ok_or_else(inconsistent)?;
        let state = TimerState::parse(&row.state).ok_or_else(inconsistent)?;
        let request_id = kind
            .escalation_reason(row.escalation_reason.as_deref())
            .filter(|_| state == TimerState::Fired)
            .map(|reason| {
                outbox::hr_escalation_request_id(
                    instance,
                    row.node_visit_id,
                    reason,
                    row.generation,
                )
            })
            .filter(|id| known.contains(id.as_str()));
        timers.push(Status {
            workflow_instance_id: instance,
            node_visit_id: Some(row.node_visit_id),
            timer_kind: Some(kind.as_str()),
            state: state.as_str(),
            next_fire_at: Some(row.next_fire_at),
            attempt_count: row.attempt_count,
            last_error_code: redacted_error(row.last_error_code),
            hr_escalation_request_id: request_id,
        });
    }
    Ok(TimerProjection {
        timers,
        hr_escalations,
    })
}

fn storage(_: sqlx::Error) -> WorkflowQueryError {
    WorkflowQueryError::StorageError("timer projection unavailable".into())
}

pub(crate) async fn read(
    pool: &PgPool,
    actor: Uuid,
    instance: Uuid,
) -> Result<TimerProjection, WorkflowQueryError> {
    // Same REPEATABLE READ snapshot for enabled principal, trusted scheduler
    // binding, timers and HR delivery status. No target lookup before auth.
    let mut tx = query_visibility::actor_snapshot(pool, actor, None, "workflow_timers").await?;
    if !query_visibility::check_global_scheduler_read(&mut tx, actor).await? {
        return Err(WorkflowQueryError::SchedulerReadRoleRequired);
    }
    let timers = sqlx::query_as(
        "SELECT node_visit_id, timer_kind, state, next_fire_at, attempt_count,
                last_error_code, escalation_reason, generation
           FROM workflow_timers
          WHERE workflow_instance_id = $1
          ORDER BY next_fire_at, id",
    )
    .bind(instance)
    .fetch_all(&mut *tx)
    .await
    .map_err(storage)?;
    let wakes = sqlx::query_as(
        "SELECT v.node_visit_id, o.event_key, o.payload->>'reason' AS reason,
                o.payload->>'generation' AS generation, o.attempt_count,
                o.next_attempt_at, o.last_error, o.delivered_at IS NOT NULL AS delivered,
                o.dead_lettered_at IS NOT NULL AS dead_lettered
           FROM workflow_outbox o
           LEFT JOIN workflow_node_visits v ON v.workflow_instance_id = o.workflow_instance_id
                AND v.node_visit_id::text = o.payload->>'nodeVisitId'
                AND o.workflow_instance_id::text = o.payload->>'workflowInstanceId'
                AND o.event_key = o.payload->>'requestId'
                AND o.payload->>'phase' = 'HR_ESCALATION'
                AND jsonb_typeof(o.payload->'generation') = 'number'
          WHERE o.workflow_instance_id = $1 AND o.outbox_kind = 'HR_ESCALATION_WAKE'
          ORDER BY o.created_at, o.outbox_id",
    )
    .bind(instance)
    .fetch_all(&mut *tx)
    .await
    .map_err(storage)?;
    tx.commit().await.map_err(storage)?;
    project(instance, timers, wakes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn wake(instance: Uuid, visit: Uuid, reason: &str) -> WakeFields {
        WakeFields {
            node_visit_id: Some(visit),
            event_key: outbox::hr_escalation_request_id(instance, visit, reason, 1),
            reason: Some(reason.to_owned()),
            generation: Some("1".into()),
            next_attempt_at: Utc::now(),
            attempt_count: 2,
            last_error: Some("Bearer secret-token client_secret=private".into()),
            delivered: false,
            dead_lettered: false,
        }
    }

    #[test]
    fn timer_projection_is_closed_and_links_only_observed_exact_wakes() {
        let instance = Uuid::new_v4();
        let visit = Uuid::new_v4();
        let at = Utc::now();
        let timer = |state: &str, generation| TimerFields {
            node_visit_id: visit,
            timer_kind: "HR_ESCALATION_SLA".into(),
            state: state.into(),
            next_fire_at: at,
            attempt_count: 1,
            last_error_code: Some("secret-token".into()),
            escalation_reason: Some("SLA_EXHAUSTED".into()),
            generation,
        };
        let wake = wake(instance, visit, "SLA_EXHAUSTED");
        let request_id = wake.event_key.clone();
        let retry_at = wake.next_attempt_at;
        let result = project(
            instance,
            vec![timer("FIRED", 1), timer("FIRED", 2), timer("CANCELLED", 1)],
            vec![wake],
        )
        .unwrap();
        let body = serde_json::to_value(result).unwrap();
        assert_eq!(
            body["timers"][0],
            json!({
                "workflowInstanceId": instance, "nodeVisitId": visit,
                "timerKind": "HR_ESCALATION_SLA", "state": "FIRED",
                "nextFireAt": at, "attemptCount": 1,
                "lastErrorCode": "REDACTED", "hrEscalationRequestId": request_id
            })
        );
        assert_eq!(
            body["hrEscalations"][0],
            json!({
                "workflowInstanceId": instance, "nodeVisitId": visit,
                "timerKind": null, "state": "PENDING",
                "nextFireAt": retry_at, "attemptCount": 2,
                "lastErrorCode": "REDACTED", "hrEscalationRequestId": request_id
            })
        );
        assert!(body["timers"][1]["hrEscalationRequestId"].is_null());
        assert!(body["timers"][2]["hrEscalationRequestId"].is_null());
        assert!(!body.to_string().contains("secret"));
    }

    #[test]
    fn timer_projection_includes_standalone_feedback() {
        let instance = Uuid::new_v4();
        let visit = Uuid::new_v4();
        let mut feedback = wake(instance, visit, "AGENT_DISABLED");
        feedback.last_error = Some("HR_WAKE_REJECTED".into());
        feedback.dead_lettered = true;
        let body =
            serde_json::to_value(project(instance, vec![], vec![feedback]).unwrap()).unwrap();
        assert_eq!(body["timers"], json!([]));
        let status = &body["hrEscalations"][0];
        assert_eq!(status["state"], "DEAD_LETTERED");
        assert_eq!(status["lastErrorCode"], "HR_WAKE_REJECTED");
        assert!(status["nextFireAt"].is_null());
    }

    #[test]
    fn timer_projection_keeps_bad_wakes_visible_without_poisoning_the_instance() {
        let instance = Uuid::new_v4();
        let other = Uuid::new_v4();
        let visit = Uuid::new_v4();
        let mut missing = wake(instance, visit, "AGENT_DISABLED");
        missing.node_visit_id = None; // LEFT JOIN rejected a foreign or missing visit.
        missing.generation = None;
        let mut wrong_generation = wake(instance, visit, "AGENT_DISABLED");
        wrong_generation.generation = Some("secret".into());
        let mut bad_payload = wake(instance, visit, "AGENT_DISABLED");
        bad_payload.last_error = Some("HR_WAKE_INVALID_PAYLOAD".into());
        bad_payload.dead_lettered = true;
        let wakes = vec![
            wake(instance, visit, "AGENT_DISABLED"),
            wake(instance, visit, "private"),
            wake(other, visit, "AGENT_DISABLED"),
            missing,
            wrong_generation,
            bad_payload,
        ];
        let body = serde_json::to_value(project(instance, vec![], wakes).unwrap()).unwrap();
        let statuses = body["hrEscalations"].as_array().unwrap();
        assert_eq!(statuses.len(), 6);
        assert_eq!(statuses[0]["nodeVisitId"], json!(visit));
        assert!(statuses[0]["hrEscalationRequestId"].is_string());
        for invalid in &statuses[1..] {
            assert_eq!(invalid["lastErrorCode"], "HR_WAKE_INVALID_PAYLOAD");
            assert!(invalid["hrEscalationRequestId"].is_null());
            assert!(invalid["nodeVisitId"].is_null());
        }
        assert_eq!(statuses[5]["state"], "DEAD_LETTERED");
        let serialized = body.to_string();
        assert!(!serialized.contains(&other.to_string()));
        assert!(!serialized.contains("secret"));
        assert!(!serialized.contains("private"));
    }
}
