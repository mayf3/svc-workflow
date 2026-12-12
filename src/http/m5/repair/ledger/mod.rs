use super::*;
use crate::store::postgres::{publication, workflow_instance_repository::native_repair};
use native_repair::{Error, Plan};
mod commit;
mod order;

impl From<Error> for ErrCode {
    fn from(e: Error) -> Self {
        match e {
            Error::Rejected => Self::Rejected,
            Error::Forbidden => Self::Forbidden,
            Error::Unavailable => Self::Unavailable,
            Error::Processing | Error::Conflict | Error::Replay => Self::Conflict,
        }
    }
}
async fn prior(ctx: &Ctx, tx: &mut Tx<'_>) -> Result<Option<Reply>, ErrCode> {
    let Some(row) = sqlx::query("SELECT * FROM m5r_requests WHERE actor=$1 AND key=$2")
        .bind(ctx.actor)
        .bind(&ctx.key)
        .fetch_optional(&mut **tx)
        .await?
    else {
        return Ok(None);
    };
    if row.try_get::<Uuid, _>("domain_id")? != ctx.domain
        || row.try_get::<Uuid, _>("source_id")? != ctx.source_id
        || (ctx.operation != "result" && row.try_get::<String, _>("request_hash")? != ctx.hash)
    {
        return Err(ErrCode::Conflict);
    }
    let mut body: Value = row.try_get("body")?;
    let m = body.as_object_mut().ok_or(ErrCode::Unavailable)?;
    m.remove("_kind");
    m.remove("_version");
    m.insert("replayed".into(), json!(true));
    m.insert("created_delta".into(), json!(0));
    Ok(Some(Reply {
        status: row.try_get::<i32, _>("status")? as u16,
        body,
    }))
}
async fn record(
    ctx: &Ctx,
    tx: &mut Tx<'_>,
    g: &Grant,
    ticket: Option<Uuid>,
    reply: &Reply,
) -> Result<(), ErrCode> {
    let mut body = reply.body.clone();
    body["_kind"] = json!(ctx.kind);
    body["_version"] = json!(ctx.version);
    sqlx::query("INSERT INTO m5r_requests(actor,key,request_hash,domain_id,source_id,ticket,operation,status,body,original_grant)
      VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)")
   .bind(ctx.actor).bind(&ctx.key).bind(&ctx.hash).bind(ctx.domain).bind(ctx.source_id).bind(ticket)
   .bind(&ctx.operation).bind(i32::from(reply.status)).bind(body).bind(g.id).execute(&mut **tx).await?;
    Ok(())
}

