use super::*;
pub(super) async fn apply(
    ctx: &Ctx,
    q: &Request,
    ticket: Uuid,
    plan: Plan,
    admission: AdmissionGate<'_>,
) -> Result<Reply, ErrCode> {
    let mut tx = ctx.pool.begin().await?;
    publication::identity_snapshot(&mut tx).await?;
    let hashes = plan.hashes()?;
    let owned = plan.acquire(&mut tx).await?;
    let mut g = ctx.lock(&mut tx).await?;
    if g.generation != ctx.generation
        || g.revision != ctx.revision + 1
        || g.mode != g.writer
        || g.mode_epoch != ctx.mode_epoch
        || g.spent >= g.budget
        || active(ctx, &mut tx, &g).await?.map(|i| i.0) != q.predecessor
    {
        return Err(ErrCode::Conflict);
    }
    let binding=sqlx::query_scalar::<_,Uuid>("SELECT ticket FROM m5r_tickets WHERE ticket=$1 AND state='held' AND revision=$2
    AND domain_id=$3 AND root_id=$4 AND kind=$5 AND generation=$6 AND authority_epoch=$7 AND eligibility_epoch=$8
    AND mode_epoch=$9 AND create_hash=$10 AND cancel_hash IS NOT DISTINCT FROM $11 AND actor=$12 AND key=$13
    AND request_hash=$14 AND order_id=$15 AND source_id=$16 AND version_id=$17 FOR UPDATE")
    .bind(ticket).bind(g.revision).bind(ctx.domain).bind(g.root).bind(&ctx.kind).bind(g.generation+1)
    .bind(g.epoch).bind(g.eligibility).bind(g.mode_epoch).bind(&hashes.0).bind(&hashes.1).bind(ctx.actor)
    .bind(&ctx.key).bind(&ctx.hash).bind(q.order_id).bind(ctx.source_id).bind(ctx.version).fetch_optional(&mut *tx).await?;
    if binding != Some(ticket)
        || order::resolve(ctx, &mut tx, &g, q, ticket)
            .await?
            .hashes()?
            != hashes
    {
        return Err(ErrCode::Conflict);
    }
    order::stopped(ctx, &mut tx, &mut g, q.predecessor).await?;
    let create = owned.create_command_id();
    let cancel = owned.cancel_command_id();
    sqlx::query("INSERT INTO m5r_permits(ticket,command_id) VALUES($1,$2)")
        .bind(ticket)
        .bind(create)
        .execute(&mut *tx)
        .await?;
    let applied = owned.apply(&mut tx, admission).await?;
    if create != applied.create_command_id || cancel != applied.cancel_command_id {
        return Err(ErrCode::Unavailable);
    }
    sqlx::query("INSERT INTO m5r_generations(domain_id,root_id,kind,generation,instance_id,version_id,active,ticket,create_command,cancel_command)
     VALUES($1,$2,$3,$4,$5,$6,true,$7,$8,$9)")
   .bind(ctx.domain).bind(g.root).bind(&ctx.kind).bind(g.generation+1).bind(applied.instance_id)
   .bind(ctx.version).bind(ticket).bind(create).bind(cancel).execute(&mut *tx).await?;
    let reply = Reply::new(200, "CREATED", "CONFIRMED")
        .field("instance_id", applied.instance_id)
        .field("visit_id", applied.visit_id)
        .field("generation", g.generation + 1)
        .field("created_delta", 1)
        .field("ticket", ticket);
    settle(&mut tx, ctx, &g, ticket, true, &reply).await?;
    ctx.audit(&mut tx, &g, "CONFIRMED").await?;
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut *tx)
        .await?;
    admission
        .check_commit_budget()
        .map_err(|_| ErrCode::Unavailable)?;
    let budget = std::time::Duration::from_millis(admission.remaining_budget_ms());
    tokio::time::timeout(budget, tx.commit())
        .await
        .map_err(|_| ErrCode::Unknown)?
        .map_err(|_| ErrCode::Unknown)?;
    Ok(reply)
}

async fn settle(
    tx: &mut Tx<'_>,
    ctx: &Ctx,
    g: &Grant,
    id: Uuid,
    created: bool,
    reply: &Reply,
) -> Result<(), ErrCode> {
    let (actor, key): (Uuid, String) = sqlx::query_as(
        "UPDATE m5r_tickets SET state=$2 WHERE ticket=$1 AND state='held' RETURNING actor,key",
    )
    .bind(id)
    .bind(if created { "confirmed" } else { "fenced" })
    .fetch_one(&mut **tx)
    .await?;
    let r=sqlx::query("UPDATE m5r_requests SET status=$4,body=$5 WHERE actor=$1 AND key=$2 AND ticket=$3 AND status=202")
    .bind(actor).bind(key).bind(id).bind(i32::from(reply.status)).bind(&reply.body).execute(&mut **tx).await?;
    if r.rows_affected() != 1 {
        return Err(ErrCode::Unavailable);
    }
    let r=sqlx::query("UPDATE m5r_roots SET revision=revision+1,spent=spent+$4 WHERE domain_id=$1 AND root_id=$2 AND revision=$3")
    .bind(ctx.domain).bind(g.root).bind(g.revision).bind(i64::from(created)).execute(&mut **tx).await?;
    if r.rows_affected() != 1 {
        return Err(ErrCode::Conflict);
    }
    Ok(())
}

// All possible creations must hold this same domain and ticket and
// atomically commit the permit, generation, receipts and settlement.
pub(super) async fn fence(
    ctx: &Ctx,
    mut tx: Tx<'_>,
    g: &Grant,
    id: Uuid,
    error: ErrCode,
) -> Result<Reply, ErrCode> {
    let row = sqlx::query(
        "SELECT state,actor,create_key,cancel_key FROM m5r_tickets WHERE ticket=$1 AND domain_id=$2
        AND root_id=$3 AND source_id=$4 AND kind=$5 AND version_id=$6 FOR UPDATE",
    )
    .bind(id)
    .bind(ctx.domain)
    .bind(g.root)
    .bind(ctx.source_id)
    .bind(&ctx.kind)
    .bind(ctx.version)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ErrCode::Missing)?;
    let status: String = row.try_get("state")?;
    if status != "held" {
        return Ok(Reply::new(
            200,
            if status == "confirmed" {
                "CONFIRMED"
            } else {
                "FENCED_ABSENT"
            },
            "SETTLED",
        )
        .field("ticket", id)
        .field("created_delta", 0));
    }
    let safe:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT FROM m5r_permits WHERE ticket=$1)
      AND NOT EXISTS(SELECT FROM m5r_generations WHERE ticket=$1)
      AND NOT EXISTS(SELECT FROM workflow_command_receipts WHERE principal_id=$2 AND idempotency_key IN ($3,$4))")
    .bind(id).bind(row.try_get::<Uuid,_>("actor")?).bind(row.try_get::<String,_>("create_key")?)
    .bind(row.try_get::<Option<String>,_>("cancel_key")?).fetch_one(&mut *tx).await?;
    if !safe {
        return Ok(Reply::new(202, "OUTCOME_UNKNOWN", "RECEIPT_CONFLICT").field("ticket", id));
    }
    let rejected = error.reply().field("ticket", id).field("created_delta", 0);
    settle(&mut tx, ctx, g, id, false, &rejected).await?;
    ctx.commit(tx, g, "FENCED_ABSENT").await?;
    if ctx.operation == "reconcile" {
        Ok(Reply::new(200, "FENCED_ABSENT", "SETTLED").field("ticket", id))
    } else {
        Ok(rejected)
    }
}
