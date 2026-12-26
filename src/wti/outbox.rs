//! Record each actual request made by the existing outbox worker. A separate
//! receiver role sees only its accepted HTTPS requests and its own receipts.
use super::*;
use crate::forum_sync::{
    ExecutionKickConfig, ForumEventConfig, KickTokenSource, OutboxReconcilerConfig,
};
use axum::{
    body::{to_bytes, Body},
    http::{Request, Response, StatusCode},
};
use hyper_util::rt::TokioIo;
use std::process::{Command, Stdio};
use tokio_rustls::{
    rustls::{
        pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer},
        ServerConfig,
    },
    TlsAcceptor,
};

struct Endpoint {
    origin: String,
    tls: reqwest::Client,
}
pub(crate) struct Delivery {
    forum: Endpoint,
    kick: Endpoint,
    db: PgPool,
    vault: Arc<Vault>,
}
impl Delivery {
    pub(crate) async fn send(
        &self,
        builder: reqwest::RequestBuilder,
    ) -> Result<reqwest::Result<reqwest::Response>> {
        let mut req = builder.build()?;
        let origin = req.url().origin().ascii_serialization();
        let kick = origin == self.kick.origin;
        ensure!(kick || origin == self.forum.origin);
        let route = format!("{} {}", req.method(), &req.url().as_str()[origin.len()..]);
        let body = match req.body() {
            None => &[][..],
            Some(b) => b.as_bytes().context("streaming not enabled")?,
        };
        let event_key = if kick {
            Some(
                req.headers()
                    .get("idempotency-key")
                    .context("kick")?
                    .to_str()?
                    .to_string(),
            )
        } else if req.url().path().ends_with("/messages") {
            Some(text(&serde_json::from_slice::<Value>(body)?["metadata"]["eventKey"])?.to_owned())
        } else {
            None
        };
        // Only already-committed keys are consulted, never the worker's claimed row lock.
        let mut tx = self.db.begin().await?;
        sqlx::query("SET LOCAL lock_timeout='1s'")
            .execute(&mut *tx)
            .await?;
        let instance:Uuid=sqlx::query_scalar("SELECT instance FROM wti.policy WHERE NOT closed AND NOT stopped AND valid_until>extract(epoch from clock_timestamp())*1000 FOR UPDATE")
   .fetch_one(&mut *tx).await?;
        let mother: Uuid = if let Some(key) = event_key {
            sqlx::query_scalar("SELECT outbox_id FROM workflow_outbox WHERE workflow_instance_id=$1 AND event_key=$2 AND outbox_kind=$3 AND delivered_at IS NULL")
    .bind(instance).bind(key).bind(if kick{"EXECUTION_KICK"}else{"FORUM_EVENT"}).fetch_one(&mut *tx).await?
        } else {
            instance
        };
        let launch = Uuid::new_v4();
        let enc = self.vault.lock(&launch.to_string(), body)?;
        sqlx::query("INSERT INTO wti.send(launch,invocation,mother,ordinal,route,input_hash,input)
    SELECT $1,gen_random_uuid(),$2,coalesce(max(ordinal),0)+1,$3,$4,$5 FROM wti.send WHERE mother=$2")
   .bind(launch).bind(mother).bind(&route).bind(bytes(body)).bind(enc).execute(&mut *tx).await?;
        tx.commit().await?;
        req.headers_mut()
            .insert("x-request-id", launch.to_string().parse()?);
        let client = if kick {
            &self.kick.tls
        } else {
            &self.forum.tls
        };
        let result = client.execute(req).await;
        let response = match result {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        let status = response.status();
        let b = response.bytes().await?;
        ensure!(b.len() <= 262144);
        sqlx::query("INSERT INTO wti.answer(launch,status,body,output_hash) VALUES($1,$2,$3,$4)")
            .bind(launch)
            .bind(i32::from(status.as_u16()))
            .bind(self.vault.lock(&format!("reply:{launch}"), &b)?)
            .bind(bytes(&b))
            .execute(&self.db)
            .await?;
        Ok(Ok(Response::builder().status(status).body(b)?.into()))
    }
}
struct Peer {
    forum: bool,
    token: JwksVerifier,
    principal: Client,
    db: PgPool,
    thread: tokio::sync::Mutex<Option<(Uuid, Uuid)>>,
}
impl Peer {
    async fn receive(&self, req: Request<hyper::body::Incoming>) -> Result<Response<Body>> {
        let (parts, body) = req.into_parts();
        let auth = parts
            .headers
            .get("authorization")
            .context("token")?
            .to_str()?
            .strip_prefix("Bearer ")
            .context("scheme")?;
        let scope = if self.forum {
            "forum.read forum.write"
        } else {
            "workflow.execute"
        };
        authenticate(&self.token, auth, &self.principal, scope).await?;
        let launch = uuid(
            parts
                .headers
                .get("x-request-id")
                .context("launch")?
                .to_str()?,
        )?;
        let route = format!("{} {}", parts.method, parts.uri);
        let body = to_bytes(Body::new(body), 262144).await?;
        let mut thread = self.thread.lock().await;
        let mut next = *thread;
        let response = if !self.forum {
            ensure!(route == "POST /workflow-execution/kicks");
            let v: Value = serde_json::from_slice(&body)?;
            let target = uuid(text(&v["dispatchIntentId"])?)?;
            uuid(text(&v["workflowInstanceId"])?)?;
            uuid(text(&v["nodeVisitId"])?)?;
            ensure!(
                parts
                    .headers
                    .get("idempotency-key")
                    .context("kick")?
                    .to_str()?
                    == format!("kick:{target}")
            );
            json!({"kicked":true})
        } else if let Some(instance) = route
            .strip_prefix("GET /api/threads?contextType=workflow_instance&contextId=")
            .and_then(|s| s.strip_suffix("&limit=1"))
        {
            ensure!(body.is_empty());
            let root = uuid(instance)?;
            let items: Vec<_> = thread
                .iter()
                .filter(|(i, _)| *i == root)
                .map(|(i, t)| json!({"contextType":"workflow_instance","contextId":i,"id":t}))
                .collect();
            json!({"items":items})
        } else if route == "POST /api/threads" {
            let v: Value = serde_json::from_slice(&body)?;
            let instance = uuid(text(&v["contextId"])?)?;
            ensure!(
                thread.is_none()
                    && v["type"] == "discussion"
                    && v["contextType"] == "workflow_instance"
            );
            let t = Uuid::new_v4();
            next = Some((instance, t));
            json!({"thread":{"id":t}})
        } else {
            let (instance, t) = thread.context("thread")?;
            ensure!(route == format!("POST /api/threads/{t}/messages"));
            let v: Value = serde_json::from_slice(&body)?;
            ensure!(
                v["kind"] == "comment"
                    && v["metadata"]["workflowInstanceId"] == instance.to_string()
            );
            text(&v["metadata"]["eventKey"])?;
            text(&v["content"])?;
            json!({"accepted":true})
        };
        let response = serde_json::to_vec(&response)?;
        sqlx::query("INSERT INTO wti.received(launch,route,input_hash,output_hash,status) VALUES ($1,$2,$3,$4,200)")
   .bind(launch).bind(route).bind(bytes(&body)).bind(bytes(&response)).execute(&self.db).await?;
        *thread = next;
        Ok(Response::new(Body::from(response)))
    }
}
async fn endpoint(peer: Peer) -> Result<Endpoint> {
    let peer = Arc::new(peer);
    // The ephemeral key never touches a file or process argument.
    let openssl = [
        "/opt/homebrew/opt/openssl@3/bin/openssl",
        "/usr/bin/openssl",
    ]
    .into_iter()
    .find(|s| std::path::Path::new(s).is_file())
    .context("openssl")?;
    let pem = Command::new(openssl)
        .env_clear()
        .stdin(Stdio::null())
        .args([
            "req",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-x509",
            "-days",
            "1",
            "-subj",
            "/CN=127.0.0.1",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
            "-addext",
            "basicConstraints=critical,CA:FALSE",
            "-keyout",
            "/dev/stdout",
        ])
        .output()?;
    ensure!(pem.status.success(), "ephemeral TLS");
    let private = PrivateKeyDer::from_pem_slice(&pem.stdout)?;
    let cert = CertificateDer::from_pem_slice(&pem.stdout)?;
    let start = pem
        .stdout
        .windows(27)
        .position(|x| x == b"-----BEGIN CERTIFICATE-----")
        .context("cert")?;
    let tls = tls_ca(&pem.stdout[start..])?;
    let accept = TlsAcceptor::from(Arc::new(
        ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![cert], private)?,
    ));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let origin = format!("https://{}", listener.local_addr()?);
    tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let accept = accept.clone();
            let peer = peer.clone();
            tokio::spawn(async move {
                if let Ok(stream) = accept.accept(sock).await {
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(
                            TokioIo::new(stream),
                            hyper::service::service_fn(move |request| {
                                let peer = peer.clone();
                                async move {
                                    Ok::<_, std::convert::Infallible>(
                                        peer.receive(request).await.unwrap_or_else(|_| {
                                            Response::builder()
                                                .status(StatusCode::FORBIDDEN)
                                                .body(Body::empty())
                                                .unwrap()
                                        }),
                                    )
                                }
                            }),
                        )
                        .await;
                }
            });
        }
    });
    Ok(Endpoint { origin, tls })
}
pub(super) async fn worker(
    cfg: &mut Boot,
    db: &database::Db,
    vault: Arc<Vault>,
    tls: reqwest::Client,
) -> Result<ForumClient> {
    let forum_secret = cfg.take_secret("forum")?;
    let kick_secret = cfg.take_secret("kick")?;
    let make = |name: &str, forum: bool| {
        let c = &cfg.clients[name];
        Peer {
            forum,
            db: db.peer.clone(),
            thread: Default::default(),
            principal: Client {
                principal_id: c.principal_id,
                client_id: c.client_id.clone(),
                agent_id: c.agent_id.clone(),
                secret: None,
            },
            token: JwksVerifier::with_http(
                &cfg.jwks(if forum { "svc-forum" } else { "svc-workflow" }),
                &AuthV1CanaryConfig {
                    enabled: true,
                    allowed_client_id: c.client_id.clone(),
                    allowed_sub: c.principal_id.to_string(),
                    ..Default::default()
                },
                tls.clone(),
            ),
        }
    };
    let forum = endpoint(make("forum", true)).await?;
    let kick = endpoint(make("kick", false)).await?;
    let config = OutboxReconcilerConfig {
        forum: Some(ForumEventConfig {
            auth_base_url: cfg.origin.clone(),
            client_id: cfg.clients["forum"].client_id.clone(),
            client_secret: forum_secret,
            forum_origin: forum.origin.clone(),
            audience: "svc-forum".into(),
        }),
        kick: Some(ExecutionKickConfig {
            url: format!("{}/workflow-execution/kicks", kick.origin),
            token_source: KickTokenSource::ClientCredentials {
                auth_base_url: cfg.origin.clone(),
                client_id: cfg.clients["kick"].client_id.clone(),
                client_secret: kick_secret,
                resource: "svc-workflow".into(),
                scope: "workflow.execute".into(),
            },
        }),
        owner_assistance_wake: Ok(None),
        hr_escalation_wake: Ok(None),
        poll_interval_ms: 1000,
    };
    Ok(ForumClient::isolated(
        config,
        tls,
        Delivery {
            forum,
            kick,
            db: db.append.clone(),
            vault,
        },
    ))
}
