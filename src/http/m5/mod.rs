//! Opt-in M5 control-plane reads. A Peer is inserted only by mTLS, after
//! acquiring the database publication barrier. All reads use a fresh snapshot.
mod decision;
mod disclosure;
mod evidence;
mod wire;

use axum::{
    body::Bytes,
    extract::{rejection::BytesRejection, State},
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
    Extension, Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    error::ApiError,
    m5_channel::{Peer, Release},
    AppState,
};
use crate::application::workflow_instance::{
    authorized_actions::ActionCredential, query_types::WorkflowQueryError,
};
use crate::auth::AuthenticatedPrincipal;
use crate::store::postgres::workflow_instance_repository::{
    query_authorized_actions, query_rows::QueryBaseRow, query_visibility,
};
use wire::{Action, Call};

type Tx<'a> = Transaction<'a, Postgres>;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/internal/v1/m5/decisions", post(endpoint))
        .route(
            "/internal/v1/m5/denial-verifications/existence",
            post(endpoint),
        )
        .route(
            "/internal/v1/m5/denial-verifications/denial",
            post(endpoint),
        )
}

pub(crate) fn negotiated(headers: &HeaderMap) -> bool {
    headers
        .keys()
        .any(|k| k.as_str().starts_with("workflow-m5-"))
}

#[derive(Debug, Clone, Copy)]
enum Failure {
    Bad,
    Forbidden,
    Duplicate,
    Unavailable,
}
impl From<sqlx::Error> for Failure {
    fn from(_: sqlx::Error) -> Self {
        Self::Unavailable
    }
}
impl From<WorkflowQueryError> for Failure {
    fn from(_: WorkflowQueryError) -> Self {
        Self::Unavailable
    }
}
impl Failure {
    fn reason(self) -> &'static str {
        match self {
            Self::Bad => "invalid_input",
            Self::Forbidden => "forbidden",
            Self::Duplicate => "duplicate",
            Self::Unavailable => "unavailable",
        }
    }
    fn response(self) -> Response {
        let status = match self {
            Self::Bad => StatusCode::BAD_REQUEST,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Forbidden | Self::Duplicate => StatusCode::FORBIDDEN,
        };
        let code = if matches!(self, Self::Duplicate) {
            "forbidden"
        } else {
            self.reason()
        };
        ApiError::new(status, code, "M5 read refused").into_response()
    }
}

fn no_store(mut resp: Response) -> Response {
    resp.headers_mut().insert(
        "cache-control",
        axum::http::HeaderValue::from_static("no-store"),
    );
    resp
}

pub(crate) async fn detail(
    state: &AppState,
    principal: Result<AuthenticatedPrincipal, ApiError>,
    peer: Option<Extension<Peer>>,
    headers: HeaderMap,
    target: &str,
    valid: bool,
) -> Response {
    let call = Call::get(&headers, target, valid);
    serve(
        state,
        principal,
        peer,
        &headers,
        call,
        "negotiated-read",
        None,
    )
    .await
}

async fn endpoint(
    State(state): State<AppState>,
    principal: Result<AuthenticatedPrincipal, ApiError>,
    peer: Option<Extension<Peer>>,
    headers: HeaderMap,
    uri: Uri,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let coordinate = body.as_ref().ok().and_then(|b| wire::Coordinate::parse(b));
    let operation = match uri.path() {
        "/internal/v1/m5/denial-verifications/existence" => "existence",
        "/internal/v1/m5/denial-verifications/denial" => "denial",
        _ => "decisions",
    };
    let call = body.map_err(|_| Failure::Bad).and_then(|body| {
        if uri.query().is_some() {
            return Err(Failure::Bad);
        }
        Call::post(&headers, uri.path(), &body)
    });
    serve(
        &state, principal, peer, &headers, call, operation, coordinate,
    )
    .await
}

async fn serve(
    state: &AppState,
    principal: Result<AuthenticatedPrincipal, ApiError>,
    peer: Option<Extension<Peer>>,
    headers: &HeaderMap,
    call: Result<Call, Failure>,
    fallback: &'static str,
    coordinate: Option<wire::Coordinate>,
) -> Response {
    let principal = match principal {
        Ok(p) => p,
        Err(e) => return no_store(e.into_response()),
    };
    let actor = principal.principal_id.into_uuid();
    let mut audit = Audit::new(actor, fallback);
    let result = execute(
        state,
        &principal,
        peer.as_ref().map(|Extension(p)| p),
        headers,
        call,
        coordinate,
        &mut audit,
    )
    .await;
    no_store(match result {
        Ok(resp) => resp,
        Err(failure) => {
            // A failed or ambiguous transaction never publishes its contents.
            // Rejections have their own audit, independent of a rolled-back read.
            let mut rejection = Audit::new(actor, audit.operation);
            rejection.domain = audit.domain;
            rejection.channel = audit.channel;
            rejection.instance = audit.instance;
            rejection.binding = audit.binding;
            rejection.correlation = audit.correlation;
            rejection.epoch = audit.epoch;
            match rejection.reject(&state.pool, failure).await {
                Ok(()) => failure.response(),
                Err(_) => Failure::Unavailable.response(),
            }
        }
    })
}

