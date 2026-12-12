//! M5RepairV1. No remote call is made while holding the publication gate.
mod authority;
mod delivery;
mod host;
mod ledger;
#[path = "wire.rs"]
mod protocol;
use super::*;
use crate::store::postgres::admission_gate::AdmissionGate;
use protocol::{Call as Request, ErrCode, Reply};
use serde::Serialize;
use serde_json::Value;
use sqlx::Row;

struct Ctx {
    pool: PgPool,
    actor: Uuid,
    domain: Uuid,
    request_id: Uuid,
    source_id: Uuid,
    kind: String,
    version: Uuid,
    operation: String,
    key: String,
    hash: String,
    generation: i64,
    revision: i64,
    mode_epoch: i64,
    channel: String,
    service: String,
    deadline: DateTime<Utc>,
    ticket: Option<Uuid>,
}
struct Grant {
    id: Uuid,
    root: Uuid,
    revision: i64,
    generation: i64,
    mode_epoch: i64,
    mode: String,
    writer: String,
    policy_revision: i64,
    epoch: i64,
    eligibility: i64,
    source_revision: i64,
    deadline: DateTime<Utc>,
    major: i64,
    owner: bool,
    spent: i64,
    budget: i64,
}

pub(super) async fn endpoint(
    State(state): State<AppState>,
    principal: Result<AuthenticatedPrincipal, ApiError>,
    peer: Option<Extension<Peer>>,
    headers: HeaderMap,
    uri: Uri,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let p = match principal {
        Ok(p) => p,
        Err(e) => return no_store(e.into_response()),
    };
    let actor = p.principal_id.into_uuid();
    let mut audit = (Uuid::new_v4(), None, "invalid".to_owned());
    let outcome = async {
        let bytes = body.map_err(|_| ErrCode::Bad)?;
        if uri.query().is_some()
            || bytes.len() > 32768
            || wire::one(&headers, "content-type").ok() != Some("application/json")
        {
            return Err(ErrCode::Bad);
        }
        // Correlate malformed requests if the transport ID itself is unambiguous.
        #[derive(Deserialize)]
        struct Correlation {
            request_id: Uuid,
        }
        if let Ok(c) = serde_json::from_slice::<Correlation>(&bytes) {
            if !c.request_id.is_nil() {
                audit.0 = c.request_id;
            }
        }
        let (q, hash) = Request::parse(&bytes)?;
        audit = (q.request_id, Some(q.domain_id), q.operation.clone());
        let Extension(peer) = peer.ok_or(ErrCode::Forbidden)?;
        let auth = &p.auth_context;
        if peer.domain() != q.domain_id
            || !p.has_scope("workflow.read")
            || auth.token_use != "access"
            || auth.subject != p.principal_id
            || auth.delegating_principal_id.is_some()
            || matches!(
                q.operation.as_str(),
                "admit" | "succeed" | "closure" | "reconcile"
            ) && (!p.has_scope("workflow.execute") || !state.auth_v1_canary_config.write_enabled)
        {
            return Err(ErrCode::Forbidden);
        }
        let mut ctx = Ctx {
            pool: state.pool.clone(),
            actor,
            domain: q.domain_id,
            request_id: q.request_id,
            source_id: q.source_id,
            kind: q.kind.clone().unwrap_or_default(),
            version: q.target_version.unwrap_or_default(),
            operation: q.operation.clone(),
            key: q.idempotency_key.clone().unwrap_or_default(),
            hash,
            generation: q.expected_generation.unwrap_or(-1),
            revision: q.expected_revision.unwrap_or(-1),
            mode_epoch: q.expected_mode_epoch.unwrap_or(-1),
            channel: peer.fingerprint().into(),
            service: auth.client_id.clone().ok_or(ErrCode::Forbidden)?,
            deadline: peer
                .credential_not_after()
                .min(token_deadline(&headers).map_err(|_| ErrCode::Forbidden)?),
            ticket: q.ticket,
        };
        ctx.locate().await?;
        if matches!(ctx.operation.as_str(), "coordinates" | "lookup") {
            let (mut tx, g) = ctx.begin().await?;
            let reply = ledger::read(&ctx, &mut tx, &g).await?;
            return ctx.release(tx, g, reply).await;
        }
        let result = async {
            match q.operation.as_str() {
                "closure" => {
                    delivery::run(
                        &ctx,
                        q.plan_id.ok_or(ErrCode::Bad)?,
                        q.workflow_id.ok_or(ErrCode::Bad)?,
                        q.state_version.ok_or(ErrCode::Bad)?,
                    )
                    .await
                }
                "reconcile" | "result" if ctx.delivery().await? => {
                    // A delivery observation can also durably settle an intent.
                    if !p.has_scope("workflow.execute")
                        || !state.auth_v1_canary_config.write_enabled
                    {
                        return Err(ErrCode::Forbidden);
                    }
                    delivery::reconcile(&ctx, ctx.ticket.ok_or(ErrCode::Missing)?).await
                }
                _ => {
                    ledger::run(
                        &ctx,
                        &q,
                        AdmissionGate::new(state.admission_client.as_ref()),
                    )
                    .await
                }
            }
        }
        .await;
        let reply = match result {
            Err(ErrCode::Unknown) => ErrCode::Unknown.reply(),
            other => other?,
        };
        ctx.publish(reply).await
    }
    .await;
    match outcome {
        Ok(v) => v,
        Err(e) => {
            let mut reply = e.reply();
            let saved=sqlx::query("INSERT INTO m5r_audits(request_id,actor,domain_id,operation,decision) VALUES($1,$2,$3,$4,$5)")
                .bind(audit.0).bind(actor).bind(audit.1).bind(audit.2).bind(reply.body["reason"].as_str()).execute(&state.pool).await;
            if saved.is_err() {
                reply = ErrCode::Unavailable.reply()
            }
            reply.field("request_id", audit.0).response()
        }
    }
}

