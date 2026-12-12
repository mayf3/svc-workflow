//! CTR-M504B-008..012. A local transaction never spans a host call. A
//! committed UNKNOWN, not an acknowledgement or an in-memory queue, conveys
//! the sole permission to attempt that specific conditional submission.
mod plan;
mod settle;

use super::{host, Ctx, ErrCode, Grant, Reply, Tx};
use host::{Adapter, Effect, HostError, Intent, Member, Target};
use plan::Plan;
use serde::Serialize;
use serde_json::{json, Value};
use uuid::Uuid;

fn digest<T: Serialize>(value: &T) -> Result<String, ErrCode> {
    jcs_canonicalize::sha256_jcs_hex(value).map_err(|_| ErrCode::Rejected)
}

#[derive(Clone, PartialEq)]
struct Leg {
    intent: Intent,
    phase: String,
    oid: Option<String>,
    proof: Option<String>,
}

async fn pair(tx: &mut Tx<'_>, plan: &Plan) -> Result<[Leg; 2], ErrCode> {
    let rows: Vec<(
        String,
        Uuid,
        Value,
        String,
        Option<String>,
        Option<String>,
        String,
    )> = sqlx::query_as(
        "SELECT i.slot,i.intent_id,i.target,i.phase,i.oid,i.proof::text,r.plan_digest::text
         FROM m5r_delivery_runs r JOIN m5r_delivery_intents i USING(plan_id)
         WHERE r.plan_id=$1 ORDER BY i.slot",
    )
    .bind(plan.plan_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut items = Vec::new();
    for (slot, intent_id, value, phase, oid, proof, plan_digest) in rows {
        let target: Target = serde_json::from_value(value).map_err(|_| ErrCode::Unavailable)?;
        if ["A", "B"].get(items.len()).copied() != Some(slot.as_str())
            || target.member != plan.members[items.len()]
        {
            return Err(ErrCode::Unavailable);
        }
        items.push(Leg {
            intent: Intent {
                intent_id,
                target,
                plan_digest,
            },
            phase,
            oid,
            proof,
        });
    }
    let legs: [Leg; 2] = items.try_into().map_err(|_| ErrCode::Missing)?;
    let computed = digest(&legs.each_ref().map(|leg| &leg.intent.target))?;
    if legs.iter().any(|leg| leg.intent.plan_digest != computed) {
        return Err(ErrCode::Unavailable);
    }
    Ok(legs)
}

async fn previous(ctx: &Ctx, tx: &mut Tx<'_>, id: Uuid) -> Result<Option<Option<Reply>>, ErrCode> {
    let row: Option<(String, Option<Uuid>, i32, Value)> = sqlx::query_as(
        "SELECT request_hash::text,ticket,status,body FROM m5r_requests WHERE actor=$1 AND key=$2",
    )
    .bind(ctx.actor)
    .bind(&ctx.key)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((hash, ticket, status, body)) = row else {
        return Ok(None);
    };
    if hash != ctx.hash {
        return Err(ErrCode::Conflict);
    }
    if matches!(status, 409 | 422) {
        return Ok(Some(Some(Reply::new(
            status as u16,
            "REJECTED",
            body["reason"].as_str().ok_or(ErrCode::Unavailable)?,
        ))));
    }
    if ticket != Some(id) {
        return Err(ErrCode::Conflict);
    }
    Ok(Some(None))
}

async fn record(
    ctx: &Ctx,
    tx: &mut Tx<'_>,
    g: &Grant,
    plan: Uuid,
    status: i32,
    decision: &str,
    reason: &str,
) -> Result<(), ErrCode> {
    let rows=sqlx::query(
        "INSERT INTO m5r_requests(actor,key,request_hash,domain_id,source_id,ticket,operation,status,body,original_grant,original_plan)
         VALUES ($1,$2,$3,$4,$5,$6,'closure',$7,$8,$9,$10) ON CONFLICT DO NOTHING",
    ).bind(ctx.actor).bind(&ctx.key).bind(&ctx.hash).bind(ctx.domain).bind(ctx.source_id)
        .bind((status==202).then_some(plan)).bind(status).bind(json!({"decision":decision,"reason":reason,
            "_kind":ctx.kind,"_version":ctx.version})).bind(g.id).bind(plan).execute(&mut **tx).await?;
    if rows.rows_affected() != 1 {
        return Err(ErrCode::Conflict);
    }
    Ok(())
}

// An authorized terminal rejection occupies its external key. It does
// not consume an intent slot or imply that a host effect was attempted.
async fn reject(
    ctx: &Ctx,
    mut tx: Tx<'_>,
    g: &Grant,
    plan: Uuid,
    status: u16,
    reason: &str,
) -> Result<Reply, ErrCode> {
    record(ctx, &mut tx, g, plan, i32::from(status), "REJECTED", reason).await?;
    ctx.commit(tx, g, reason).await?;
    Ok(Reply::new(status, "REJECTED", reason))
}

async fn prepare(
    ctx: &Ctx,
    tx: &mut Tx<'_>,
    g: &Grant,
    plan: &Plan,
    targets: [Target; 2],
) -> Result<(), ErrCode> {
    let hash = digest(&targets)?;
    let id = plan.plan_id;
    record(ctx, tx, g, id, 202, "PENDING", "VERIFY_EFFECTS").await?;
    let inserted=sqlx::query(
        "INSERT INTO m5r_delivery_runs(plan_id,actor,key,domain_id,root_id,kind,generation,workflow_id,plan_digest)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING",
    ).bind(id).bind(ctx.actor).bind(&ctx.key).bind(ctx.domain).bind(g.root)
     .bind(&plan.kind).bind(plan.generation).bind(plan.workflow_id).bind(&hash).execute(&mut **tx).await?;
    if inserted.rows_affected() != 1 {
        return Err(ErrCode::Conflict);
    }
    for (slot, t) in ["A", "B"].into_iter().zip(targets) {
        t.live().map_err(|_| ErrCode::Rejected)?;
        let count = sqlx::query(
            "INSERT INTO m5r_delivery_intents(plan_id,slot,repo_id,pr,intent_id,target)
             VALUES ($1,$2,$3,$4,gen_random_uuid(),$5) ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(slot)
        .bind(t.member.repo_id)
        .bind(t.member.pr)
        .bind(json!(t))
        .execute(&mut **tx)
        .await?
        .rows_affected();
        if count != 1 {
            return Err(ErrCode::Conflict);
        }
    }
    ctx.bump(tx, g).await?;
    Ok(())
}

async fn snapshots(adapter: &Adapter, p: &Plan) -> Result<[Target; 2], HostError> {
    Ok([
        adapter.snapshot(&p.members[0]).await?,
        adapter.snapshot(&p.members[1]).await?,
    ])
}

// Fail on occupied identities before touching a host. The unique indexes
// still decide races with a different domain or root during Snapshot.
async fn occupied(tx: &mut Tx<'_>, p: &Plan) -> Result<bool, ErrCode> {
    let [a, b] = &p.members;
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM m5r_tickets t JOIN m5r_delivery_plans p USING(domain_id,root_id)
             WHERE p.plan_id=$1 AND t.state='held')
         OR EXISTS(SELECT FROM m5r_delivery_runs r JOIN m5r_delivery_plans p ON p.plan_id=$1
            WHERE r.plan_id=p.plan_id OR (NOT r.released AND (r.workflow_id=p.workflow_id
              OR (r.domain_id,r.root_id,r.kind,r.generation)=(p.domain_id,p.root_id,p.kind,p.generation))))
         OR EXISTS(SELECT FROM m5r_delivery_intents WHERE NOT released
            AND ((pr=$2 AND (slot='A' OR repo_id=$3)) OR (pr=$4 AND (slot='B' OR repo_id=$5))))"
    ).bind(p.plan_id).bind(a.pr).bind(a.repo_id).bind(b.pr).bind(b.repo_id)
     .fetch_one(&mut **tx).await?)
}