pub(super) async fn active(
    ctx: &Ctx,
    tx: &mut Tx<'_>,
    g: &Grant,
) -> Result<Option<(Uuid, bool)>, ErrCode> {
    let all=sqlx::query("SELECT h.instance_id,h.generation,h.active,
    l.active AS live,l.version_id=h.version_id AS bound,v.major
    FROM m5r_generations h LEFT JOIN m5r_liveness l USING(instance_id,domain_id)
    LEFT JOIN m5r_current_versions v ON (v.domain_id,v.kind,v.version_id)=(h.domain_id,h.kind,h.version_id)
    WHERE h.domain_id=$1 AND h.root_id=$2 AND h.kind=$3 ORDER BY h.generation")
   .bind(ctx.domain).bind(g.root).bind(&ctx.kind).fetch_all(&mut **tx).await?;
    let mut selected = None;
    for (i, row) in all.iter().enumerate() {
        let yes = row.try_get::<bool, _>("active")?;
        let generation = row.try_get::<i64, _>("generation")?;
        if row.try_get::<Option<bool>, _>("live")? != Some(yes)
            || row.try_get::<Option<bool>, _>("bound")? != Some(true)
            || generation != i as i64 + 1
            || yes && generation != g.generation
        {
            return Err(ErrCode::Conflict);
        }
        if yes {
            let id = row.try_get("instance_id")?;
            ctx.visible(tx, id).await?;
            let major = row
                .try_get::<Option<i64>, _>("major")?
                .ok_or(ErrCode::Conflict)?;
            selected = Some((id, major == g.major));
        }
    }
    Ok(selected)
}
fn reuse(id: Uuid, compatible: bool, g: &Grant) -> Reply {
    if compatible {
        Reply::new(200, "REUSED", "COMPATIBLE")
            .field("instance_id", id)
            .field("generation", g.generation)
            .field("created_delta", 0)
    } else {
        Reply::new(409, "NEEDS_RECONCILIATION", "INCOMPATIBLE").field("created_delta", 0)
    }
}

pub(super) async fn run(
    ctx: &Ctx,
    q: &Request,
    admission: AdmissionGate<'_>,
) -> Result<Reply, ErrCode> {
    let (mut tx, mut g) = ctx.begin().await?;
    if ctx.operation == "reconcile" {
        return commit::fence(
            ctx,
            tx,
            &g,
            q.ticket.ok_or(ErrCode::Bad)?,
            ErrCode::Rejected,
        )
        .await;
    }
    if !ctx.key.is_empty() {
        if let Some(reply) = prior(ctx, &mut tx).await? {
            return Ok(reply);
        }
        if ctx.operation == "result" {
            return Err(ErrCode::Missing);
        }
    }
    let ticket = Uuid::new_v4();
    let next = prepare(ctx, &mut tx, &mut g, q, ticket).await;
    let plan = match next {
        Ok(Ok(p)) => p,
        result => {
            let response = match result {
                Ok(Err(reply)) => reply,
                Err(e @ (ErrCode::Conflict | ErrCode::Rejected)) => e.reply(),
                Err(e) => return Err(e),
                _ => unreachable!(),
            };
            record(ctx, &mut tx, &g, None, &response).await?;
            ctx.commit(tx, &g, "DECIDED").await?;
            return Ok(response);
        }
    };
    let pending = Reply::new(202, "OUTCOME_UNKNOWN", "RESERVED").field("ticket", ticket);
    record(ctx, &mut tx, &g, Some(ticket), &pending).await?;
    let (ch, ph) = plan.hashes()?;
    let revision = ctx.bump(&mut tx, &g).await?;
    sqlx::query("INSERT INTO m5r_tickets(ticket,domain_id,root_id,source_id,kind,generation,revision,mode_epoch,authority_epoch,
    eligibility_epoch,actor,key,request_hash,order_id,version_id,reference,create_key,cancel_key,create_hash,cancel_hash)
    VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)")
    .bind(ticket).bind(ctx.domain).bind(g.root).bind(ctx.source_id).bind(&ctx.kind).bind(g.generation+1)
    .bind(revision).bind(g.mode_epoch).bind(g.epoch).bind(g.eligibility).bind(ctx.actor).bind(&ctx.key).bind(&ctx.hash)
    .bind(q.order_id).bind(ctx.version).bind(&plan.create.external_reference).bind(&plan.create.idempotency_key)
    .bind(plan.cancel.as_ref().map(|c|&c.key)).bind(ch).bind(ph).execute(&mut *tx).await?;
    ctx.commit(tx, &g, "RESERVED").await?;
    match commit::apply(ctx, q, ticket, plan, admission).await {
        Ok(reply) => Ok(reply),
        Err(e @ (ErrCode::Rejected | ErrCode::Forbidden | ErrCode::Conflict)) => {
            let (tx, guard) = ctx.begin().await?;
            commit::fence(ctx, tx, &guard, ticket, e).await
        }
        Err(_) => Ok(pending),
    }
}

async fn prepare(
    ctx: &Ctx,
    tx: &mut Tx<'_>,
    g: &mut Grant,
    q: &Request,
    ticket: Uuid,
) -> Result<Result<Plan, Reply>, ErrCode> {
    ctx.check(g)?;
    let plan = order::resolve(ctx, tx, g, q, ticket).await?;
    let live = active(ctx, tx, g).await?;
    if q.predecessor.is_none() {
        if let Some((id, same)) = live {
            return Ok(Err(reuse(id, same, g)));
        }
    } else if live.map(|p| p.0) != q.predecessor {
        return Err(ErrCode::Conflict);
    }
    if g.spent >= g.budget {
        return Ok(Err(Reply::new(422, "REJECTED", "BUDGET_EXHAUSTED")));
    }
    if sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM m5r_tickets WHERE domain_id=$1 AND root_id=$2 AND state='held')",
    )
    .bind(ctx.domain)
    .bind(g.root)
    .fetch_one(&mut **tx)
    .await?
    {
        return Err(ErrCode::Conflict);
    }
    order::stopped(ctx, tx, g, q.predecessor).await?;
    Ok(Ok(plan))
}

// The decision, audit, grant deadline and release epoch share this transaction.
pub(super) async fn read(ctx: &Ctx, tx: &mut Tx<'_>, g: &Grant) -> Result<Reply, ErrCode> {
    if ctx.operation == "coordinates" {
        return Ok(Reply::new(200, "COORDINATES", "CURRENT")
            .field("generation_high_water", g.generation)
            .field("root_revision", g.revision)
            .field("mode_epoch", g.mode_epoch)
            .field("source_revision", g.source_revision));
    }
    if ctx.operation == "lookup" {
        if ctx.generation != g.generation {
            return Err(ErrCode::Conflict);
        }
        return Ok(match active(ctx, tx, g).await? {
            Some((id, compatible)) => reuse(id, compatible, &g),
            None => Reply::new(200, "ABSENT", "NO_ACTIVE"),
        });
    }

    Err(ErrCode::Bad)
}
