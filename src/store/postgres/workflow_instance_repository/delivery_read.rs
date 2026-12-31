//! CTR-CD-004. Re-evaluate under the same identity and domain barriers after
//! committing the audit. A successful read never exposes the underlying work.
use super::{execution_receipt::record_read, query_visibility as visibility};
use crate::application::workflow_instance::execution_receipt::Unavailable;
use crate::store::postgres::publication;
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

#[derive(PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Outcome {
    terminal: bool,
    delivered: bool,
    acceptance_id: Option<Uuid>,
    business_matter_id: Option<Uuid>,
}

#[derive(PartialEq)]
pub(crate) enum Read {
    Allowed(Outcome),
    NoScope,
    Malformed,
    Invisible,
}

impl Read {
    fn audit(&self) -> &'static str {
        match self {
            Self::Allowed(_) => "AUTHORIZED",
            Self::NoScope => "SCOPE_REQUIRED",
            Self::Malformed => "INVALID_QUERY",
            Self::Invisible => "NOT_VISIBLE",
        }
    }
}

async fn evaluate(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    scoped: bool,
    id: Option<Uuid>,
) -> Result<Read, Unavailable> {
    sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .execute(&mut **tx)
        .await?;
    if !scoped {
        return Ok(Read::NoScope);
    }
    let Some(id) = id else {
        return Ok(Read::Malformed);
    };
    publication::identity_snapshot(tx).await?;
    let Some(domain) = sqlx::query_scalar::<_, Uuid>(
        "SELECT domain_id FROM workflow_instances WHERE workflow_instance_id=$1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(Read::Invisible);
    };
    sqlx::query("SELECT pg_advisory_xact_lock_shared(51304,hashtext($1::uuid::text))")
        .bind(domain)
        .execute(&mut **tx)
        .await?;
    if visibility::actor_state(tx, actor)
        .await
        .map_err(|_| Unavailable)?
        != Some(true)
    {
        return Ok(Read::Invisible);
    }
    let Some(base) = visibility::load_base(tx, id)
        .await
        .map_err(|_| Unavailable)?
    else {
        return Ok(Read::Invisible);
    };
    if base.domain_id != domain
        || !base.domain_enabled
        || visibility::classify_visibility(tx, &base, actor)
            .await
            .map_err(|_| Unavailable)?
            .is_none()
    {
        return Ok(Read::Invisible);
    }
    visibility::validate_base(&base).map_err(|_| Unavailable)?;
    visibility::validate_all_facts(tx, &base)
        .await
        .map_err(|_| Unavailable)?;
    let terminal_node = base.current_node_type.as_deref() == Some("TERMINAL");
    // Only an immutable, command-backed seal on this terminal visit counts.
    // Archival changes the state version but not that visit.
    let acceptance_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT a.acceptance_id FROM workflow_acceptances a
         JOIN workflow_events e ON e.event_id=a.terminal_event_id
            AND e.workflow_instance_id=a.workflow_instance_id AND e.transition_effect='ADVANCE'
            AND e.submission_id=a.reviewer_submission_id
         JOIN workflow_command_receipts r ON r.command_id=e.command_id
            AND r.receipt_status='COMPLETED' AND r.response_status BETWEEN 200 AND 299
         WHERE a.workflow_instance_id=$1 AND e.target_node_visit_id=$2",
    )
    .bind(id)
    .bind(base.current_node_visit_id)
    .fetch_optional(&mut **tx)
    .await?;
    if acceptance_id.is_some() && (!terminal_node || base.instance_cancelled) {
        return Err(Unavailable);
    }
    Ok(Read::Allowed(Outcome {
        terminal: base.instance_cancelled || terminal_node,
        delivered: acceptance_id.is_some(),
        acceptance_id,
        business_matter_id: None,
    }))
}

pub(crate) async fn read(
    pool: &PgPool,
    actor: Uuid,
    scoped: bool,
    id: Option<Uuid>,
) -> Result<Read, Unavailable> {
    let op = id
        .map(|v| format!("delivery.read/{v}"))
        .unwrap_or_else(|| "delivery.read".into());
    let mut tx = pool.begin().await?;
    let first = evaluate(&mut tx, actor, scoped, id).await?;
    let audit = record_read(&mut tx, actor, op.clone(), first.audit()).await?;
    tx.commit().await?;
    let mut release = pool.begin().await?;
    let decision = if matches!(first, Read::Allowed(_)) {
        Some(evaluate(&mut release, actor, scoped, id).await?)
    } else {
        None
    };
    if !audit.committed(&mut release).await? {
        return Err(Unavailable);
    }
    if let Some(changed) = decision.filter(|v| v != &first) {
        if matches!(changed, Read::Allowed(_)) {
            return Err(Unavailable);
        }
        let denial = record_read(&mut release, actor, op, changed.audit()).await?;
        release.commit().await?;
        let mut last = pool.begin().await?;
        if !audit.committed(&mut last).await? || !denial.committed(&mut last).await? {
            return Err(Unavailable);
        }
        last.commit().await?;
        return Ok(changed);
    }
    release.commit().await?;
    Ok(first)
}