pub(super) async fn run(
    ctx: &Ctx,
    id: Uuid,
    workflow_id: Uuid,
    state_version: i32,
) -> Result<Reply, ErrCode> {
    let adapter = Adapter::configured();
    let (mut tx, g) = ctx.begin().await?;
    let previous_record = previous(ctx, &mut tx, id).await?;
    if let Some(Some(reply)) = previous_record {
        ctx.commit(tx, &g, "DELIVERY_REPLAY").await?;
        return Ok(reply);
    }
    let plan = Plan::load(ctx, &mut tx, &g, id).await?;
    if previous_record.is_none()
        && (!plan.matches(ctx, workflow_id, state_version)
            || ctx.check(&g).is_err()
            || !plan.mode(&g)
            || plan.generation != g.generation
            || occupied(&mut tx, &plan).await?)
    {
        return reject(ctx, tx, &g, id, 409, "CONFLICT").await;
    }
    let adapter = match adapter {
        Ok(a) => a,
        Err(error) => {
            ctx.commit(tx, &g, error.code()).await?;
            return Ok(Reply::new(503, "REJECTED", error.code()));
        }
    };
    if previous_record.is_none() {
        if !plan.eligible(ctx, &mut tx, &g).await? {
            return reject(ctx, tx, &g, id, 422, "INVALID_DELIVERY_BINDING").await;
        }
        // Do not occupy either PR when the independent host has no
        // authority to check and execute the pair.
        let enabled:bool=sqlx::query_scalar(
            "SELECT count(*)=2 FROM m5r_host_principals h JOIN pg_roles u ON u.oid=h.role_id
             JOIN m5r_delivery_plans p USING(environment,domain_id)
             WHERE p.plan_id=$1 AND h.repo_id IN ($2,$3) AND NOT h.revoked
              AND u.rolcanlogin AND NOT u.rolsuper AND NOT u.rolcreaterole AND NOT u.rolbypassrls
              AND NOT has_schema_privilege(u.oid,'public','CREATE')
              AND has_function_privilege(u.oid,'public.m5r_host_enter(uuid,jsonb,text,text)','EXECUTE')"
        ).bind(id).bind(plan.members[0].repo_id).bind(plan.members[1].repo_id).fetch_one(&mut *tx).await?;
        if !enabled {
            ctx.commit(tx, &g, "DELIVERY_HOST_UNCONFIGURED").await?;
            return Ok(Reply::new(503, "REJECTED", "DELIVERY_HOST_UNCONFIGURED"));
        }
        tx.rollback().await?;
        let evidence = snapshots(&adapter, &plan).await;
        let (mut tx, mut g) = ctx.begin().await?;
        // Another caller can seal the key while both independent reads
        // are in flight. Never overwrite or resend its durable outcome.
        match previous(ctx, &mut tx, id).await? {
            Some(Some(reply)) => {
                ctx.commit(tx, &g, "DELIVERY_REPLAY").await?;
                return Ok(reply);
            }
            Some(None) => {
                tx.rollback().await?;
                return settle::check(ctx, &adapter, id, false, &[]).await;
            }
            None => (),
        }
        if ctx.check(&g).is_err()
            || Plan::load(ctx, &mut tx, &g, id).await? != plan
            || !plan.mode(&g)
            || !plan.eligible(ctx, &mut tx, &g).await?
        {
            return reject(ctx, tx, &g, id, 409, "CONFLICT").await;
        }
        match evidence {
            Ok(targets) => {
                let expires = plan.limit(&mut tx, &mut g).await?;
                if targets.iter().any(|t| t.expires_at > expires.timestamp()) {
                    return reject(ctx, tx, &g, id, 422, "DELIVERY_DEADLINE_EXCEEDED").await;
                }
                // Keep the authorization window distinct from the T window.
                // Persist terminal refusals under the original authorization
                // even when a member expires or loses its slot mid-prepare.
                let authorized_until = g.deadline;
                let mut nested = sqlx::Acquire::begin(&mut tx).await?;
                let outcome = async {
                    for t in &targets {
                        limit_target(&mut g, t)?;
                    }
                    prepare(ctx, &mut nested, &g, &plan, targets).await?;
                    if chrono::Utc::now() >= g.deadline {
                        return Err(ErrCode::Rejected);
                    }
                    Ok(())
                }
                .await;
                match outcome {
                    Ok(()) => nested.commit().await?,
                    Err(reason @ (ErrCode::Conflict | ErrCode::Rejected)) => {
                        nested.rollback().await?;
                        g.deadline = authorized_until;
                        let (status, code) = match reason {
                            ErrCode::Conflict => (409, "CONFLICT"),
                            _ => (422, "NOT_ADMITTED"),
                        };
                        return reject(ctx, tx, &g, id, status, code).await;
                    }
                    Err(error) => return Err(error),
                }
            }
            Err(e) if e.unavailable() => {
                ctx.commit(tx, &g, e.code()).await?;
                return Ok(Reply::new(503, "REJECTED", e.code()));
            }
            Err(e) => {
                return reject(ctx, tx, &g, id, 422, e.code()).await;
            }
        }
        ctx.commit(tx, &g, "PREPARED").await?;
    } else {
        tx.rollback().await?;
    }
    // Only this authenticated closure request can continue its own PREPARED
    // member. Result/reconciliation operations never enter this loop.
    let mut issues = Vec::new();
    let mut first_failure = None;
    for index in 0..2 {
        if let Some(intent) = claim(ctx, &adapter, &plan, index, &mut issues).await? {
            if let Err(error) = adapter.compare_and_merge(&intent).await {
                issues.push(error);
            }
        }
        if index == 0 {
            // ReadEffect is independent of any ACK. Persist A first, then
            // require another current proof before allowing the B commitment.
            let first = settle::check(ctx, &adapter, id, false, &issues).await?;
            if first.body["decision"] == "PREPARED" || first.body["decision"] == "GIT_MERGED" {
                return Ok(first);
            }
            first_failure = issues.last().copied();
            issues.clear();
        }
    }
    let reply = settle::check(ctx, &adapter, id, false, &issues).await?;
    if reply.status == 202 && reply.body["reason"] == "VERIFY_EFFECTS" {
        if let Some(error) = first_failure {
            return Ok(reply.field("reason", error.code()));
        }
    }
    Ok(reply)
}

