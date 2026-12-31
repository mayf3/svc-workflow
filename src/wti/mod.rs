//! The WTI/1 source is deliberately absent from the ordinary server and
//! migration path. This target accepts just one isolated, fresh run.
use crate::auth::{AuthV1CanaryConfig, JwksConfig, JwksVerifier, V1DirectMachineClaims};
use crate::forum_sync::ForumClient;
use crate::http::{AppState, ExecutionControlConfig, HttpConfig};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, Transaction};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};
use uuid::Uuid;
use wire::*;
mod census;
mod classify;
mod database;
mod facts;
mod ingress;
mod ipc;
mod outbox;
mod retry;
mod serial;
mod snapshot;
mod storage;
mod wire;
pub use ipc::run;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Client {
    principal_id: Uuid,
    client_id: String,
    agent_id: Option<String>,
    secret: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Boot {
    op: String,
    #[serde(default)]
    fixture: serial::Fixture,
    #[serde(default)]
    transport_case: retry::TransportCase,
    parent_pid: i32,
    tenant_id: String,
    environment_id: String,
    purpose: String,
    recipient: String,
    channel_id: String,
    run_id: String,
    auth_epoch: String,
    origin: String,
    jwks_url: String,
    issuer: String,
    ca_file: String,
    directory_origin: String,
    core_origin: String,
    core_ca_file: String,
    clients: BTreeMap<String, Client>,
    core_keys: BTreeMap<String, Trust>,
}
impl Boot {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.op == "boot"
                && self.parent_pid == unsafe { libc::getppid() }
                && self.parent_pid > 1
        );
        for s in [
            &self.tenant_id,
            &self.environment_id,
            &self.purpose,
            &self.recipient,
            &self.channel_id,
            &self.run_id,
            &self.auth_epoch,
        ] {
            ensure!(!s.is_empty() && s.len() <= 256);
        }
        ensure!(self.purpose == "workflow-debug" && self.recipient == "managed-reader");
        if self.transport_case == retry::TransportCase::FirstTransition {
            // The single-pair transport fault expects just one actual
            // mutation by the author. This profile has four or more.
            ensure!(self.fixture != serial::Fixture::AuthorReview);
            ensure!(self.clients.contains_key("assignee2"));
        }
        uuid(&self.run_id)?;
        uuid(&self.channel_id)?;
        uuid(&self.auth_epoch)?;
        for origin in [&self.origin, &self.directory_origin, &self.core_origin] {
            let u = reqwest::Url::parse(origin)?;
            ensure!(
                u.scheme() == "https"
                    && u.host_str() == Some("127.0.0.1")
                    && u.port().is_some_and(|p| p > 1024)
                    && u.origin().ascii_serialization() == *origin
            );
        }
        ensure!(
            self.origin != self.directory_origin
                && self.core_origin != self.origin
                && self.core_origin != self.directory_origin
        );
        ensure!(
            self.jwks_url == format!("{}/.well-known/jwks.json", self.origin)
                && self.issuer == "auth-service"
        );
        let mut clients = BTreeSet::new();
        let mut subjects = BTreeSet::new();
        let mut agents = BTreeSet::new();
        for role in [
            "reader",
            "source",
            "creator",
            "scheduler",
            "forum",
            "kick",
            "admission",
        ]
        .into_iter()
        .chain(self.assignees().iter().copied())
        {
            let c = self.clients.get(role).context("missing principal")?;
            ensure!(
                !c.principal_id.is_nil()
                    && c.client_id.starts_with("mc_")
                    && clients.insert(&c.client_id)
            );
            let grant = matches!(role, "forum" | "kick" | "admission");
            ensure!(
                grant == c.secret.as_ref().is_some_and(|v| !v.is_empty())
                    && (grant || c.secret.is_none())
            );
            if role != "source" {
                ensure!(subjects.insert(c.principal_id));
                if role != "admission" {
                    ensure!(agents.insert(
                        c.agent_id
                            .as_ref()
                            .filter(|s| !s.is_empty())
                            .context("agent")?
                    ));
                }
            } else {
                ensure!(
                    c.principal_id == self.clients["reader"].principal_id
                        && c.agent_id == self.clients["reader"].agent_id
                );
            }
        }
        ensure!(self.clients.len() == clients.len() && self.core_keys.len() == 2);
        let a = self.core_keys.get("HANDOFF").context("handoff")?;
        let b = self.core_keys.get("REQUEST").context("request")?;
        a.valid()?;
        b.valid()?;
        ensure!(a.id != b.id && a.key != b.key);
        Ok(())
    }
    fn scope(&self) -> Value {
        let r = &self.clients["reader"];
        json!({"tenantId":self.tenant_id,"environmentId":self.environment_id,"actorPrincipalId":r.principal_id,
  "clientId":r.client_id,"sourceClientId":self.clients["source"].client_id,"agentId":r.agent_id,
  "purpose":self.purpose,"recipient":self.recipient,"channelId":self.channel_id,"runId":self.run_id,
  "view":"FULL","authEpoch":self.auth_epoch})
    }
    fn jwks(&self, aud: &str) -> JwksConfig {
        JwksConfig {
            jwks_url: self.jwks_url.clone(),
            issuer: self.issuer.clone(),
            audience: aud.into(),
            cache_ttl_secs: 60,
            http_timeout_secs: 5,
            max_stale_secs: 60,
            clock_skew_seconds: 0,
        }
    }
    fn take_secret(&mut self, name: &str) -> Result<String> {
        self.clients
            .get_mut(name)
            .and_then(|c| c.secret.take())
            .context("missing grant")
    }
}
fn tls(ca: &str) -> Result<reqwest::Client> {
    tls_ca(&std::fs::read(ca)?)
}
fn tls_ca(pem: &[u8]) -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .https_only(true)
        .tls_built_in_root_certs(false)
        .add_root_certificate(reqwest::Certificate::from_pem(pem)?)
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()?)
}
async fn authenticate(v: &JwksVerifier, bearer: &str, client: &Client, scope: &str) -> Result<i64> {
    // The additional comparisons operate on the exact token already verified by
    // the strict production verifier (including signature, kid, issuer and aud).
    let p = v.verify(bearer).await.map_err(|_| anyhow!("JWT"))?;
    ensure!(
        p.principal_id.into_uuid() == client.principal_id
            && p.auth_context.token_use == "access"
            && p.auth_context.scope == scope
            && p.auth_context.client_id.as_ref() == Some(&client.client_id)
    );
    let claims: V1DirectMachineClaims =
        serde_json::from_slice(&un64(bearer.split('.').nth(1).context("claims")?)?)?;
    ensure!(claims.agent_id == client.agent_id && claims.sub == client.principal_id.to_string());
    let end = i64::try_from(claims.exp)?
        .checked_mul(1000)
        .context("exp")?;
    ensure!(now() < end);
    Ok(end)
}
struct Service {
    cfg: Boot,
    pin: std::sync::OnceLock<serial::Approval>,
    db: database::Db,
    vault: Arc<Vault>,
    jwks: JwksVerifier,
    app: axum::Router,
    worker: ForumClient,
    response: Signer,
    candidate: Signer,
    seal: Signer,
    custodian: Signer,
    expiry: i64,
}
impl Service {
    async fn boot(mut cfg: Boot) -> Result<Self> {
        use crate::auth::admission::{AdmissionClient, AdmissionConfig, SecretString};
        cfg.validate()?;
        let expiry = now() + 3_600_000;
        let auth_tls = tls(&cfg.ca_file)?;
        let core_tls = tls(&cfg.core_ca_file)?;
        let canary = AuthV1CanaryConfig {
            enabled: true,
            write_enabled: true,
            ..Default::default()
        };
        let config = HttpConfig {
            bind_addr: "127.0.0.1:0".parse()?,
            request_body_max_bytes: 2_097_152,
            request_timeout_seconds: 30,
            jwks_config: cfg.jwks("svc-workflow"),
            auth_v1_canary_config: canary.clone(),
            provisioning_config: crate::application::provisioning::ProvisioningConfig::new(vec![]),
            execution_control: ExecutionControlConfig {
                max_returns_per_edge: 3,
                max_assistance_per_node: 5,
            },
            admission: AdmissionConfig::disabled(),
        };
        let jwks = JwksVerifier::with_http(&config.jwks_config, &canary, auth_tls.clone());
        ensure!(jwks.is_ready().await, "JWKS unavailable");
        let admission = AdmissionClient::isolated(
            AdmissionConfig {
                enabled: true,
                auth_base_url: cfg.origin.clone(),
                core_base_url: cfg.core_origin.clone(),
                client_id: cfg.clients["admission"].client_id.clone(),
                client_secret: SecretString::new(cfg.take_secret("admission")?),
                ..AdmissionConfig::disabled()
            },
            cfg.directory_origin.clone(),
            auth_tls.clone(),
            core_tls,
        )
        .map_err(|_| anyhow!("admission"))?;
        let db = database::Db::initialize(&cfg, expiry, Some(&admission)).await?;
        let vault = Arc::new(Vault::new()?);
        let worker = outbox::worker(&mut cfg, &db, vault.clone(), auth_tls).await?;
        use crate::store::postgres::workflow_instance_repository::human_work_items::MaterialAuthority;
        let state = AppState {
            work_item_authority: MaterialAuthority::paired(None, None),
            pool: db.business.clone(),
            workflow_policy_actor_principal_id: None,
            query_service:
                crate::application::workflow_instance::query_service::WorkflowQueryService::new(
                    db.business.clone(),
                ),
            auth_verifier: jwks.clone(),
            provisioning_config: config.provisioning_config.clone(),
            auth_v1_canary_config: canary,
            admission_client: Some(admission),
            execution_control: config.execution_control.clone(),
        };
        Ok(Self {
            cfg,
            pin: std::sync::OnceLock::new(),
            db,
            vault,
            jwks,
            app: crate::http::router(state, &config),
            worker,
            expiry,
            response: Signer::new("RESPONSE")?,
            candidate: Signer::new("CANDIDATE")?,
            seal: Signer::new("SEAL")?,
            custodian: Signer::new("CHECKPOINT")?,
        })
    }
    fn ready(&self) -> Value {
        let mut ready = json!({"op":"ready","ok":true,"domainId":self.db.domain,"definitionVersionId":self.db.version,
 "transitionDefinitionIds":self.db.transitions,"executionClass":"BUSINESS","catalog":self.db.catalog,"policyVersion":"1",
 "svcKeys":{"RESPONSE":self.response.public(),"CANDIDATE":self.candidate.public(),"SEAL":self.seal.public()}});
        if self.cfg.serial() {
            ready["fixture"] = json!(if self.cfg.fixture == serial::Fixture::AuthorReview {
                "AuthorReview"
            } else {
                "SerialFive"
            });
            ready["definitionDigest"] = json!(self.db.definition_digest);
            if self.cfg.fixture == serial::Fixture::AuthorReview {
                ready["definitionKey"] = json!(self.db.definition_key);
            }
        }
        ready
    }
    fn root(&self, instance: Uuid) -> Value {
        json!([self.cfg.tenant_id, self.cfg.environment_id, instance, "1"])
    }
}
pub(crate) use outbox::Delivery;
mod verify;
