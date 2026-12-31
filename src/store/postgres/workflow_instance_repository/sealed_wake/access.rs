//! Native command ownership, post-commit audit check and current visibility.
use super::super::execution_receipt::record_read;
use super::*;
use crate::domain::definition::digest;
use crate::store::postgres::{
    owner_followup::current_owner_fence, provisioning_repository as receipts, publication,
};
use receipts::AcquireReceipt;
use sqlx::Acquire;

#[derive(Clone, Copy)]
pub(crate) struct Caller {
    pub actor: Uuid,
    pub direct: bool,
    pub human: bool,
    pub scoped: bool,
    pub writes: bool,
}

pub(crate) enum Request {
    Create,
    Change(Uuid),
    Read(Uuid),
    Rearm(Uuid),
}

impl Request {
    fn id(&self) -> Option<Uuid> {
        match self {
            Self::Create => None,
            Self::Change(id) | Self::Read(id) | Self::Rearm(id) => Some(*id),
        }
    }
    fn name(&self) -> &'static str {
        match self {
            Self::Create => "CREATE_WORKFLOW_SUBSCRIPTION",
            Self::Change(_) => "CHANGE_WORKFLOW_SUBSCRIPTION",
            Self::Read(_) => "READ_WORKFLOW_WAKE",
            Self::Rearm(_) => "REARM_WORKFLOW_WAKE",
        }
    }
    async fn domain(&self, tx: &mut Tx<'_>, body: &Value) -> Result<Uuid> {
        let domain: Option<Uuid> = match self {
            Self::Create => Some(
                serde_json::from_value(body.get("domainId").cloned().ok_or(Problem::Malformed)?)
                    .map_err(|_| Problem::Malformed)?,
            ),
            Self::Change(id) => {
                sqlx::query_scalar(
                    "SELECT domain_id FROM workflow_subscriptions WHERE subscription_id=$1",
                )
                .bind(id)
                .fetch_optional(&mut **tx)
                .await?
            }
            Self::Read(id) | Self::Rearm(id) => {
                sqlx::query_scalar(
                    "SELECT s.domain_id FROM workflow_wake_ledger w JOIN workflow_subscriptions s
                 USING(subscription_id) WHERE w.wake_id=$1",
                )
                .bind(id)
                .fetch_optional(&mut **tx)
                .await?
            }
        };
        domain.ok_or(Problem::Invisible)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Owner {
    pub id: Uuid,
    pub epoch: i64,
    pub human: bool,
}

pub(super) async fn owner(tx: &mut Tx<'_>, domain: Uuid) -> Result<Owner> {
    let rows:Vec<(Uuid,bool)>=sqlx::query_as(
        "SELECT p.principal_id,p.principal_type='HUMAN' FROM domain_role_bindings b
         JOIN domains d ON d.domain_id=b.domain_id AND d.enabled
         JOIN principals p ON p.principal_id=b.principal_id AND p.enabled
         WHERE b.domain_id=$1 AND b.enabled AND b.role_key='DOMAIN_OWNER'
           AND NOT EXISTS (SELECT FROM workflow_identity_successor_lines x WHERE x.source_principal_id=p.principal_id)
         FOR SHARE OF b,d,p").bind(domain).fetch_all(&mut **tx).await?;
    let [(id, human)] = rows.as_slice() else {
        return Err(Problem::Invisible);
    };
    let fence = current_owner_fence(tx, domain)
        .await
        .map_err(|_| Problem::Unavailable)?;
    if fence.owner_principal_id != Some(*id) {
        return Err(Problem::Invisible);
    }
    Ok(Owner {
        id: *id,
        human: *human,
        epoch: fence.eligibility_epoch,
    })
}

async fn visible(
    tx: &mut Tx<'_>,
    caller: Caller,
    request: &Request,
    body: &Value,
    write: bool,
) -> Result<Owner> {
    let domain = request.domain(tx, body).await?;
    if write {
        publication::domain(tx, domain).await?;
    } else {
        publication::identity_snapshot(tx).await?;
        sqlx::query("SELECT pg_advisory_xact_lock_shared(51304,hashtext($1::uuid::text))")
            .bind(domain)
            .execute(&mut **tx)
            .await?;
    }
    let o = owner(tx, domain).await?;
    if o.id != caller.actor || o.human != caller.human {
        return Err(Problem::Invisible);
    }
    if matches!(request, Request::Rearm(_)) && !o.human {
        return Err(Problem::Forbidden);
    }
    Ok(o)
}

async fn read(tx: &mut Tx<'_>, id: Uuid) -> Result<Value> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
           'wakeId',w.wake_id,'upstreamInstanceId',w.upstream_instance_id,
           'upstreamTerminalEventId',w.upstream_terminal_event_id,'acceptanceId',w.acceptance_id,
           'subscriptionId',w.subscription_id,'subscriptionGeneration',w.subscription_generation,
           'mode',w.mode,'state',w.state,'generation',w.generation,'attemptCount',w.attempt_count,
           'createdInstanceId',w.created_instance_id,'reason',w.reason,
           'nextAttemptAt',CASE WHEN w.state='ARMED' AND w.mode='ACTIVE' THEN o.next_attempt_at END)
         FROM workflow_wake_ledger w JOIN workflow_outbox o USING(outbox_id) WHERE w.wake_id=$1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Problem::Invisible)
}

