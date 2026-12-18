//! CTR-WTE-004 — atomic `/execution-unrunnable` fast-feedback transaction.
//!
//! One short transaction:
//!   1. acquire the command receipt `(principal_id, idempotency_key)`;
//!      a same-key replay still requires a live visit but never mutates
//!      timers or outbox rows; a same-key/different-payload
//!      conflict returns deterministic 409 without state change;
//!   2. for new commands and replays, lock and validate active BUSINESS + current
//!      visit (stale/terminal/mismatch roll back the receipt — conflicts are
//!      never recorded as processed);
//!   3. cancel every still-ARMED timer on the visit;
//!   4. enqueue at most one `HR_ESCALATION_WAKE` row for
//!      `(instance, visit, reason, generation=1)` gated by the feature switch;
//!   5. complete the receipt with the accepted outcome.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::application::workflow_instance::execution_unrunnable::{
    validate_fast_feedback_context, ExecutionUnrunnableCommand, ExecutionUnrunnableError,
    ExecutionUnrunnableOutcome, COMMAND_TYPE_EXECUTION_UNRUNNABLE, FAST_FEEDBACK_GENERATION,
};
use crate::domain::definition::digest;
use crate::store::postgres::{outbox, timers};

fn storage(error: sqlx::Error) -> ExecutionUnrunnableError {
    ExecutionUnrunnableError::StorageError(error.to_string())
}

enum ReceiptAcquire {
    Owned(Uuid),
    Replay(i32, serde_json::Value),
    Conflict,
    Processing,
}

async fn acquire_receipt(
    tx: &mut Transaction<'_, Postgres>,
    principal_id: Uuid,
    idempotency_key: &str,
    request_hash: &str,
) -> Result<ReceiptAcquire, ExecutionUnrunnableError> {
    let proposed = Uuid::new_v4();
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO workflow_command_receipts
             (command_id, principal_id, idempotency_key, command_type, request_hash, receipt_status)
         VALUES ($1, $2, $3, $4, $5, 'PROCESSING')
         ON CONFLICT (principal_id, idempotency_key) DO NOTHING
         RETURNING command_id",
    )
    .bind(proposed)
    .bind(principal_id)
    .bind(idempotency_key)
    .bind(COMMAND_TYPE_EXECUTION_UNRUNNABLE)
    .bind(request_hash)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    if let Some(command_id) = inserted {
        return Ok(ReceiptAcquire::Owned(command_id));
    }

    let row: Option<(
        String,
        String,
        String,
        Option<i32>,
        Option<serde_json::Value>,
    )> = sqlx::query_as(
        "SELECT command_type, receipt_status::text, request_hash,
                    response_status, response_body
               FROM workflow_command_receipts
              WHERE principal_id = $1 AND idempotency_key = $2
              FOR UPDATE",
    )
    .bind(principal_id)
    .bind(idempotency_key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let (command_type, status, original_hash, response_status, response_body) =
        row.ok_or_else(|| {
            ExecutionUnrunnableError::InternalConsistency(
                "receipt disappeared during acquire".to_string(),
            )
        })?;
    if command_type != COMMAND_TYPE_EXECUTION_UNRUNNABLE || original_hash != request_hash {
        return Ok(ReceiptAcquire::Conflict);
    }
    if status == "PROCESSING" {
        return Ok(ReceiptAcquire::Processing);
    }
    let response_status = response_status.ok_or_else(|| {
        ExecutionUnrunnableError::InternalConsistency(
            "completed receipt has no response status".to_string(),
        )
    })?;
    Ok(ReceiptAcquire::Replay(
        response_status,
        response_body.unwrap_or(serde_json::Value::Null),
    ))
}

