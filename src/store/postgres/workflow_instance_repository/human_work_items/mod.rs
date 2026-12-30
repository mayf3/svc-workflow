//! CTR-HWI-001..005. No independent task lifecycle or automatic assignment.
use crate::auth::work_item::Actor;
use crate::http::error::ApiError;
use axum::http::StatusCode;
use serde_json::Value;
use sqlx::{Postgres, Transaction};

mod grant;
mod issuer;
pub use grant::run_installed_job;
pub(crate) use issuer::begin_proof;
mod material;
mod projection;
mod submission;
pub(crate) use material::MaterialAuthority;
pub(crate) use projection::{list, one, Page};
pub(crate) use submission::{receipt, submit, Choice};

type Tx<'a> = Transaction<'a, Postgres>;
fn unavailable() -> ApiError {
    ApiError::service_unavailable("work_item_unverified", "unable to verify current work item")
}
fn storage(_: sqlx::Error) -> ApiError {
    unavailable()
}
fn missing() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "work_item_not_found",
        "work item or receipt not found",
    )
}
fn conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "work_item_conflict",
        "work item changed or key already used",
    )
}
fn reject() -> ApiError {
    ApiError::unprocessable("work_item_pending", "work item requires verification")
}
fn digest(v: &Value) -> Result<String, ApiError> {
    crate::domain::definition::digest::compute_json_digest(v).map_err(|_| unavailable())
}
fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Reads take the shared publication barriers *before* acquiring a business
/// view. A repeatable-read snapshot opened by the lock call itself could
/// otherwise predate a revocation that the reader waited for.
async fn view_tx(pool: &sqlx::PgPool, domain: uuid::Uuid) -> Result<Tx<'static>, ApiError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED, READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
    crate::store::postgres::publication::identity_snapshot(&mut tx)
        .await
        .map_err(storage)?;
    sqlx::query("SELECT pg_advisory_xact_lock_shared(51304,hashtext($1::uuid::text))")
        .bind(domain)
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
    Ok(tx)
}

/// Locate the newest statement first, including revocations and expired rows.
/// An inactive statement must never reveal a previous valid one.
async fn current(
    tx: &mut Tx<'_>,
    principal: uuid::Uuid,
    domain: uuid::Uuid,
    client: &str,
) -> Result<(i64, i64, bool), ApiError> {
    sqlx::query_as(
        "WITH latest AS (
             SELECT * FROM workflow_human_work_item_grants
             WHERE principal_id=$1 AND domain_id=$2 AND client_id=$3
             ORDER BY grant_epoch DESC LIMIT 1
         )
         SELECT g.grant_epoch,g.expires_at,g.permission='submit'
         FROM latest g JOIN principals p USING(principal_id)
         JOIN domains d USING(domain_id) JOIN workflow_m5_epochs e USING(domain_id)
         JOIN workflow_command_receipts r ON r.command_id=g.command_id
         WHERE NOT pg_is_in_recovery() AND p.enabled AND p.principal_type='HUMAN'
           AND d.enabled AND e.eligibility_epoch=g.eligibility_epoch
           AND r.command_type='MANAGE_HUMAN_WORK_ITEM_GRANT' AND r.receipt_status='COMPLETED'
           AND g.permission IN ('read','submit') AND g.expires_at>extract(epoch FROM clock_timestamp())
           AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines WHERE source_principal_id=$1)"
    ).bind(principal).bind(domain).bind(client).fetch_optional(&mut **tx).await.map_err(storage)?
    .ok_or_else(ApiError::forbidden)
}

async fn authorize(tx: &mut Tx<'_>, actor: &Actor, write: bool) -> Result<(), ApiError> {
    let (epoch, until, can_submit) =
        current(tx, actor.principal, actor.domain, &actor.client).await?;
    if actor.expires <= chrono::Utc::now().timestamp() {
        return Err(ApiError::unauthorized("expired_token", "access expired"));
    }
    if actor.epoch != epoch
        || actor.expires > until
        || (actor.submit && !can_submit)
        || (write && !actor.submit)
    {
        return Err(ApiError::forbidden());
    }
    Ok(())
}

async fn read_tx(pool: &sqlx::PgPool, actor: &Actor) -> Result<Tx<'static>, ApiError> {
    let mut tx = view_tx(pool, actor.domain).await?;
    authorize(&mut tx, actor, false).await?;
    Ok(tx)
}
