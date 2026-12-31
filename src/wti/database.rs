//! Bootstrap only from an empty PG16 data directory. No DATABASE_URL,
//! reattachment, TCP database listener, seeded instance or imported history.
use super::*;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempDir;

#[path = "pg16_lab.rs"]
mod pg16_lab;

struct Cluster {
    dir: TempDir,
    bin: PathBuf,
    lab: bool,
}
impl Cluster {
    fn tool(&self, name: &str) -> Command {
        let mut c = Command::new(self.bin.join(name));
        c.env_clear()
            .env("LC_ALL", "C")
            .current_dir(self.dir.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c
    }
    fn start() -> Result<Self> {
        if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--isolated-pg16")) {
            let dir = tempfile::Builder::new()
                .prefix("wti-svc-")
                .tempdir_in("/tmp")?;
            let cluster = Self {
                dir,
                bin: PathBuf::new(),
                lab: true,
            };
            pg16_lab::start(cluster.dir.path())?;
            return Ok(cluster);
        }
        let bin = [
            "/opt/homebrew/opt/postgresql@16/bin",
            "/usr/lib/postgresql/16/bin",
            "/usr/local/opt/postgresql@16/bin",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|b| b.join("postgres").is_file())
        .context("PG16")?;
        let cluster = Self {
            dir: tempfile::Builder::new()
                .prefix("wti-svc-")
                .tempdir_in("/tmp")?,
            bin,
            lab: false,
        };
        ensure!(
            cluster
                .tool("initdb")
                .args([
                    "-D",
                    "data",
                    "-U",
                    "wti_setup",
                    "-E",
                    "UTF8",
                    "--locale=C",
                    "--auth-local=trust",
                    "--auth-host=reject"
                ])
                .status()?
                .success(),
            "initdb"
        );
        ensure!(cluster.tool("pg_ctl").args(["-D","data","-w","-t","15","-o",
   &format!("-c listen_addresses='' -k {} -c unix_socket_permissions=0700 -c log_min_messages=panic -c log_statement=none -c log_min_error_statement=panic",cluster.dir.path().display()),"start"]).status()?.success(),"start PG16");
        Ok(cluster)
    }
    async fn pool(&self, actor: &str) -> Result<PgPool> {
        let options = PgConnectOptions::new_without_pgpass()
            .host("localhost")
            .socket(self.dir.path())
            .port(5432)
            .database("postgres")
            .username(actor)
            .ssl_mode(PgSslMode::Disable);
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(3))
            .connect_with(options)
            .await?;
        let valid:bool=sqlx::query_scalar("SELECT current_user=$1 AND inet_server_addr() IS NULL AND current_setting('server_version_num')::int/10000=16 AND NOT pg_is_in_recovery()")
   .bind(actor).fetch_one(&pool).await?;
        ensure!(valid);
        Ok(pool)
    }
}
impl Drop for Cluster {
    fn drop(&mut self) {
        if self.lab {
            let _ = pg16_lab::stop(self.dir.path());
            return;
        }
        if self.dir.path().join("data/postmaster.pid").exists() {
            let _ = self
                .tool("pg_ctl")
                .args(["-D", "data", "-w", "-t", "15", "-m", "fast", "stop"])
                .status();
        }
    }
}
pub(super) struct Db {
    pub business: PgPool,
    pub worker: PgPool,
    pub append: PgPool,
    pub peer: PgPool,
    pub reader: PgPool,
    pub verify: PgPool,
    pub custody: PgPool,
    pub domain: Uuid,
    pub version: Uuid,
    pub transitions: Vec<Uuid>,
    pub definition_digest: Option<String>,
    pub definition_key: Option<String>,
    pub catalog: Value,
    pub trigger_digest: String,
    _cluster: Cluster,
}
pub const PRODUCERS: &[(&str, &[&str])] = &[
    (
        "ingress",
        &[
            "SVC_INGRESS",
            "SVC_RESPONSE",
            "SVC_DISPATCH_READ",
            "SVC_DECISION",
        ],
    ),
    (
        "runtime",
        &["SVC_EVENT", "SVC_VISIT", "SVC_SUBMISSION", "SVC_ACTIVATION"],
    ),
    ("outbox", &["SVC_OUTBOX"]),
    ("checkpoint", &["SVC_CHECKPOINT"]),
    ("recovery", &["SVC_DECISION"]),
];
impl Db {
    pub(super) fn checked_stop(&mut self) -> Result<()> {
        if self._cluster.lab {
            pg16_lab::stop(self._cluster.dir.path())?;
            self._cluster.lab = false;
        }
        Ok(())
    }

