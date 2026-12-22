//! OWNER_PENDING TTL reconcile — store-side sweep primitives (Formal Module 12).
//!
//! Reads open assistance cases with their instance/domain context, classifies
//! them via `crate::domain::workflow_instance::owner_pending_ttl`, and carries
//! out the bounded-exit decision table. Zero DB migration: fault classification
//! and TTL live inside the existing JSON payloads and `void_reason_code`.
//!
//! Wake rows reuse the proven `OWNER_ASSISTANCE_WAKE` transport (167/167
//! delivered) with tiered event keys — `owner-assistance:{case}:{sla|reassign|
//! exit}` — so `ON CONFLICT DO NOTHING` gives exactly-once wake per tier.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::domain::definition::digest;
use crate::domain::workflow_instance::assistance::AssistanceError;

fn storage(error: sqlx::Error) -> AssistanceError {
    AssistanceError::StorageError(error.to_string())
}

/// One open assistance case with the context the reconciler needs.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct OwnerPendingCaseRow {
    pub case_id: Uuid,
    pub instance_id: Uuid,
    pub domain_id: Uuid,
    pub visit_id: Uuid,
    pub status: String,
    pub requested_by: Uuid,
    pub request_payload: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub workflow_state_version: i32,
    pub execution_class: String,
}

pub(crate) async fn list_open_owner_pending_cases(
    pool: &PgPool,
) -> Result<Vec<OwnerPendingCaseRow>, AssistanceError> {
    sqlx::query_as(
        "SELECT ac.assistance_case_id AS case_id, ac.workflow_instance_id AS instance_id,
                wi.domain_id, ac.node_visit_id AS visit_id, ac.status::text AS status,
                ac.requested_by_principal_id AS requested_by,
                ac.request_payload, ac.created_at,
                wi.workflow_state_version, wi.execution_class::text AS execution_class
           FROM workflow_assistance_cases ac
           JOIN workflow_instances wi ON wi.workflow_instance_id = ac.workflow_instance_id
          WHERE ac.status IN ('OWNER_PENDING','HUMAN_REQUIRED')
          ORDER BY ac.created_at",
    )
    .fetch_all(pool)
    .await
    .map_err(storage)
}

/// The arbiter tier for a domain: an enabled WORKFLOW_ADMIN binding when one
/// exists, else the Domain Owner again (re-wake with tier payload). Read-only.
pub(crate) async fn resolve_arbiter_for_domain(
    pool: &PgPool,
    domain_id: Uuid,
    fallback_owner: Uuid,
) -> Result<Uuid, AssistanceError> {
    let arbiter: Option<Uuid> = sqlx::query_scalar(
        "SELECT b.principal_id
           FROM domain_role_bindings b
           JOIN principals p ON p.principal_id = b.principal_id AND p.enabled = TRUE
          WHERE b.domain_id = $1 AND b.role_key = 'WORKFLOW_ADMIN' AND b.enabled = TRUE
          ORDER BY b.principal_id
          LIMIT 1",
    )
    .bind(domain_id)
    .fetch_optional(pool)
    .await
    .map_err(storage)?;
    Ok(arbiter.unwrap_or(fallback_owner))
}

/// Current enabled Domain Owner of the case's domain (wake target).
pub(crate) async fn resolve_domain_owner(
    pool: &PgPool,
    domain_id: Uuid,
) -> Result<Option<Uuid>, AssistanceError> {
    sqlx::query_scalar(
        "SELECT b.principal_id
           FROM domain_role_bindings b
           JOIN domains d ON d.domain_id = b.domain_id AND d.enabled = TRUE
           JOIN principals p ON p.principal_id = b.principal_id AND p.enabled = TRUE
          WHERE b.domain_id = $1 AND b.role_key = 'DOMAIN_OWNER' AND b.enabled = TRUE",
    )
    .bind(domain_id)
    .fetch_optional(pool)
    .await
    .map_err(storage)
}