impl Ctx {
    // Hints for selecting a grant only. Independently verify these bindings
    // inside every decisive transaction before disclosure or any change.
    async fn locate(&mut self) -> Result<(), ErrCode> {
        if self.operation == "result" {
            let r=sqlx::query("SELECT ticket,body FROM m5r_requests WHERE actor=$1 AND key=$2 AND domain_id=$3 AND source_id=$4")
             .bind(self.actor).bind(&self.key).bind(self.domain).bind(self.source_id).fetch_optional(&self.pool).await?.ok_or(ErrCode::Missing)?;
            self.ticket = r.try_get("ticket")?;
            if self.ticket.is_none() {
                let b: Value = r.try_get("body")?;
                self.kind = b["_kind"].as_str().ok_or(ErrCode::Missing)?.to_owned();
                self.version = b["_version"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or(ErrCode::Missing)?;
            }
        }
        if let Some(id) = self.ticket {
            let rows:Vec<(String,Uuid)>=sqlx::query_as("SELECT kind,version_id FROM m5r_tickets
                WHERE ticket=$1 AND domain_id=$2 AND source_id=$3 UNION ALL SELECT kind,repair_version FROM m5r_delivery_plans
                WHERE plan_id=$1 AND domain_id=$2 AND source_id=$3")
                .bind(id).bind(self.domain).bind(self.source_id).fetch_all(&self.pool).await?;
            if rows.len() != 1 {
                return Err(ErrCode::Missing);
            }
            (self.kind, self.version) = rows[0].clone();
        }
        Ok(())
    }
    async fn delivery(&self) -> Result<bool, ErrCode> {
        Ok(sqlx::query_scalar("SELECT EXISTS(SELECT FROM m5r_delivery_plans WHERE plan_id=$1 AND domain_id=$2 AND source_id=$3)")
         .bind(self.ticket).bind(self.domain).bind(self.source_id).fetch_one(&self.pool).await?)
    }
    async fn publish(&self, reply: Reply) -> Result<Response, ErrCode> {
        let (mut tx, mut g) = self.begin().await?;
        // A replacement grant never inherits the previous grant's results.
        // Separately authorized settlement uses a ticket and returns no payload.
        if matches!(self.operation.as_str(), "result" | "admit" | "succeed") {
            let expiry:Option<DateTime<Utc>>=sqlx::query_scalar(
                "SELECT a.expires_at FROM m5r_requests r
                 JOIN m5r_grants a ON a.grant_id=r.original_grant
                 JOIN m5r_grants b ON b.grant_id=$3
                 JOIN principals p ON p.principal_id=a.approved_by AND p.enabled
                 WHERE r.actor=$1 AND r.key=$2 AND a.actor=b.actor AND a.channel=b.channel
                  AND a.service_id=b.service_id AND a.cohort=b.cohort AND a.operation=r.operation
                  AND a.domain_id=b.domain_id AND a.source_id=b.source_id AND a.kind=b.kind AND a.version_id=b.version_id
                  AND a.policy_revision=b.policy_revision AND a.eligibility_epoch=b.eligibility_epoch
                  AND NOT a.revoked AND a.valid_from<=clock_timestamp() AND a.expires_at>clock_timestamp()
                  AND EXISTS (SELECT FROM domain_role_bindings d WHERE d.principal_id=p.principal_id
                    AND d.domain_id=a.domain_id AND d.enabled AND d.role_key IN ('DOMAIN_MEMBER','DOMAIN_OWNER'))")
                .bind(self.actor).bind(&self.key).bind(g.id).fetch_optional(&mut *tx).await?;
            if let Some(limit)=expiry {g.deadline=g.deadline.min(limit)}
            else if !(reply.body["decision"]=="OUTCOME_UNKNOWN" && reply.body["reason"]=="READ_ORIGINAL_KEY" && reply.body.get("ticket").is_none()) && !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM m5r_requests WHERE actor=$1 AND key=$2 AND operation='closure')").bind(self.actor).bind(&self.key).fetch_one(&mut *tx).await? {
                return Err(ErrCode::Forbidden)
            }
        }
        if reply.body["decision"] == "GIT_MERGED" {
            delivery::publish(self, &mut tx, &mut g, &reply).await?;
        }
        if let Some(id) = reply.body["instance_id"].as_str() {
            let id = id.parse().map_err(|_| ErrCode::Unavailable)?;
            if reply.body["decision"] == "REUSED" && reply.body["replayed"] != true {
                if reply.body["generation"] != g.generation
                    || ledger::active(self, &mut tx, &g).await? != Some((id, true))
                {
                    return Err(ErrCode::Conflict);
                }
            } else {
                self.visible(&mut tx, id).await?;
            }
        }
        self.release(tx, g, reply).await
    }
    async fn release(
        &self,
        mut tx: Tx<'static>,
        g: Grant,
        reply: Reply,
    ) -> Result<Response, ErrCode> {
        let epoch: i64 =
            sqlx::query_scalar("SELECT authority_epoch FROM workflow_m5_epochs WHERE domain_id=$1")
                .bind(self.domain)
                .fetch_one(&mut *tx)
                .await?;
        let release = Release::new(Utc::now()..g.deadline, epoch);
        self.commit(
            tx,
            &g,
            reply.body["decision"]
                .as_str()
                .ok_or(ErrCode::Unavailable)?,
        )
        .await
        .map_err(|_| ErrCode::Unavailable)?;
        let mut response = reply.field("request_id", self.request_id).response();
        response.extensions_mut().insert(release);
        Ok(response)
    }
}