async fn complete_receipt(
    tx: &mut Transaction<'_, Postgres>,
    command_id: Uuid,
    response_status: i32,
    response_body: &serde_json::Value,
) -> Result<(), ExecutionUnrunnableError> {
    let response_digest = digest::compute_json_digest(response_body)
        .map_err(ExecutionUnrunnableError::InternalConsistency)?;
    let affected = sqlx::query(
        "UPDATE workflow_command_receipts
            SET receipt_status = 'COMPLETED', response_status = $2,
                response_body = $3, response_digest = $4
          WHERE command_id = $1 AND receipt_status = 'PROCESSING'",
    )
    .bind(command_id)
    .bind(response_status)
    .bind(response_body)
    .bind(response_digest)
    .execute(&mut **tx)
    .await
    .map_err(storage)?
    .rows_affected();
    if affected != 1 {
        return Err(ExecutionUnrunnableError::InternalConsistency(
            "receipt completion affected an unexpected row count".to_string(),
        ));
    }
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
struct UnrunnableInstanceRow {
    execution_class: String,
    cancelled: bool,
    archived_at: Option<DateTime<Utc>>,
    domain_id: Uuid,
    current_node_visit_id: Option<Uuid>,
    node_type: Option<String>,
    visit_instance_matches: bool,
}

async fn lock_current_visit(
    tx: &mut Transaction<'_, Postgres>,
    command: &ExecutionUnrunnableCommand,
) -> Result<Uuid, ExecutionUnrunnableError> {
    // Lock order: instance row first, then timer rows (same as the timer
    // reconciler and all business transition/cancel paths).
    let instance: Option<UnrunnableInstanceRow> = sqlx::query_as(
        "SELECT wi.execution_class::text AS execution_class,
                wi.cancelled,
                wi.archived_at,
                wi.domain_id,
                wi.current_node_visit_id,
                nd.node_type::text AS node_type,
                (nv.node_visit_id IS NOT NULL) AS visit_instance_matches
           FROM workflow_instances wi
           LEFT JOIN workflow_node_visits nv
                  ON nv.node_visit_id = $2
                 AND nv.workflow_instance_id = wi.workflow_instance_id
           LEFT JOIN workflow_node_definitions nd ON nd.node_id = nv.node_id
                 AND nd.definition_version_id = wi.definition_version_id
          WHERE wi.workflow_instance_id = $1
          FOR UPDATE OF wi",
    )
    .bind(command.workflow_instance_id)
    .bind(command.node_visit_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;
    let Some(instance) = instance else {
        return Err(ExecutionUnrunnableError::InactiveInstance);
    };

    validate_fast_feedback_context(
        &instance.execution_class,
        instance.cancelled,
        instance.archived_at.is_some(),
        instance.current_node_visit_id,
        command.node_visit_id,
        instance.node_type.as_deref(),
        instance.visit_instance_matches,
    )?;

    Ok(instance.domain_id)
}

async fn apply_accepted(
    tx: &mut Transaction<'_, Postgres>,
    command: &ExecutionUnrunnableCommand,
    domain_id: Uuid,
) -> Result<(u64, bool), ExecutionUnrunnableError> {
    // Best-effort owner context for the wake payload; NULL is permitted by
    // the closed payload contract.
    let owner_principal_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT b.principal_id
           FROM domain_role_bindings b
           JOIN domains d ON d.domain_id = b.domain_id AND d.enabled = TRUE
           JOIN principals p ON p.principal_id = b.principal_id AND p.enabled = TRUE
          WHERE b.domain_id = $1 AND b.role_key = 'DOMAIN_OWNER' AND b.enabled = TRUE",
    )
    .bind(domain_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;

    let cancelled_timers =
        timers::cancel_visit_timers(tx, command.workflow_instance_id, command.node_visit_id)
            .await
            .map_err(storage)?;

    let wake_enqueued = outbox::queue_hr_escalation_wake(
        tx,
        command.workflow_instance_id,
        command.node_visit_id,
        owner_principal_id,
        Some(command.target_agent_id.as_str()),
        &command.error_code,
        FAST_FEEDBACK_GENERATION,
        command.observed_at,
        command.wake_emission_enabled,
    )
    .await
    .map_err(storage)?;

    Ok((cancelled_timers, wake_enqueued))
}

fn expected_outcome(command: &ExecutionUnrunnableCommand) -> ExecutionUnrunnableOutcome {
    ExecutionUnrunnableOutcome {
        accepted: true,
        replayed: false,
        workflow_instance_id: command.workflow_instance_id,
        node_visit_id: command.node_visit_id,
        reason: command.error_code.clone(),
        generation: FAST_FEEDBACK_GENERATION,
        request_id: outbox::hr_escalation_request_id(
            command.workflow_instance_id,
            command.node_visit_id,
            &command.error_code,
            FAST_FEEDBACK_GENERATION,
        ),
    }
}

pub async fn record_execution_unrunnable_tx(
    pool: &PgPool,
    command: ExecutionUnrunnableCommand,
) -> Result<ExecutionUnrunnableOutcome, ExecutionUnrunnableError> {
    // A shadow/rollback report must not cancel timers or consume a receipt
    // that could suppress the same report after enablement.
    if !command.wake_emission_enabled {
        return Err(ExecutionUnrunnableError::EscalationDisabled);
    }

    let mut tx = pool.begin().await.map_err(storage)?;
    let receipt = acquire_receipt(
        &mut tx,
        command.principal_id,
        &command.idempotency_key,
        &command.request_hash,
    )
    .await?;

    // Only return the closed, canonical result. A stored reply is never
    // copied into the response or audit as arbitrary strings.
    let mut outcome = expected_outcome(&command);
    let body = serde_json::to_value(&outcome).map_err(|_| {
        ExecutionUnrunnableError::InternalConsistency("outcome serialization failed".into())
    })?;
    let owned = match receipt {
        ReceiptAcquire::Owned(command_id) => Some(command_id),
        ReceiptAcquire::Replay(200, stored) if stored == body => None,
        ReceiptAcquire::Replay(..) => {
            return Err(ExecutionUnrunnableError::InternalConsistency(
                "execution-unrunnable replay does not match expected outcome".into(),
            ));
        }
        ReceiptAcquire::Conflict => return Err(ExecutionUnrunnableError::PayloadMismatch),
        ReceiptAcquire::Processing => return Err(ExecutionUnrunnableError::CommandStillProcessing),
    };

    // Revalidate under the same row lock even on replay. A late report
    // must fail with 409, regardless of whether its receipt already exists.
    // Any error before commit drops the transaction, rolling back the insert.
    let domain_id = lock_current_visit(&mut tx, &command).await?;
    let (cancelled_timers, wake_enqueued) = if let Some(command_id) = owned {
        let effects = apply_accepted(&mut tx, &command, domain_id).await?;
        complete_receipt(&mut tx, command_id, 200, &body).await?;
        tx.commit().await.map_err(storage)?;
        effects
    } else {
        tx.rollback().await.map_err(storage)?;
        outcome.replayed = true;
        (0, false)
    };

    audit_handled(&outcome, cancelled_timers, wake_enqueued);
    Ok(outcome)
}

fn audit_handled(outcome: &ExecutionUnrunnableOutcome, cancelled_timers: u64, wake_enqueued: bool) {
    tracing::info!(
        event = "execution_unrunnable",
        outcome = if outcome.replayed { "replayed" } else { "accepted" },
        workflow_instance_id = %outcome.workflow_instance_id,
        node_visit_id = %outcome.node_visit_id,
        reason = %outcome.reason,
        generation = outcome.generation,
        request_id = %outcome.request_id,
        cancelled_timers,
        wake_enqueued,
        "execution-unrunnable handled"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execution_unrunnable_audit_only_contains_canonical_coordinates_and_effects() {
        let command = ExecutionUnrunnableCommand {
            principal_id: Uuid::new_v4(),
            idempotency_key: "secret-idempotency-key".into(),
            request_hash: "secret-hash".into(),
            workflow_instance_id: Uuid::new_v4(),
            node_visit_id: Uuid::new_v4(),
            target_agent_id: "Bearer secret-agent-token".into(),
            error_code: "AGENT_DISABLED".into(),
            observed_at: Utc::now(),
            wake_emission_enabled: true,
        };
        let mut outcome = expected_outcome(&command);
        let audit = crate::timer_reconciler::capture_audit(|| {
            audit_handled(&outcome, 3, true);
            outcome.replayed = true;
            audit_handled(&outcome, 0, false);
        });
        for expected in [
            "execution_unrunnable",
            "accepted",
            "replayed",
            "cancelled_timers=3",
            "wake_enqueued=true",
            "wake_enqueued=false",
            &outcome.request_id,
        ] {
            assert!(audit.contains(expected), "missing audit field {expected}");
        }
        assert!(!audit.contains("secret"));
        assert!(!audit.contains(&command.principal_id.to_string()));
    }
}