/// Queue one tiered OWNER_ASSISTANCE_WAKE row. `tier` ∈ {"sla","reassign",
/// "exit"}; the tier is part of the event key so each tier wakes at most once
/// per case (retry/replay safe via ON CONFLICT). Returns true when a row was
/// newly inserted. BUSINESS-class only (mirrors the system ingress policy).
pub(crate) async fn queue_tiered_owner_wake(
    pool: &PgPool,
    row: &OwnerPendingCaseRow,
    owner_principal_id: Uuid,
    tier: &str,
    reason: &str,
) -> Result<bool, AssistanceError> {
    if row.execution_class != "BUSINESS" {
        return Ok(false);
    }
    // Payload shape is the proven 5-field closed contract accepted by the
    // agent-core receiver (requireClosedBody): the tier lives ONLY in the
    // event key (dedup) and the reason string — never as an extra field.
    let payload = serde_json::json!({
        "workflowInstanceId": row.instance_id,
        "nodeVisitId": row.visit_id,
        "assistanceCaseId": row.case_id,
        "ownerPrincipalId": owner_principal_id,
        "reason": reason,
    });
    let inserted = sqlx::query(
        "INSERT INTO workflow_outbox
             (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
         VALUES ($1, $2, 'OWNER_ASSISTANCE_WAKE', $3, $4)
         ON CONFLICT (outbox_kind, event_key) DO NOTHING",
    )
    .bind(Uuid::new_v4())
    .bind(row.instance_id)
    .bind(format!("owner-assistance:{}:{}", row.case_id, tier))
    .bind(&payload)
    .execute(pool)
    .await
    .map_err(storage)?
    .rows_affected();
    Ok(inserted > 0)
}

/// TTL auto-dequeue for INTERNAL fault exits: void the case under a COMPLETED
/// reconcile receipt (the void stage is deliberately not trigger-validated;
/// only CHECK3 requires a voided_by_command_id). Returns false when the case
/// was already closed. `reason_code` carries the fault class — the only
/// zero-migration slot that survives the exit.
pub(crate) async fn void_owner_pending_case(
    pool: &PgPool,
    case_id: Uuid,
    actor: Uuid,
    reason_code: &str,
) -> Result<bool, AssistanceError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    let receipt_id = Uuid::new_v4();
    let idempotency_key = format!("reconcile-void:{case_id}");
    let body = serde_json::json!({"source": "owner_pending_reconcile", "reasonCode": reason_code});
    let request_hash = digest::compute_json_digest(&body)
        .map_err(AssistanceError::InternalConsistency)?;
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO workflow_command_receipts
             (command_id, principal_id, idempotency_key, command_type, request_hash, receipt_status)
         VALUES ($1, $2, $3, 'RECONCILE_VOID_OWNER_PENDING', $4, 'PROCESSING')
         ON CONFLICT (principal_id, idempotency_key) DO NOTHING
         RETURNING command_id",
    )
    .bind(receipt_id)
    .bind(actor)
    .bind(&idempotency_key)
    .bind(&request_hash)
    .fetch_optional(&mut *tx)
    .await
    .map_err(storage)?;
    let command_id = match inserted {
        Some(id) => id,
        // Already processed this void once — the case state decides below.
        None => {
            tx.commit().await.map_err(storage)?;
            return Ok(false);
        }
    };
    let response_digest = digest::compute_json_digest(&serde_json::json!({ "voided": true }))
        .map_err(AssistanceError::InternalConsistency)?;
    sqlx::query(
        "UPDATE workflow_command_receipts
            SET receipt_status = 'COMPLETED', response_status = 200,
                response_body = $2, response_digest = $3, completed_at = now()
          WHERE command_id = $1 AND receipt_status = 'PROCESSING'",
    )
    .bind(command_id)
    .bind(serde_json::json!({ "voided": true }))
    .bind(&response_digest)
    .execute(&mut *tx)
    .await
    .map_err(storage)?;
    let affected = sqlx::query(
        "UPDATE workflow_assistance_cases
            SET status = 'VOIDED', voided_by_principal_id = $2, void_reason_code = $4,
                voided_by_command_id = $3, voided_at = now(), updated_at = now()
          WHERE assistance_case_id = $1 AND status IN ('OWNER_PENDING','HUMAN_REQUIRED')",
    )
    .bind(case_id)
    .bind(actor)
    .bind(command_id)
    .bind(reason_code)
    .execute(&mut *tx)
    .await
    .map_err(storage)?
    .rows_affected();
    tx.commit().await.map_err(storage)?;
    Ok(affected > 0)
}

/// Best-effort within-SLA owner wake for the escalation replay path (kills the
/// `escalated=false` no-op rotation): wakes only when the case is STILL
/// OWNER_PENDING, still inside t_reassign, and not woken in this tier before.
pub(crate) async fn wake_within_sla_if_due(
    pool: &PgPool,
    case_id: Uuid,
) -> Result<(), AssistanceError> {
    let rows = list_open_owner_pending_cases(pool).await?;
    let Some(row) = rows.into_iter().find(|r| r.case_id == case_id) else {
        return Ok(());
    };
    if row.status != "OWNER_PENDING" {
        return Ok(());
    }
    let age = (Utc::now() - row.created_at).num_minutes() as f64 / 60.0;
    if age > crate::domain::workflow_instance::owner_pending_ttl::T_REASSIGN_HOURS {
        return Ok(());
    }
    let Some(owner) = resolve_domain_owner(pool, row.domain_id).await? else {
        return Ok(());
    };
    queue_tiered_owner_wake(pool, &row, owner, "sla", "OWNER_PENDING_WITHIN_SLA_WAKE")
        .await
        .map(|_| ())
}