fn limit_target(g: &mut Grant, t: &Target) -> Result<(), ErrCode> {
    let expiry = chrono::DateTime::from_timestamp(t.expires_at, 0).ok_or(ErrCode::Rejected)?;
    g.deadline = g.deadline.min(expiry);
    Ok(())
}

async fn claim(
    ctx: &Ctx,
    adapter: &Adapter,
    p: &Plan,
    index: usize,
    issues: &mut Vec<HostError>,
) -> Result<Option<Intent>, ErrCode> {
    let (mut tx, g) = ctx.begin().await?;
    let legs = pair(&mut tx, p).await?;
    if legs[index].phase != "PREPARED"
        || !p.mode(&g)
        || g.generation != p.generation
        || !p.eligible(ctx, &mut tx, &g).await?
    {
        tx.rollback().await?;
        return Ok(None);
    }
    tx.rollback().await?;
    if index == 0 {
        if legs[1].phase != "PREPARED" {
            return Ok(None);
        }
        for leg in &legs {
            if let Err(error) = adapter.preflight(&leg.intent.target).await {
                issues.push(error);
                return Ok(None);
            }
        }
    } else {
        let a = &legs[0];
        if !matches!(a.phase.as_str(), "CONFIRMED" | "UNKNOWN") {
            return Ok(None);
        }
        if let Err(error) = adapter.preflight(&legs[1].intent.target).await {
            issues.push(error);
            return Ok(None);
        }
        match adapter.read_effect(&a.intent).await {
            Ok(Effect::Queued) if a.phase == "UNKNOWN" => {} // adapter revalidated the full OPEN target
            Ok(Effect::Confirmed { oid })
                if a.phase == "CONFIRMED" && a.oid.as_ref() == Some(&oid) => {}
            Err(error) => {
                issues.push(error);
                return Ok(None);
            }
            _ => return Ok(None),
        }
    }
    let (mut tx, mut current) = ctx.begin().await?;
    if current.revision != g.revision
        || !p.mode(&current)
        || current.generation != p.generation
        || Plan::load(ctx, &mut tx, &current, p.plan_id).await? != *p
        || pair(&mut tx, p).await? != legs
        || !p.eligible(ctx, &mut tx, &current).await?
    {
        return Err(ErrCode::Conflict);
    }
    p.limit(&mut tx, &mut current).await?;
    for leg in &legs {
        if leg.phase != "CONFIRMED" {
            if let Err(error) = leg.intent.target.live() {
                issues.push(error);
                return Ok(None);
            }
            limit_target(&mut current, &leg.intent.target)?;
        }
    }
    let intent = legs[index].intent.clone();
    let changed=sqlx::query(
        "UPDATE m5r_delivery_intents SET phase='UNKNOWN',claim=gen_random_uuid()
         WHERE plan_id=$1 AND intent_id=$2 AND phase='PREPARED' AND claim IS NULL
         AND EXISTS (SELECT FROM m5r_delivery_runs WHERE plan_id=$1 AND actor=$3 AND key=$4 AND NOT released)",
    ).bind(p.plan_id).bind(intent.intent_id).bind(ctx.actor).bind(&ctx.key)
     .execute(&mut *tx).await?.rows_affected();
    if changed != 1 {
        return Err(ErrCode::Conflict);
    }
    ctx.bump(&mut tx, &current).await?;
    ctx.commit(tx, &current, "UNKNOWN").await?;
    Ok(Some(intent))
}