async fn decide(
    tx: &mut Tx<'_>,
    caller: Caller,
    request: &Request,
    body: &Value,
    key: Option<&str>,
) -> Result<Value> {
    if let Request::Read(id) = request {
        visible(tx, caller, request, body, false).await?;
        return read(tx, *id).await;
    }
    let key = key.filter(|k| !reserved(k)).ok_or(Problem::Malformed)?;
    let hash = digest::compute_json_digest(&json!({"command":request.name(),"actor":caller.actor,
            "target":request.id(),"request":body}))
    .map_err(|_| Problem::Malformed)?;
    // No row lock before the receipt. The FK requires a local actor.
    if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM principals WHERE principal_id=$1)")
        .bind(caller.actor)
        .fetch_one(&mut **tx)
        .await?
    {
        return Err(Problem::Invisible);
    }
    let receipt = receipts::acquire_receipt(tx, caller.actor, key, request.name(), &hash)
        .await
        .map_err(|_| Problem::Unavailable)?;
    let access = visible(tx, caller, request, body, true).await;
    let command = match receipt {
        AcquireReceipt::Owned(id) => id,
        AcquireReceipt::Replay {
            response_status,
            response_body,
            ..
        } => {
            access?;
            return match response_status {
                200 => Ok(response_body),
                400 => Err(Problem::Malformed),
                403 => Err(Problem::Forbidden),
                404 => Err(Problem::Invisible),
                409 => Err(Problem::Conflict),
                422 => Err(Problem::Invalid),
                _ => Err(Problem::Unavailable),
            };
        }
        _ => {
            access?;
            return Err(Problem::Conflict);
        }
    };
    let result = match access {
        Ok(o) => {
            let mut nested = tx.begin().await?;
            let res = subscriptions::apply(&mut nested, request, o, body.clone()).await;
            if res.is_ok() {
                nested.commit().await?;
            } else {
                nested.rollback().await?;
            }
            res
        }
        Err(e) => Err(e),
    };
    if let Err(Problem::Unavailable) = result {
        return result;
    }
    let (status, response) = match &result {
        Ok(value) => (200, value.clone()),
        Err(p) => (i32::from(p.code()), json!({"status":p.code()})),
    };
    receipts::complete_receipt(tx, command, status, &response)
        .await
        .map_err(|_| Problem::Unavailable)?;
    result
}

pub(crate) async fn execute(
    pool: &sqlx::PgPool,
    caller: Caller,
    request: Option<Request>,
    body: Option<Value>,
    key: Option<String>,
) -> Result<Value> {
    let mut tx = begin(pool).await?;
    let operation = request.as_ref().map_or_else(
        || "workflow_wake.invalid".to_owned(),
        |r| {
            r.id()
                .map_or_else(|| r.name().to_owned(), |id| format!("{}/{id}", r.name()))
        },
    );
    let answer = match (&request, &body) {
        _ if !caller.scoped || !caller.direct || !caller.writes => Err(Problem::Forbidden),
        (Some(r), Some(b)) => decide(&mut tx, caller, r, b, key.as_deref()).await,
        _ => Err(Problem::Malformed),
    };
    let tag = match answer {
        Ok(_) => "AUTHORIZED",
        Err(Problem::Invisible) => "INVISIBLE",
        Err(Problem::Forbidden) => "DENIED",
        Err(Problem::Malformed) => "INVALID_REQUEST",
        Err(Problem::Invalid) => "INVALID_SUBSCRIPTION",
        Err(Problem::Conflict) => "CONFLICT",
        Err(Problem::Unavailable) => return Err(Problem::Unavailable),
    };
    let receipt = record_read(&mut tx, caller.actor, operation.clone(), tag)
        .await
        .map_err(|_| Problem::Unavailable)?;
    tx.commit().await?;
    let mut release = pool.begin().await?;
    if answer.is_ok() {
        let r = request.as_ref().ok_or(Problem::Unavailable)?;
        let check = visible(
            &mut release,
            caller,
            r,
            body.as_ref().ok_or(Problem::Unavailable)?,
            false,
        )
        .await;
        if check.is_err() {
            record_read(&mut release, caller.actor, operation, "ACCESS_CHANGED")
                .await
                .map_err(|_| Problem::Unavailable)?;
            release.commit().await?;
            return Err(Problem::Unavailable);
        }
        if let Request::Read(id) = r {
            if answer.as_ref().ok() != Some(&read(&mut release, *id).await?) {
                return Err(Problem::Unavailable);
            }
        }
    }
    if !receipt.committed(&mut release).await? {
        return Err(Problem::Unavailable);
    }
    release.commit().await?;
    answer
}