// AuthenticatedPrincipal is the sole authentication authority. Extract only
// the exp bound from the same verified token (AuthContext omits this claim).
fn token_deadline(headers: &HeaderMap) -> Result<DateTime<Utc>, Failure> {
    #[derive(Deserialize)]
    struct Expiration {
        exp: i64,
    }
    let token = wire::one(headers, "authorization")?
        .strip_prefix("Bearer ")
        .ok_or(Failure::Forbidden)?;
    let payload = token.split('.').nth(1).ok_or(Failure::Forbidden)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload)
        .map_err(|_| Failure::Forbidden)?;
    let claims: Expiration = serde_json::from_slice(&bytes).map_err(|_| Failure::Forbidden)?;
    DateTime::from_timestamp(claims.exp, 0).ok_or(Failure::Forbidden)
}

async fn execute(
    state: &AppState,
    principal: &AuthenticatedPrincipal,
    peer: Option<&Peer>,
    headers: &HeaderMap,
    call: Result<Call, Failure>,
    coordinate: Option<wire::Coordinate>,
    audit: &mut Audit,
) -> Result<Response, Failure> {
    let peer = peer.ok_or(Failure::Forbidden)?;
    audit.channel = Some(peer.fingerprint().to_string());
    // Burn even the first rejected/aborted attempt. Duplicate coordinates
    // cannot reach a lookup. A malformed request still has its normal 400.
    let reserved = if let Some(key) = coordinate {
        if peer.domain() != key.domain_id {
            return Err(Failure::Forbidden);
        }
        audit.domain = Some(key.domain_id);
        audit.reserve(&state.pool, key.correlation_id).await?
    } else {
        true
    };
    let call = call?;
    let (domain, instance, operation, correlation) = match &call {
        Call::Detail {
            domain,
            instance,
            probe,
            ..
        } => (
            *domain,
            *instance,
            if *probe { "probe" } else { "snapshot" },
            None,
        ),
        Call::Check(q) => (
            q.domain_id,
            q.instance_id,
            match q.action {
                Action::Detail => "workflow_instance_detail",
                Action::Fresh => "fresh-read",
            },
            Some(q.correlation_id),
        ),
        Call::Consume(q) => (
            q.domain_id,
            q.instance_id,
            "consume",
            Some(q.correlation_id),
        ),
        Call::Verify(q, existence) => (
            q.domain_id,
            q.instance_id,
            if *existence { "existence" } else { "denial" },
            Some(q.correlation_id),
        ),
    };
    audit.operation = operation;
    if !reserved {
        return Err(Failure::Duplicate);
    }
    if peer.domain() != domain || correlation != audit.correlation {
        return Err(Failure::Forbidden);
    }
    audit.domain = Some(domain);
    if !principal.has_scope("workflow.read")
        || principal.auth_context.token_use != "access"
        || principal.auth_context.subject != principal.principal_id
    {
        return Err(Failure::Forbidden);
    }
    let mut deadline = peer.credential_not_after().min(token_deadline(headers)?);
    let mut tx = query_visibility::begin_snapshot(&state.pool).await?;
    let (epoch, now): (Option<i64>, DateTime<Utc>) = sqlx::query_as(
        "SELECT e.authority_epoch,clock_timestamp() FROM domains d
         LEFT JOIN workflow_m5_epochs e USING(domain_id) JOIN principals p ON p.principal_id=$2
         WHERE d.domain_id=$1 AND d.enabled AND p.enabled",
    )
    .bind(domain)
    .bind(audit.actor)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Failure::Forbidden)?;
    let epoch = epoch.ok_or(Failure::Unavailable)?;
    if !(1..=wire::MAX_NUMBER).contains(&epoch) {
        return Err(Failure::Unavailable);
    }
    if now >= deadline {
        return Err(Failure::Forbidden);
    }
    audit.epoch = Some(epoch);
    let mut ctx = Context {
        domain,
        instance,
        channel: peer.fingerprint(),
        actor: audit.actor,
        epoch,
        deadline,
    };
    let mut response = match call {
        Call::Detail { binding, probe, .. } => {
            let credential = ActionCredential {
                execute_scope: principal.has_scope("workflow.execute"),
                write_gate_open: state.auth_v1_canary_config.write_enabled,
                max_returns_per_edge: state.execution_control.max_returns_per_edge,
            };
            decision::detail(&mut tx, &mut ctx, audit, binding, probe, credential).await?
        }
        Call::Check(q) => decision::check(&mut tx, &mut ctx, audit, q).await?,
        Call::Consume(q) => disclosure::consume(&mut tx, &mut ctx, audit, *q).await?,
        Call::Verify(q, _) => evidence::verify(&mut tx, &mut ctx, audit, q).await?,
    };
    deadline = ctx.deadline;
    // Recheck at commit. The transport also checks the live barrier and
    // deadline after this transaction, immediately before publication.
    let fresh: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM workflow_m5_epochs WHERE domain_id=$1
            AND authority_epoch=$2 AND clock_timestamp() < $3)",
    )
    .bind(domain)
    .bind(epoch)
    .bind(deadline)
    .fetch_one(&mut *tx)
    .await?;
    if !fresh {
        return Err(Failure::Unavailable);
    }
    tx.commit().await?;
    response
        .extensions_mut()
        .insert(Release::until(deadline, epoch));
    Ok(response)
}

