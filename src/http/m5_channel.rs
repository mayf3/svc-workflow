//! Single-use mTLS transport for protected reads. No forwarded identity header.
//! The ordinary listener never constructs a Peer. The transaction holding the
//! publication fence belongs to the transport, not the handler committing audit.
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderValue, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use chrono::{DateTime, Utc};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, Semaphore};
use tokio::time::timeout;
use tokio_rustls::rustls::{
    pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer, UnixTime},
    server::{danger::ClientCertVerifier, WebPkiClientVerifier},
    RootCertStore, ServerConfig,
};
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt;
use uuid::Uuid;

const MAX_BODY: usize = 32 * 1024;
const CONNECTION_LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub struct TlsConfig {
    acceptor: TlsAcceptor,
    verifier: Arc<dyn ClientCertVerifier>,
}

impl TlsConfig {
    pub fn from_pem(cert_chain: &[u8], key: &[u8], client_ca: &[u8]) -> io::Result<Self> {
        let certs = |pem: &[u8]| {
            CertificateDer::pem_slice_iter(pem)
                .collect::<Result<Vec<_>, _>>()
                .map_err(io::Error::other)
        };
        let mut roots = RootCertStore::empty();
        for ca in certs(client_ca)? {
            roots.add(ca).map_err(io::Error::other)?;
        }
        let provider = Arc::new(tokio_rustls::rustls::crypto::ring::default_provider());
        let verifier =
            WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone())
                .build()
                .map_err(io::Error::other)?;
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_client_cert_verifier(verifier.clone())
            .with_single_cert(
                certs(cert_chain)?,
                PrivateKeyDer::from_pem_slice(key).map_err(io::Error::other)?,
            )
            .map_err(io::Error::other)?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        config.send_tls13_tickets = 0;
        config.session_storage = Arc::new(tokio_rustls::rustls::server::NoServerSessionStorage {});
        Ok(Self {
            acceptor: TlsAcceptor::from(Arc::new(config)),
            verifier,
        })
    }
}

#[derive(Clone)]
pub(crate) struct Peer {
    fingerprint: String,
    domain: Uuid,
    valid_until: DateTime<Utc>,
}

impl Peer {
    pub(crate) fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub(crate) fn domain(&self) -> Uuid {
        self.domain
    }
    pub(crate) fn credential_not_after(&self) -> DateTime<Utc> {
        self.valid_until
    }
}

/// Copied into the response only after durable audit and authorization checks.
#[derive(Clone)]
pub(crate) struct Release {
    deadline: DateTime<Utc>,
    epoch: i64,
}

impl Release {
    pub(crate) fn until(deadline: DateTime<Utc>, epoch: i64) -> Self {
        Self { deadline, epoch }
    }
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::CACHE_CONTROL, "no-store")],
        axum::Json(serde_json::json!({"error":{"code":"unavailable"}})),
    )
        .into_response()
}

fn request_domain(request: &Request<Body>, bytes: &[u8]) -> Option<Uuid> {
    let path = request.uri().path();
    if request.uri().query().is_some() {
        return None;
    }
    match *request.method() {
        Method::GET => {
            let instance = path.strip_prefix("/internal/v1/workflow-instances/")?;
            if Uuid::parse_str(instance).ok()?.to_string() != instance || !bytes.is_empty() {
                return None;
            }
            let headers = request.headers();
            if !super::m5::negotiated(headers) {
                return None;
            }
            // A malformed selector still reaches the authenticated rejection
            // path. The handler's strict parser must match this lock key.
            Some(
                headers
                    .get("workflow-m5-domain")
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(Uuid::nil()),
            )
        }
        Method::POST
            if matches!(
                path,
                "/internal/v1/m5/decisions"
                    | "/internal/v1/m5/denial-verifications/existence"
                    | "/internal/v1/m5/denial-verifications/denial"
            ) =>
        {
            // Only a lock key. The handler independently parses the original
            // bytes using the closed schema and must match the authenticated Peer.
            #[derive(serde::Deserialize)]
            struct Domain {
                domain_id: Uuid,
            }
            Some(
                serde_json::from_slice::<Domain>(bytes)
                    .map(|d| d.domain_id)
                    .unwrap_or(Uuid::nil()),
            )
        }
        _ => None,
    }
}

type Guard = Arc<Mutex<Option<Transaction<'static, Postgres>>>>;

