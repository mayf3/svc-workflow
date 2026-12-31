use super::*;
use access::Owner;
use serde::Deserialize;

#[derive(Default, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum Mode {
    #[default]
    Shadow,
    Active,
}
impl Mode {
    fn name(&self) -> &'static str {
        match self {
            Self::Shadow => "SHADOW",
            Self::Active => "ACTIVE",
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct New {
    domain_id: Uuid,
    source_definition_version_id: Uuid,
    target_definition_version_id: Uuid,
    payload_template: Value,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    mode: Mode,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Change {
    expected_generation: i64,
    enabled: bool,
    mode: Option<Mode>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Rearm {
    expected_generation: i64,
}

pub(super) async fn apply(tx: &mut Tx<'_>, req: &Request, o: Owner, body: Value) -> Result<Value> {
    // serde also accepts tuple structs and externally tagged unit variants.
    // Invalid representations must never opt a subscription into delivery.
    if !body.is_object()
        || body
            .get("mode")
            .is_some_and(|v| !matches!(v.as_str(), Some("ACTIVE" | "SHADOW")))
    {
        return Err(Problem::Malformed);
    }
    let bad = |_| Problem::Malformed;
    match req {
        Request::Create => create(tx, o, serde_json::from_value(body).map_err(bad)?).await,
        Request::Change(id) => change(tx, *id, o, serde_json::from_value(body).map_err(bad)?).await,
        Request::Rearm(id) => rearm(tx, *id, o, serde_json::from_value(body).map_err(bad)?).await,
        Request::Read(_) => Err(Problem::Malformed),
    }
}

async fn create(tx: &mut Tx<'_>, o: Owner, body: New) -> Result<Value> {
    let (src, dst) = graph::endpoints(
        tx,
        body.domain_id,
        body.source_definition_version_id,
        body.target_definition_version_id,
        &body.payload_template,
    )
    .await?;
    let s = Subscription {
        subscription_id: Uuid::new_v4(),
        domain_id: body.domain_id,
        source_definition_id: src.workflow_definition_id,
        target_definition_id: dst.workflow_definition_id,
        source_definition_version_id: src.definition_version_id,
        target_definition_version_id: dst.definition_version_id,
        source_digest: src.digest,
        target_digest: dst.digest,
        payload_template: body.payload_template,
        created_by_principal_id: o.id,
        eligibility_epoch: o.epoch,
        enabled: body.enabled,
        mode: body.mode.name().to_owned(),
        generation: 1,
    };
    graph::check(tx, &s).await?;
    let inserted=sqlx::query(
        "INSERT INTO workflow_subscriptions(subscription_id,domain_id,source_definition_id,
           target_definition_id,source_definition_version_id,target_definition_version_id,
           source_digest,target_digest,payload_template,created_by_principal_id,eligibility_epoch,enabled,mode)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
         ON CONFLICT(source_definition_id,target_definition_version_id) DO NOTHING")
        .bind(s.subscription_id).bind(s.domain_id).bind(s.source_definition_id).bind(s.target_definition_id)
        .bind(s.source_definition_version_id).bind(s.target_definition_version_id)
        .bind(&s.source_digest).bind(&s.target_digest).bind(&s.payload_template)
        .bind(o.id).bind(o.epoch).bind(s.enabled).bind(&s.mode)
        .execute(&mut **tx).await?.rows_affected();
    if inserted != 1 {
        return Err(Problem::Conflict);
    }
    Ok(s.response())
}

fn generation(g: i64) -> Result<()> {
    if (1..=9007199254740991).contains(&g) {
        Ok(())
    } else {
        Err(Problem::Malformed)
    }
}

pub(super) fn original(o: Owner, s: &Subscription) -> bool {
    o.id == s.created_by_principal_id && o.epoch == s.eligibility_epoch
}

async fn change(tx: &mut Tx<'_>, id: Uuid, o: Owner, body: Change) -> Result<Value> {
    generation(body.expected_generation)?;
    let mut s = Subscription::lock(tx, id).await?;
    let mode = body.mode.map_or(s.mode.as_str(), |m| m.name()).to_owned();
    if body.expected_generation != s.generation
        || (s.enabled && mode != s.mode)
        || (s.enabled == body.enabled && mode == s.mode)
    {
        return Err(Problem::Conflict);
    }
    if body.enabled || mode != s.mode {
        if !original(o, &s) {
            return Err(Problem::Forbidden);
        }
        graph::recheck(tx, &s).await?;
        graph::check(tx, &s).await?;
    }
    if s.enabled {
        let counts:(i64,i64)=sqlx::query_as(
            "WITH stopped AS (
               UPDATE workflow_wake_ledger SET state='RETIRED',reason='DISABLED',updated_at=clock_timestamp()
               WHERE subscription_id=$1 AND subscription_generation=$2 AND state IN ('ARMED','ESCALATED')
                 AND created_instance_id IS NULL RETURNING outbox_id
             ), settled AS (
               UPDATE workflow_outbox o SET delivered_at=clock_timestamp(),dead_lettered_at=NULL,
                 last_error='DISABLED' FROM stopped t
               WHERE o.outbox_id=t.outbox_id AND o.outbox_kind='CROSS_WORKFLOW_WAKE'
                 AND o.delivered_at IS NULL RETURNING o.outbox_id)
             SELECT (SELECT count(*) FROM stopped),(SELECT count(*) FROM settled)")
            .bind(id).bind(s.generation).fetch_one(&mut **tx).await?;
        if counts.0 != counts.1 {
            return Err(Problem::Unavailable);
        }
    }
    s.generation = sqlx::query_scalar(
        "UPDATE workflow_subscriptions SET generation=generation+1,enabled=$2,mode=$3
         WHERE subscription_id=$1 AND generation=$4 RETURNING generation",
    )
    .bind(id)
    .bind(body.enabled)
    .bind(&mode)
    .bind(s.generation)
    .fetch_one(&mut **tx)
    .await?;
    s.mode = mode;
    s.enabled = body.enabled;
    Ok(s.response())
}

async fn rearm(tx: &mut Tx<'_>, id: Uuid, o: Owner, body: Rearm) -> Result<Value> {
    generation(body.expected_generation)?;
    if !o.human {
        return Err(Problem::Forbidden);
    }
    let (subscription,generation,output):(Uuid,i64,Uuid)=sqlx::query_as(
        "SELECT w.subscription_id,w.subscription_generation,w.outbox_id
         FROM workflow_wake_ledger w JOIN workflow_outbox b USING(outbox_id)
         WHERE w.wake_id=$1 AND w.mode='ACTIVE' AND w.generation=$2 AND w.state='ESCALATED'
           AND w.created_instance_id IS NULL AND w.creation_command_id IS NULL
           AND b.dead_lettered_at IS NOT NULL AND b.delivered_at IS NULL
           AND NOT EXISTS (SELECT FROM workflow_command_receipts r
             WHERE r.principal_id=$3 AND r.idempotency_key='wake:'||w.wake_id::text||':g'||w.generation::text)
         FOR UPDATE OF w,b").bind(id).bind(body.expected_generation).bind(o.id)
        .fetch_optional(&mut **tx).await?.ok_or(Problem::Conflict)?;
    let s = Subscription::lock(tx, subscription).await?;
    if !original(o, &s) || !s.enabled || s.mode != "ACTIVE" || s.generation != generation {
        return Err(Problem::Conflict);
    }
    graph::recheck(tx, &s).await?;
    let next: i64 = sqlx::query_scalar(
        "UPDATE workflow_wake_ledger SET generation=generation+1,attempt_count=0,
          state='ARMED',reason=NULL,updated_at=clock_timestamp()
         WHERE wake_id=$1 AND state='ESCALATED' AND generation=$2 RETURNING generation",
    )
    .bind(id)
    .bind(body.expected_generation)
    .fetch_one(&mut **tx)
    .await?;
    let ready=sqlx::query(
        "UPDATE workflow_outbox SET attempt_count=0,last_error=NULL,dead_lettered_at=NULL,next_attempt_at=clock_timestamp()
         WHERE outbox_id=$1 AND delivered_at IS NULL AND dead_lettered_at IS NOT NULL AND outbox_kind='CROSS_WORKFLOW_WAKE'")
        .bind(output).execute(&mut **tx).await?;
    if ready.rows_affected() != 1 {
        return Err(Problem::Unavailable);
    }
    Ok(json!({"wakeId":id,"generation":next,"state":"ARMED"}))
}
