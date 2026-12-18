//! CTR-WTE-004 — atomic `/execution-unrunnable` fast-feedback transaction.
//!
//! One short transaction:
//!   1. acquire the command receipt `(principal_id, idempotency_key)`;
//!      a replay with the same payload returns the stored wake identity and
//!      never mutates timers or outbox rows; a same-key/different-payload
//!      conflict returns deterministic 409 without state change;
//!   2. lock the instance row and revalidate active BUSINESS class + current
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

    let row: Option<(String, String, String, Option<i32>, Option<serde_json::Value>)> =
        sqlx::query_as(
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
    let (command_type, status, original_hash, response_status, response_body) = row.ok_or_else(
        || {
            ExecutionUnrunnableError::InternalConsistency(
                "receipt disappeared during acquire".to_string(),
            )
        },
    )?;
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
    let response_digest =
        digest::compute_json_digest(response_body).map_err(ExecutionUnrunnableError::InternalConsistency)?;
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

async fn apply_accepted(
    tx: &mut Transaction<'_, Postgres>,
    command: &ExecutionUnrunnableCommand,
) -> Result<ExecutionUnrunnableOutcome, ExecutionUnrunnableError> {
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

    // Best-effort owner context for the wake payload; NULL is permitted by
    // the closed payload contract.
    let owner_principal_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT b.principal_id
           FROM domain_role_bindings b
           JOIN domains d ON d.domain_id = b.domain_id AND d.enabled = TRUE
           JOIN principals p ON p.principal_id = b.principal_id AND p.enabled = TRUE
          WHERE b.domain_id = $1 AND b.role_key = 'DOMAIN_OWNER' AND b.enabled = TRUE",
    )
    .bind(instance.domain_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?;

    let cancelled_timers = timers::cancel_visit_timers(
        tx,
        command.workflow_instance_id,
        command.node_visit_id,
    )
    .await
    .map_err(storage)?;

    let generation = FAST_FEEDBACK_GENERATION;
    let request_id = outbox::hr_escalation_request_id(
        command.workflow_instance_id,
        command.node_visit_id,
        &command.error_code,
        generation,
    );
    let wake_enqueued = outbox::queue_hr_escalation_wake(
        tx,
        command.workflow_instance_id,
        command.node_visit_id,
        owner_principal_id,
        Some(command.target_agent_id.as_str()),
        &command.error_code,
        generation,
        command.observed_at,
        command.wake_emission_enabled,
    )
    .await
    .map_err(storage)?;

    tracing::info!(
        workflow_instance_id = %command.workflow_instance_id,
        node_visit_id = %command.node_visit_id,
        target_agent_id = %command.target_agent_id,
        reason = %command.error_code,
        generation,
        request_id = %request_id,
        cancelled_timers,
        wake_enqueued,
        wake_emission_enabled = command.wake_emission_enabled,
        "execution-unrunnable fast feedback accepted"
    );

    Ok(ExecutionUnrunnableOutcome {
        accepted: true,
        replayed: false,
        workflow_instance_id: command.workflow_instance_id,
        node_visit_id: command.node_visit_id,
        reason: command.error_code.clone(),
        generation,
        request_id,
    })
}

pub async fn record_execution_unrunnable_tx(
    pool: &PgPool,
    command: ExecutionUnrunnableCommand,
) -> Result<ExecutionUnrunnableOutcome, ExecutionUnrunnableError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    let receipt = acquire_receipt(
        &mut tx,
        command.principal_id,
        &command.idempotency_key,
        &command.request_hash,
    )
    .await?;

    match receipt {
        ReceiptAcquire::Owned(command_id) => {
            let outcome = match apply_accepted(&mut tx, &command).await {
                Ok(outcome) => outcome,
                Err(error) => {
                    // Conflicts/rejections are not processed state: roll back
                    // the receipt insert so a corrected request may proceed.
                    tx.rollback().await.map_err(storage)?;
                    return Err(error);
                }
            };
            let body = serde_json::to_value(&outcome).map_err(|error| {
                ExecutionUnrunnableError::InternalConsistency(format!(
                    "outcome serialization failed: {error}"
                ))
            })?;
            complete_receipt(&mut tx, command_id, 200, &body).await?;
            tx.commit().await.map_err(storage)?;
            Ok(outcome)
        }
        ReceiptAcquire::Replay(status, body) => {
            if status != 200 {
                tx.rollback().await.map_err(storage)?;
                return Err(ExecutionUnrunnableError::InternalConsistency(format!(
                    "replayed execution-unrunnable receipt has unexpected status {status}"
                )));
            }
            let mut outcome: ExecutionUnrunnableOutcome =
                serde_json::from_value(body).map_err(|error| {
                    ExecutionUnrunnableError::InternalConsistency(format!(
                        "execution-unrunnable replay body mismatch: {error}"
                    ))
                })?;
            outcome.replayed = true;
            tx.rollback().await.map_err(storage)?;
            tracing::info!(
                workflow_instance_id = %outcome.workflow_instance_id,
                node_visit_id = %outcome.node_visit_id,
                reason = %outcome.reason,
                request_id = %outcome.request_id,
                "execution-unrunnable fast feedback replayed"
            );
            Ok(outcome)
        }
        ReceiptAcquire::Conflict => {
            tx.rollback().await.map_err(storage)?;
            tracing::warn!(
                workflow_instance_id = %command.workflow_instance_id,
                node_visit_id = %command.node_visit_id,
                "execution-unrunnable idempotency key reused with a different payload"
            );
            Err(ExecutionUnrunnableError::PayloadMismatch)
        }
        ReceiptAcquire::Processing => {
            tx.rollback().await.map_err(storage)?;
            Err(ExecutionUnrunnableError::CommandStillProcessing)
        }
    }
}
