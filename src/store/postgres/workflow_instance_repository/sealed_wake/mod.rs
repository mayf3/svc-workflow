//! CTR-CW. The only source of a wake is an acceptance in the sealing tx.
//! Worker recovery is by the same native create receipt, never a remote send.
use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

mod access;
mod admission;
mod dispatch;
mod enqueue;
mod graph;
#[cfg(test)]
mod reset_test;
mod subscriptions;
pub(crate) use access::{execute, Caller, Request};
pub(crate) use admission::{allow_assistance, observe_rejection, reconcile};
pub(crate) use dispatch::batch;
pub(super) use enqueue::enqueue;

type Tx<'a> = Transaction<'a, Postgres>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    Malformed,
    Forbidden,
    Invisible,
    Conflict,
    Invalid,
    Unavailable,
}

impl Problem {
    pub(crate) fn code(self) -> u16 {
        match self {
            Self::Malformed => 400,
            Self::Forbidden => 403,
            Self::Invisible => 404,
            Self::Conflict => 409,
            Self::Invalid => 422,
            Self::Unavailable => 503,
        }
    }
}
impl From<sqlx::Error> for Problem {
    fn from(error: sqlx::Error) -> Self {
        tracing::warn!(code=?error.as_database_error().and_then(|e|e.code()),"wake storage unavailable");
        Self::Unavailable
    }
}

type Result<T> = std::result::Result<T, Problem>;

pub(crate) fn reserved(key: &str) -> bool {
    let Some((id, generation)) = key.strip_prefix("wake:").and_then(|s| s.split_once(":g")) else {
        return false;
    };
    Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id)
        && !generation.is_empty()
        && !generation.starts_with('0')
        && generation.bytes().all(|b| b.is_ascii_digit())
}

#[derive(sqlx::FromRow)]
struct Subscription {
    subscription_id: Uuid,
    domain_id: Uuid,
    source_definition_id: Uuid,
    target_definition_id: Uuid,
    source_definition_version_id: Uuid,
    target_definition_version_id: Uuid,
    source_digest: String,
    target_digest: String,
    created_by_principal_id: Uuid,
    eligibility_epoch: i64,
    payload_template: Value,
    enabled: bool,
    mode: String,
    generation: i64,
}

impl Subscription {
    fn response(&self) -> Value {
        json!({"subscriptionId":self.subscription_id,"generation":self.generation,
               "enabled":self.enabled,"mode":self.mode})
    }
    async fn lock(tx: &mut Tx<'_>, id: Uuid) -> Result<Self> {
        sqlx::query_as("SELECT * FROM workflow_subscriptions WHERE subscription_id=$1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(Problem::Invisible)
    }
}

async fn begin(pool: &sqlx::PgPool) -> Result<Tx<'_>> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