    pub(super) fn verify_cluster(&self) -> Result<()> {
        if self._cluster.lab {
            pg16_lab::verify(self._cluster.dir.path())?;
        }
        Ok(())
    }

    /// A stop is durable even when the hold cannot be reconciled. Record
    /// completion only after taking the exclusive barrier and proving drain.
    pub async fn revoke(&self) -> Result<Value> {
        sqlx::query("UPDATE wti.policy SET stopped=true WHERE NOT stopped")
            .execute(&self.custody)
            .await?;
        let mut tx = self.custody.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(471149)")
            .execute(&mut *tx)
            .await?;
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM wti.hold h LEFT JOIN wti.release r USING(id)
           WHERE r.id IS NULL OR r.outcome='UNKNOWN')",
        )
        .fetch_one(&mut *tx)
        .await?;
        ensure!(!pending, "CUT_UNSTABLE");
        let _:i64=sqlx::query_scalar(
          "UPDATE wti.policy SET revoked_at=coalesce(revoked_at,(extract(epoch FROM clock_timestamp())*1000)::bigint)
           WHERE stopped RETURNING revoked_at")
          .fetch_one(&mut *tx).await?;
        tx.commit().await?;
        Ok(json!({"isolated":true,"inFlight":0}))
    }
    #[cfg(test)]
    pub async fn new(cfg: &Boot, expiry: i64) -> Result<Self> {
        Self::initialize(cfg, expiry, None).await
    }

    pub async fn initialize(
        cfg: &Boot,
        expiry: i64,
        admission: Option<&crate::auth::admission::AdmissionClient>,
    ) -> Result<Self> {
        let cluster = Cluster::start()?;
        let admin = cluster.pool("wti_setup").await?;
        let migrator =
            sqlx::migrate::Migrator::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations"))
                .await?;
        storage::review_sources(&migrator)?;
        migrator.run(&admin).await?;
        let mut tx = admin.begin().await?;
        storage::applied(&mut tx).await?;
        let domain = Uuid::new_v4();
        let version = Uuid::new_v4();
        let transitions = seed(&mut tx, cfg, domain, version).await?;
        let definition_digest = if cfg.serial() {
            // Only the private setup connection exists at this point. Leave
            // the draft inert until native graph and identity admission pass.
            tx.commit().await?;
            let published =
                serial::publish(&admin, cfg, version, admission.context("admission")?).await?;
            tx = admin.begin().await?;
            Some(published)
        } else {
            None
        };
        let definition_key = match &definition_digest {
            Some(digest) => Some(serial::published_key(&mut tx, domain, version, digest).await?),
            None => None,
        };
        sqlx::raw_sql(include_str!("schema.sql"))
            .execute(&mut *tx)
            .await?;
        let trigger_digest = storage::inspect(&mut tx).await?;
        let mut producers = vec![];
        for (role, kinds) in PRODUCERS {
            let stream = format!("svc-{domain}-{role}");
            sqlx::query("INSERT INTO wti.head(stream) VALUES($1)")
                .bind(&stream)
                .execute(&mut *tx)
                .await?;
            producers.push(json!({"routeId":format!("svc/isolated/v1/{role}"),"streamId":stream,"writerEpoch":"1","allowedFactKinds":kinds}));
        }
        let catalog = json!({"version":"1","sourceVersion":storage::SOURCE_VERSION,"policyVersion":"1","producers":producers});
        sqlx::query("INSERT INTO wti.policy(domain_id,version_id,actor,scope_digest,catalog,valid_until,
    principal_scope,field_classes,permissions,policy_version,valid_from,verifier,verifier_permissions,rule_version)
    VALUES($1,$2,$3,$4,$5,$6,$7,ARRAY['CONTROLLED'],ARRAY['projection','raw'],1,$8,'wti_verify',ARRAY['verify'],1)")
    .bind(domain).bind(version).bind(cfg.clients["source"].principal_id).bind(hash(&cfg.scope())?).bind(&catalog).bind(expiry).bind(cfg.scope()).bind(now()).execute(&mut *tx).await?;
        tx.commit().await?;
        admin.close().await;
        Ok(Self {
            business: cluster.pool("wti_business").await?,
            worker: cluster.pool("wti_worker").await?,
            append: cluster.pool("wti_append").await?,
            reader: cluster.pool("wti_reader").await?,
            verify: cluster.pool("wti_verify").await?,
            peer: cluster.pool("wti_peer").await?,
            custody: cluster.pool("wti_custodian").await?,
            domain,
            version,
            transitions,
            definition_digest,
            definition_key,
            catalog,
            trigger_digest,
            _cluster: cluster,
        })
    }
    pub fn stream(&self, role: &str) -> String {
        format!("svc-{}-{role}", self.domain)
    }
    pub async fn instance(&self) -> Result<Uuid> {
        Ok(sqlx::query_scalar("SELECT instance FROM wti.policy")
            .fetch_one(&self.verify)
            .await?)
    }
}
async fn seed(
    tx: &mut Transaction<'_, Postgres>,
    cfg: &Boot,
    domain: Uuid,
    version: Uuid,
) -> Result<Vec<Uuid>> {
    let def = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO domains(domain_id,domain_key,display_name) VALUES ($1,'isolated','Isolated')",
    )
    .bind(domain)
    .execute(&mut **tx)
    .await?;
    for name in ["source", "creator", "scheduler"]
        .into_iter()
        .chain(cfg.assignees().iter().copied())
    {
        let Some(c) = cfg.clients.get(name) else {
            continue;
        };
        let actor = c.principal_id;
        sqlx::query("INSERT INTO principals(principal_id,principal_type,display_name) VALUES ($1,'AGENT',$2)").bind(actor).bind(name).execute(&mut **tx).await?;
        if name == "scheduler" {
            sqlx::query("INSERT INTO global_role_bindings(binding_id,principal_id,role_key) VALUES(gen_random_uuid(),$1,'GLOBAL_SCHEDULER_READ')").bind(actor).execute(&mut **tx).await?;
        } else {
            sqlx::query("INSERT INTO domain_role_bindings(binding_id,domain_id,principal_id,role_key) VALUES(gen_random_uuid(),$1,$2,$3)")
      .bind(domain).bind(actor).bind(if name=="source"{"DOMAIN_OWNER"}else{"DOMAIN_MEMBER"}).execute(&mut **tx).await?;
        }
    }
    sqlx::query("INSERT INTO workflow_definitions(workflow_definition_id,domain_id,definition_key,display_name) VALUES($1,$2,'isolated-wti','Isolated')")
 .bind(def).bind(domain).execute(&mut **tx).await?;
    sqlx::query("INSERT INTO workflow_definition_versions(definition_version_id,workflow_definition_id,version_number,version_status,semantic_model_version)
 VALUES($1,$2,1,'DRAFT',3)").bind(version).bind(def).execute(&mut **tx).await?;
    let mut nodes = vec![];
    let mut transitions = vec![];
    for (i, name) in cfg.task_owners().iter().copied().enumerate() {
        let c = cfg.clients.get(name).context("missing task assignee")?;
        let key = if cfg.serial() { serial::NODES[i] } else { name };
        let node = Uuid::new_v4();
        sqlx::query("INSERT INTO workflow_node_definitions(node_id,definition_version_id,node_key,display_name,order_index,node_type,assignee_ref_type,fixed_principal_id,metadata)
  VALUES($1,$2,$3,$3,$4,'TASK','FIXED_PRINCIPAL',$5,$6)").bind(node).bind(version).bind(key).bind(nodes.len() as i32)
            .bind(c.principal_id).bind(cfg.task_metadata(key)).execute(&mut **tx).await?;
        nodes.push(node);
    }
    let terminal = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_node_definitions(node_id,definition_version_id,node_key,display_name,order_index,node_type)
 VALUES($1,$2,$4,$5,$3,'TERMINAL')").bind(terminal).bind(version).bind(nodes.len() as i32)
        .bind(if cfg.serial() {"checked"} else {"done"}).bind(if cfg.serial() {"Checked"} else {"Done"}).execute(&mut **tx).await?;
    nodes.push(terminal);
    for (i, pair) in nodes.windows(2).enumerate() {
        let edge = Uuid::new_v4();
        sqlx::query("INSERT INTO workflow_transition_definitions(transition_id,definition_version_id,transition_key,display_name,source_node_id,target_node_id,transition_effect)
  VALUES ($1,$2,$3,$3,$4,$5,'ADVANCE')").bind(edge).bind(version).bind(format!("advance-{}",i+1)).bind(pair[0]).bind(pair[1]).execute(&mut **tx).await?;
        sqlx::query("UPDATE workflow_node_definitions SET primary_advance_transition_id=$1 WHERE node_id=$2").bind(edge).bind(pair[0]).execute(&mut **tx).await?;
        transitions.push(edge);
    }
    if cfg.serial() {
        serial::branches(tx, version, &nodes, &mut transitions).await?;
    } else {
        sqlx::query("UPDATE workflow_definition_versions SET version_status='PUBLISHED' WHERE definition_version_id=$1").bind(version).execute(&mut **tx).await?;
    }
    Ok(transitions)
}

#[cfg(test)]
pub(super) fn fixture() -> Boot {
    let mut clients = BTreeMap::new();
    for role in [
        "reader",
        "source",
        "assignee",
        "assignee2",
        "creator",
        "scheduler",
        "forum",
        "kick",
        "admission",
    ] {
        clients.insert(
            role.to_string(),
            Client {
                agent_id: Some(format!("agt_{role}")),
                client_id: format!("mc_{role}"),
                principal_id: Uuid::new_v4(),
                secret: None,
            },
        );
    }
    let r = clients["reader"].principal_id;
    let c = clients.get_mut("source").unwrap();
    c.principal_id = r;
    c.agent_id = Some("agt_reader".into());
    Boot {
        op: "boot".into(),
        fixture: serial::Fixture::default(),
        transport_case: retry::TransportCase::default(),
        parent_pid: 0,
        clients,
        core_keys: BTreeMap::new(),
        tenant_id: id(),
        environment_id: id(),
        auth_epoch: id(),
        purpose: "debug".into(),
        recipient: id(),
        channel_id: id(),
        run_id: id(),
        origin: String::new(),
        directory_origin: String::new(),
        core_origin: String::new(),
        ca_file: String::new(),
        core_ca_file: String::new(),
        issuer: String::new(),
        jwks_url: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn fresh_domain_and_unregistered_writer() -> Result<()> {
        let cfg = fixture();
        let db = Db::new(&cfg, now() + 60000).await?;
        let streams: i64 = sqlx::query_scalar("SELECT count(*) FROM wti.head")
            .fetch_one(&db.verify)
            .await?;
        assert_eq!(streams, 5);
        assert!(sqlx::query("SELECT * FROM wti.head")
            .execute(&db.business)
            .await
            .is_err());
        assert!(sqlx::query("UPDATE domains SET enabled=false")
            .execute(&db.business)
            .await
            .is_err());
        assert!(sqlx::query("INSERT INTO workflow_security_audits(audit_id,principal_id,action) VALUES(gen_random_uuid(),$1,'illegal')")
    .bind(cfg.clients["creator"].principal_id).execute(&db.business).await.is_err());
        assert!(sqlx::query("SELECT * FROM workflow_security_audits")
            .execute(&db.reader)
            .await
            .is_err());
        assert!(sqlx::query("SELECT * FROM wti.member")
            .execute(&db.peer)
            .await
            .is_err());
        Ok(())
    }
}

#[cfg(test)]
#[path = "database_tests.rs"]
mod checks;
