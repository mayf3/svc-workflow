//! CTR-SWER-002. A publication has one authenticated subject and no write
//! capability for commands. Only the typed evidence below crosses the boundary.
use super::execution_escalation::compute_escalation_request_hash;
use crate::store::postgres::{
    publication, workflow_instance_repository::execution_receipt as store,
};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub(crate) const REASON: &str = "ATTEMPTS_EXHAUSTED";

pub(crate) struct Caller {
    pub actor: Uuid,
    pub direct: bool,
    pub execute: bool,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Lookup {
    pub idempotency_key: String,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub dispatch_intent_id: Uuid,
    pub attempt_count: i64,
    pub last_attempt_id: String,
}

#[derive(PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Evidence {
    #[serde(flatten)]
    pub coordinates: Lookup,
    pub reason: &'static str,
    pub assistance_case_id: Uuid,
    pub owner_principal_id: Uuid,
    pub requested_by_principal_id: Uuid,
    pub workflow_state_version: i32,
    pub event_sequence: i32,
}

#[derive(PartialEq)]
pub(crate) enum Decision {
    NoScope,
    Indirect,
    Disabled,
    Unbound,
    Malformed,
    Allowed(Option<Evidence>),
}

pub(crate) struct Unavailable;
impl From<sqlx::Error> for Unavailable {
    fn from(_: sqlx::Error) -> Self {
        Self
    }
}

async fn evaluate(
    tx: &mut Transaction<'_, Postgres>,
    caller: &Caller,
    query: Option<&Lookup>,
) -> Result<Decision, Unavailable> {
    // Take no snapshot before the identity fence. A pooled connection may
    // have a stronger default that fixes an outdated view while waiting.
    sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .execute(&mut **tx)
        .await?;
    if !caller.execute {
        return Ok(Decision::NoScope);
    }
    if !caller.direct {
        return Ok(Decision::Indirect);
    }
    publication::identity_snapshot(tx).await?;
    if !store::enabled_agent(tx, caller.actor).await? {
        return Ok(Decision::Disabled);
    }
    if !store::scheduler(tx, caller.actor).await? {
        return Ok(Decision::Unbound);
    }
    let Some(q) = query else {
        return Ok(Decision::Malformed);
    };
    let hash = compute_escalation_request_hash(
        &q.workflow_instance_id,
        &q.node_visit_id,
        REASON,
        Some(q.attempt_count),
        Some(&q.last_attempt_id),
        Some(q.dispatch_intent_id),
    )
    .map_err(|_| Unavailable)?;
    Ok(Decision::Allowed(
        store::matching(tx, caller.actor, q, &hash).await?,
    ))
}

pub(crate) async fn read(
    pool: &PgPool,
    caller: Caller,
    query: Option<Lookup>,
) -> Result<Decision, Unavailable> {
    // Never hold a pooled connection waiting for a second one. Discard
    // evidence if the authorized snapshot changed across the audit commit.
    let mut tx = pool.begin().await?;
    let first = evaluate(&mut tx, &caller, query.as_ref()).await?;
    let audit = store::record(&mut tx, caller.actor, query.as_ref(), &first).await?;
    tx.commit().await?;

    // CTR-SWER-002 / Publication.publish. An authenticated refusal needs
    // the same post-commit audit check as a positive or empty response.
    let mut release = pool.begin().await?;
    let current = if matches!(first, Decision::Allowed(_)) {
        Some(evaluate(&mut release, &caller, query.as_ref()).await?)
    } else {
        None
    };
    if !audit.committed(&mut release).await? {
        return Err(Unavailable);
    }
    if let Some(changed) = current.filter(|decision| decision != &first) {
        if matches!(changed, Decision::Allowed(_)) {
            return Err(Unavailable);
        }
        // Revocation is a second decision. Neither record can substitute
        // for the other. Check both after the denial commit, even on a
        // one-connection pool. This branch can never publish evidence.
        let denial = store::record(&mut release, caller.actor, query.as_ref(), &changed).await?;
        release.commit().await?;
        let mut final_check = pool.begin().await?;
        if !audit.committed(&mut final_check).await? || !denial.committed(&mut final_check).await? {
            return Err(Unavailable);
        }
        final_check.commit().await?;
        return Ok(changed);
    }
    // Shared publication fences cover the entire positive release decision.
    release.commit().await?;
    Ok(first)
}
