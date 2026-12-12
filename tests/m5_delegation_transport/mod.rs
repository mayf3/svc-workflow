//! Isolated M5 transport. JWT subject and authenticated TLS peer vary independently.
//! Two Svc listeners, test JWKS and admission each own a reserved loopback port.

use std::{
    env, fs,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    time::Duration,
};

use crate::common::{generate_rsa_key_pair, v1_token, RsaTestKeyPair};
use axum::{routing::get, Json, Router};
use reqwest::{Certificate, Client, Identity, RequestBuilder};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use svc_workflow::{
    application::provisioning::ProvisioningConfig,
    auth::{admission::AdmissionConfig, AuthV1CanaryConfig, JwksConfig},
    http::{self, m5_channel, AppState, ExecutionControlConfig, HttpConfig},
};
use tokio::{net::TcpListener, task::JoinSet};
use tokio_rustls::rustls::pki_types::{pem::PemObject, CertificateDer};
use uuid::Uuid;

const CLIENT_ID: &str = "m5-transport-test";
const JWKS_PATH: &str = "/.well-known/jwks.json";

pub struct Server {
    pub native: Router,
    addr: SocketAddr,
    replica: SocketAddr,
    signing_key: RsaTestKeyPair,
    primary: Peer,
    other: Peer,
    no_cert: Client,
    // Dropping the set aborts all three accept loops, including on test panic.
    _listeners: JoinSet<std::io::Result<()>>,
    replica_task: tokio::task::AbortHandle,
    replica_config: HttpConfig,
    tls: m5_channel::TlsConfig,
    replica_pool: PgPool,
}

impl Server {
    #[allow(dead_code)]
    pub async fn restart_replica(&mut self, read_only: bool) {
        self.replica_task.abort();
        assert!(self
            ._listeners
            .join_next()
            .await
            .unwrap()
            .unwrap_err()
            .is_cancelled());
        let options = self.replica_pool.connect_options().as_ref().clone();
        self.replica_pool.close().await;
        let listener = TcpListener::bind(self.replica)
            .await
            .expect("rebind isolated service");
        let pool = sqlx::postgres::PgPoolOptions::new()
            .after_connect(move |conn, _| {
                Box::pin(async move {
                    if read_only {
                        sqlx::query("SET default_transaction_read_only=on")
                            .execute(conn)
                            .await?;
                    }
                    Ok(())
                })
            })
            .connect_with(options)
            .await
            .unwrap();
        let state = AppState::new(pool.clone(), &self.replica_config);
        assert!(state.auth_verifier.is_ready().await);
        let app = http::router(state, &self.replica_config);
        self.replica_task = self._listeners.spawn(m5_channel::serve(
            listener,
            app,
            pool.clone(),
            self.tls.clone(),
        ));
        self.replica_pool = pool;
    }
}

struct Peer {
    client: Client,
    id: String,
}

fn client(ca: &Certificate, identity: Option<Identity>) -> Client {
    let mut builder = Client::builder()
        .use_rustls_tls()
        .tls_built_in_root_certs(false)
        .add_root_certificate(ca.clone())
        .https_only(true)
        .http1_only()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .pool_max_idle_per_host(0)
        .timeout(Duration::from_secs(35));
    if let Some(identity) = identity {
        builder = builder.identity(identity);
    }
    builder.build().expect("M5 test HTTPS client")
}

fn peer(dir: &Path, name: &str, ca: &Certificate) -> Peer {
    let leaf = fs::read(dir.join(format!("{name}.pem"))).expect("M5 client certificate");
    let key = fs::read(dir.join(format!("{name}.key"))).expect("M5 client key");
    let der = CertificateDer::from_pem_slice(&leaf).expect("client leaf DER");
    let id = hex::encode(Sha256::digest(der.as_ref()));
    let identity = Identity::from_pem(&[leaf, key].concat()).expect("M5 client identity");
    Peer {
        client: client(ca, Some(identity)),
        id,
    }
}

impl Server {
    pub fn token(&self, actor: Uuid, scopes: &str) -> String {
        v1_token(actor, scopes, CLIENT_ID, 300, &self.signing_key)
    }

    pub fn channel_id(&self) -> String {
        self.primary.id.clone()
    }

    pub fn other_channel_id(&self) -> String {
        self.other.id.clone()
    }

    fn build(
        addr: SocketAddr,
        client: &Client,
        method: &str,
        path: &str,
        token: &str,
    ) -> RequestBuilder {
        assert!(path.starts_with('/') && !path.starts_with("//"));
        let request = client.request(
            method.parse().expect("HTTP method"),
            format!("https://{addr}{path}"),
        );
        if token.is_empty() {
            request
        } else {
            request.bearer_auth(token)
        }
    }

    pub fn request(&self, method: &str, path: &str, token: &str) -> RequestBuilder {
        Self::build(self.addr, &self.primary.client, method, path, token)
    }

    pub fn replica_request(&self, method: &str, path: &str, token: &str) -> RequestBuilder {
        Self::build(self.replica, &self.primary.client, method, path, token)
    }

    pub fn request_other_peer(&self, method: &str, path: &str, token: &str) -> RequestBuilder {
        Self::build(self.addr, &self.other.client, method, path, token)
    }

    pub fn request_without_client_cert(
        &self,
        method: &str,
        path: &str,
        token: &str,
    ) -> RequestBuilder {
        Self::build(self.addr, &self.no_cert, method, path, token)
    }
}