pub(super) async fn reconcile(ctx: &Ctx, plan_id: Uuid) -> Result<Reply, ErrCode> {
    let adapter = match Adapter::configured() {
        Ok(a) => a,
        Err(error) => {
            let (mut tx, g) = ctx.begin().await?;
            Plan::load(ctx, &mut tx, &g, plan_id).await?;
            ctx.commit(tx, &g, error.code()).await?;
            return Ok(Reply::new(503, "REJECTED", error.code()));
        }
    };
    settle::check(ctx, &adapter, plan_id, ctx.operation == "reconcile", &[]).await
}

// Recheck the local side inside the actual response publication transaction.
// No HTTP request or Git operation is allowed under this lock.
pub(super) async fn publish(
    ctx: &Ctx,
    tx: &mut Tx<'_>,
    g: &mut Grant,
    reply: &Reply,
) -> Result<(), ErrCode> {
    let id =
        serde_json::from_value(reply.body["ticket"].clone()).map_err(|_| ErrCode::Unavailable)?;
    let p = Plan::load(ctx, tx, g, id).await?;
    let matches: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM m5r_delivery_receipts WHERE plan_id=$1 AND receipt=$2)",
    )
    .bind(id)
    .bind(&reply.body["receipt"])
    .fetch_one(&mut **tx)
    .await?;
    if !matches || !p.eligible(ctx, tx, g).await? {
        return Err(ErrCode::Unavailable);
    }
    p.limit(tx, g).await?;
    Ok(())
}