struct Context<'a> {
    domain: Uuid,
    instance: Uuid,
    channel: &'a str,
    actor: Uuid,
    epoch: i64,
    deadline: DateTime<Utc>,
}

struct Audit {
    decision_id: Uuid,
    request_id: Uuid,
    actor: Uuid,
    operation: &'static str,
    domain: Option<Uuid>,
    instance: Option<Uuid>,
    binding: Option<Uuid>,
    channel: Option<String>,
    epoch: Option<i64>,
    correlation: Option<Uuid>,
    original: Option<Uuid>,
}

impl Audit {
    fn new(actor: Uuid, operation: &'static str) -> Self {
        Self {
            decision_id: Uuid::new_v4(),
            request_id: Uuid::new_v4(),
            actor,
            operation,
            domain: None,
            instance: None,
            binding: None,
            channel: None,
            epoch: None,
            correlation: None,
            original: None,
        }
    }

    async fn reserve(&mut self, pool: &PgPool, correlation: Uuid) -> Result<bool, Failure> {
        // Deliberately autocommit before the decision transaction: a rollback
        // or lost reply must not return this key to the caller.
        let claimed = sqlx::query(
            "INSERT INTO workflow_m5_correlations(domain_id,channel_id,correlation_id)
             VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
        )
        .bind(self.domain)
        .bind(&self.channel)
        .bind(correlation)
        .execute(pool)
        .await?
        .rows_affected()
            == 1;
        self.correlation = claimed.then_some(correlation);
        Ok(claimed)
    }

    async fn reject(&self, pool: &PgPool, failure: Failure) -> Result<(), Failure> {
        let mut tx = pool.begin().await?;
        self.save(&mut tx, "rejected", failure.reason()).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn save(&self, tx: &mut Tx<'_>, verdict: &str, reason: &str) -> Result<(), Failure> {
        let inserted = sqlx::query(
            "INSERT INTO workflow_m5_audits
             (decision_id,request_id,actor_principal_id,domain_id,channel_id,instance_id,binding_id,
              operation,verdict,reason,authority_epoch,correlation_id,original_decision_id)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) ON CONFLICT DO NOTHING",
        )
        .bind(self.decision_id)
        .bind(self.request_id)
        .bind(self.actor)
        .bind(self.domain)
        .bind(&self.channel)
        .bind(self.instance)
        .bind(self.binding)
        .bind(self.operation)
        .bind(verdict)
        .bind(reason)
        .bind(self.epoch)
        .bind(self.correlation)
        .bind(self.original)
        .execute(&mut **tx)
        .await?
        .rows_affected();
        if inserted != 1 {
            return Err(Failure::Duplicate);
        }
        Ok(())
    }

    async fn verdict(&self, tx: &mut Tx<'_>, allowed: bool) -> Result<Response, Failure> {
        let verdict = if allowed { "allowed" } else { "denied" };
        self.save(tx, verdict, if allowed { "ok" } else { "not_confirmed" })
            .await?;
        Ok(Json(json!({"correlation_id":self.correlation,"decision_id":self.decision_id,"verdict":verdict})).into_response())
    }
}