fn address(var: &str) -> SocketAddr {
    let port: u16 = env::var(var)
        .expect("reserved M5 test port required")
        .parse()
        .expect("numeric M5 test port");
    assert!(port >= 49152 && port != 55432);
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
}

pub async fn start(pool: &PgPool) -> Server {
    start_mode(pool, false).await
}

#[allow(dead_code)]
pub async fn start_mode(pool: &PgPool, repair: bool) -> Server {
    assert_eq!(env::var("M503B_STUB_HOST").unwrap(), "127.0.0.1");
    let addr = address("M503B_STUB_PORT_1");
    let jwks_addr = address("M503B_STUB_PORT_2");
    let admission = address("M503B_STUB_PORT_3");
    let replica = address("M503B_STUB_PORT_4");
    let ports = [addr, jwks_addr, admission, replica];
    for (i, port) in ports.iter().enumerate() {
        assert!(
            !ports[..i].contains(port),
            "reserved ports must be distinct"
        );
    }
    let socket = PathBuf::from(env::var_os("PGHOST").expect("isolated Unix socket directory"));
    assert!(socket.is_absolute());
    assert_eq!(pool.connect_options().get_socket(), Some(&socket));

    let dir = PathBuf::from(env::var_os("M503B_TLS_DIR").expect("ephemeral M5 TLS directory"));
    assert!(dir.is_absolute());
    let ca_pem = fs::read(dir.join("ca.pem")).expect("M5 test CA");
    let tls = m5_channel::TlsConfig::from_pem(
        &fs::read(dir.join("server.pem")).expect("M5 server certificate"),
        &fs::read(dir.join("server.key")).expect("M5 server key"),
        &ca_pem,
    )
    .expect("M5 server TLS");
    let ca = Certificate::from_pem(&ca_pem).expect("M5 test CA certificate");
    let primary = peer(&dir, "client", &ca);
    let other = peer(&dir, "other", &ca);
    assert_ne!(primary.id, other.id, "distinct peer certificates required");
    let no_cert = client(&ca, None);

    let listener = TcpListener::bind(addr).await.expect("reserved M5 listener");
    let second = TcpListener::bind(replica)
        .await
        .expect("reserved M5 replica listener");
    let keys = TcpListener::bind(jwks_addr)
        .await
        .expect("reserved JWKS listener");
    let signing_key = generate_rsa_key_pair();
    let jwks = serde_json::json!({"keys": [{
        "kty": "RSA", "alg": "RS256", "use": "sig", "kid": signing_key.kid,
        "n": signing_key.n_base64url, "e": signing_key.e_base64url
    }]});
    let key_server = Router::new().route(JWKS_PATH, get(move || async move { Json(jwks) }));
    let mut listeners = JoinSet::new();
    listeners.spawn(async move { axum::serve(keys, key_server).await });

    let auth = AuthV1CanaryConfig {
        write_enabled: repair,
        enabled: true,
        allowed_client_id: CLIENT_ID.into(),
        jwks_url: format!("http://{jwks_addr}{JWKS_PATH}"),
        ..Default::default()
    };
    let config = HttpConfig {
        bind_addr: addr,
        request_body_max_bytes: 2_097_152,
        request_timeout_seconds: 30,
        jwks_config: JwksConfig {
            jwks_url: auth.jwks_url.clone(),
            issuer: auth.issuer.clone(),
            audience: auth.audience.clone(),
            cache_ttl_secs: auth.cache_ttl_secs,
            http_timeout_secs: auth.http_timeout_secs,
            max_stale_secs: auth.max_stale_secs,
            clock_skew_seconds: auth.clock_skew_seconds,
        },
        auth_v1_canary_config: auth,
        admission: if repair {
            super::common::admitting_config()
        } else {
            AdmissionConfig::disabled()
        },
        provisioning_config: ProvisioningConfig::new(vec![]),
        execution_control: ExecutionControlConfig {
            max_returns_per_edge: 3,
            max_assistance_per_node: 5,
        },
    };
    let state = AppState::new(pool.clone(), &config);
    assert!(
        state.auth_verifier.is_ready().await,
        "local JWKS unavailable"
    );
    let app = http::router(state, &config);
    // Same primary DB and test trust roots, but no shared pool or Router
    // state. PostgreSQL labels identify the two sets of backends at the fence.
    let options = pool
        .connect_options()
        .as_ref()
        .clone()
        .application_name("m5-svc-b");
    assert_eq!(options.get_socket(), Some(&socket));
    let second_pool = PgPool::connect_with(options).await.unwrap();
    let second_config = HttpConfig {
        bind_addr: replica,
        ..config
    };
    let second_state = AppState::new(second_pool.clone(), &second_config);
    assert!(
        second_state.auth_verifier.is_ready().await,
        "replica JWKS unavailable"
    );
    let second_app = http::router(second_state, &second_config);
    listeners.spawn(m5_channel::serve(
        listener,
        app.clone(),
        pool.clone(),
        tls.clone(),
    ));
    let replica_task = listeners.spawn(m5_channel::serve(
        second,
        second_app,
        second_pool.clone(),
        tls.clone(),
    ));
    Server {
        replica_task,
        replica_config: second_config,
        replica_pool: second_pool,
        tls,
        native: app,
        addr,
        replica,
        signing_key,
        primary,
        other,
        no_cert,
        _listeners: listeners,
    }
}