async fn publish(
    app: Router,
    pool: PgPool,
    request: Request<Incoming>,
    fingerprint: String,
    valid_until: DateTime<Utc>,
    guard: Guard,
) -> Response {
    let (parts, body) = request.into_parts();
    let Ok(bytes) = to_bytes(Body::new(body), MAX_BODY).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let mut req = Request::from_parts(parts, Body::from(bytes.clone()));
    let Some(domain) = request_domain(&req, &bytes) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(mut tx) = pool.begin().await else {
        return unavailable();
    };
    // READ COMMITTED: application snapshots are acquired *after* both locks.
    // Reuse this exact backend through handoff. Never rely on an in-process mutex.
    let fenced = sqlx::query_scalar::<_, bool>(
        "SELECT NOT pg_is_in_recovery() AND pg_try_advisory_xact_lock_shared(51303, 1)",
    )
    .fetch_one(&mut *tx)
    .await;
    if !matches!(fenced, Ok(true)) {
        return unavailable();
    }
    let domain_fenced = sqlx::query_scalar::<_, bool>(
        "SELECT pg_try_advisory_xact_lock_shared(51304, hashtext($1::uuid::text))",
    )
    .bind(domain)
    .fetch_one(&mut *tx)
    .await;
    if !matches!(domain_fenced, Ok(true)) {
        return unavailable();
    }
    req.extensions_mut().insert(Peer {
        fingerprint,
        domain,
        valid_until,
    });
    let mut response = app.oneshot(req).await.expect("infallible router");
    let release = response.extensions_mut().remove::<Release>();
    let required = response.status().is_success()
        || response.status() == StatusCode::NOT_FOUND
        || response
            .headers()
            .keys()
            .any(|k| k.as_str().starts_with("workflow-m5-"));
    let Some(release) = release else {
        return if required { unavailable() } else { response };
    };
    let deadline = release.deadline.min(valid_until);
    // This is the original, continuously fenced backend, after the audit
    // commit on a second backend. Every relevant state mutation also bumps
    // this domain generation. A disconnected transaction cannot be replaced.
    let current = sqlx::query_scalar::<_, bool>(
        "SELECT NOT pg_is_in_recovery() AND authority_epoch = $2
            AND clock_timestamp() < $3 FROM workflow_m5_epochs WHERE domain_id=$1",
    )
    .bind(domain)
    .bind(release.epoch)
    .bind(deadline)
    .fetch_one(&mut *tx)
    .await;
    if !matches!(current, Ok(true)) || Utc::now() >= deadline {
        return unavailable();
    }
    // The service hands the decision to the authenticated channel here. Keep
    // the guard alive through the connection flush, including on cancellation.
    *guard.lock().await = Some(tx);
    response
}

async fn connection(
    stream: TcpStream,
    app: Router,
    pool: PgPool,
    tls: TlsConfig,
) -> io::Result<()> {
    let stream = tls.acceptor.accept(stream).await?;
    let chain = stream
        .get_ref()
        .1
        .peer_certificates()
        .ok_or(io::ErrorKind::PermissionDenied)?;
    let (leaf, intermediates) = chain.split_first().ok_or(io::ErrorKind::PermissionDenied)?;
    // The handshake verified the chain at admission. Require the same chain
    // to remain valid for the entire maximum lifetime of a possible snapshot.
    let end = SystemTime::now() + Duration::from_secs(61);
    tls.verifier
        .verify_client_cert(
            leaf,
            intermediates,
            UnixTime::since_unix_epoch(
                end.duration_since(SystemTime::UNIX_EPOCH)
                    .map_err(io::Error::other)?,
            ),
        )
        .map_err(io::Error::other)?;
    let fingerprint = hex::encode(Sha256::digest(leaf.as_ref()));
    let guard: Guard = Arc::new(Mutex::new(None));
    let held = guard.clone();
    let service = service_fn(move |req| {
        let result = publish(
            app.clone(),
            pool.clone(),
            req,
            fingerprint.clone(),
            end.into(),
            held.clone(),
        );
        async move {
            let mut response = result.await;
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            Ok::<_, std::convert::Infallible>(response)
        }
    });
    let result = http1::Builder::new()
        .keep_alive(false)
        .serve_connection(TokioIo::new(stream), service)
        .await;
    drop(guard);
    result.map_err(io::Error::other)
}

pub async fn serve(
    listener: TcpListener,
    app: Router,
    pool: PgPool,
    tls: TlsConfig,
) -> io::Result<()> {
    let slots = Arc::new(Semaphore::new(
        (pool.options().get_max_connections() / 3).max(1) as usize,
    ));
    loop {
        let (socket, _) = listener.accept().await?;
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let task = connection(socket, app.clone(), pool.clone(), tls.clone());
        tokio::spawn(async move {
            let _permit = permit;
            // Bound both stalled TLS peers and the lifetime of any shared fence.
            let _ = timeout(CONNECTION_LIMIT, task).await;
        });
    }
}

/// Audit reads enforce expiry synchronously. Purge expired records even
/// while the optional listener is disabled, including after process restart.
pub async fn expire_audits(pool: PgPool) {
    let mut interval = tokio::time::interval(Duration::from_secs(60));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        if sqlx::query("SELECT workflow_m5_purge_expired()")
            .execute(&pool)
            .await
            .is_err()
        {
            tracing::error!("M5 retention cleanup unavailable");
        }
    }
}

/// No listener, service identity or grants exist by default.
pub async fn configured() -> io::Result<Option<(TcpListener, TlsConfig)>> {
    if std::env::var_os("WORKFLOW_M5_MTLS_BIND").is_none() {
        return Ok(None);
    }
    let setting = |key| std::env::var(key).map_err(io::Error::other);
    let address: SocketAddr = setting("WORKFLOW_M5_MTLS_BIND")?
        .parse()
        .map_err(io::Error::other)?;
    if !address.ip().is_loopback() || address.port() == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "M5 requires a dedicated loopback endpoint",
        ));
    }
    let tls = TlsConfig::from_pem(
        &std::fs::read(setting("WORKFLOW_M5_MTLS_CERT")?)?,
        &std::fs::read(setting("WORKFLOW_M5_MTLS_KEY")?)?,
        &std::fs::read(setting("WORKFLOW_M5_MTLS_CLIENT_CA")?)?,
    )?;
    Ok(Some((TcpListener::bind(address).await?, tls)))
}
