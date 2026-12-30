//! CTR-HWI-001..005. No independent task lifecycle or automatic assignment.
use crate::auth::work_item::Actor;
use crate::http::error::ApiError;
use axum::http::StatusCode;
use serde_json::Value;
use sqlx::{Postgres, Transaction};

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

/// The issuer and the primary must agree on the exact client, domain, human
/// and current generation. No row is provisioned at installation. Epochs are
/// invalidated on disable/re-enable by the existing publication triggers.
async fn authorize(tx: &mut Tx<'_>, actor: &Actor, write: bool) -> Result<(), ApiError> {
    if actor.expires <= chrono::Utc::now().timestamp() {
        return Err(ApiError::unauthorized("expired_token", "access expired"));
    }
    let allowed:bool=sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT FROM principals p JOIN domain_role_bindings b USING(principal_id)
           JOIN domains d USING(domain_id) JOIN workflow_m5_epochs e USING(domain_id)
           WHERE p.principal_id=$1 AND p.enabled AND p.principal_type='HUMAN'
             AND d.enabled AND d.domain_id=$2 AND e.eligibility_epoch=$3
             AND b.enabled AND b.role_key='workflow.work_item.read:' || $4
             AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines WHERE source_principal_id=$1)
             AND (NOT $5 OR EXISTS (
                SELECT FROM domain_role_bindings s WHERE s.enabled AND s.domain_id=$2
                  AND s.principal_id=$1 AND s.role_key='workflow.work_item.submit:' || $4)))",
    ).bind(actor.principal).bind(actor.domain).bind(actor.epoch).bind(&actor.client)
     .bind(write).fetch_one(&mut **tx).await.map_err(storage)?;
    if !allowed || (write && !actor.submit) {
        return Err(ApiError::forbidden());
    }
    Ok(())
}

async fn read_tx(pool: &sqlx::PgPool, actor: &Actor) -> Result<Tx<'static>, ApiError> {
    let mut tx = pool.begin().await.map_err(storage)?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
    authorize(&mut tx, actor, false).await?;
    Ok(tx)
}
