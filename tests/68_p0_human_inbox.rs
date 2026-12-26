//! Independent black-box acceptance of CTR/ACC-HIA-001..005. Run only with
//! the disposable cluster launcher. All commands/readers exercise actual TCP
//! HTTP. SQL seeds published reference data, witnesses, and time passage.
//! Expected keys come from the issuing transactions, never from inbox reads.
//! The confirmation/JWKS fixtures follow tests/49_assistance_decision_handoff_v1.
mod common;
#[allow(dead_code)]
#[path = "m5_assistance/source.rs"]
mod source;
use chrono::Utc;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::BTreeMap;
use svc_workflow::application::provisioning::ProvisioningConfig;
use svc_workflow::auth::{AuthV1CanaryConfig, JwksConfig};
use svc_workflow::http::{self, AppState, ExecutionControlConfig, HttpConfig};
use svc_workflow::store::postgres::decision_handoff::{
    compute_answer_digest, compute_question_draft_digest, QuestionDraft,
};
use svc_workflow::timer_reconciler::{run_once, TimerReconcilerConfig};
use uuid::Uuid;

fn sign_decision_human_token(kp: &common::RsaTestKeyPair, human_id: Uuid, scope: &str) -> String {
    let now = Utc::now().timestamp() as usize;
    let claims = json!({
        "iss": "auth-service",
        "sub": human_id.to_string(),
        "aud": "svc-workflow",
        "principal_type": "human",
        "client_id": "personal-workbench-client",
        "token_use": "workflow_decision_human",
        "type": "access",
        "version": "v1",
        "scope": scope,
        "jti": format!("wdh-{}", Uuid::new_v4()),
        "iat": now,
        "nbf": now,
        "exp": now + 300,
    });
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(kp.kid.clone());
    encode(
        &header,
        &claims,
        &EncodingKey::from_rsa_pem(kp.private_key_pem.as_bytes()).unwrap(),
    )
    .unwrap()
}

#[allow(clippy::too_many_arguments)]
fn sign_confirmation_proof(
    kp: &common::RsaTestKeyPair,
    human_id: Uuid,
    domain_id: Uuid,
    instance_id: Uuid,
    visit_id: Uuid,
    case_id: Uuid,
    question_id: Uuid,
    source_revision: i32,
    request_id: Uuid,
    answer_digest: &str,
    source_message_id: &str,
    channel: &str,
) -> String {
    let now = Utc::now().timestamp() as usize;
    let claims = json!({
        "iss": "auth-service",
        "sub": human_id.to_string(),
        "aud": "svc-workflow",
        "principal_type": "human",
        "token_use": "decision_confirmation",
        "type": "decision_confirmation",
        "version": "v1",
        "jti": format!("dcf-{}", Uuid::new_v4()),
        "domain_id": domain_id.to_string(),
        "workflow_instance_id": instance_id.to_string(),
        "node_visit_id": visit_id.to_string(),
        "assistance_case_id": case_id.to_string(),
        "question_id": question_id.to_string(),
        "source_revision": source_revision,
        "request_id": request_id.to_string(),
        "answer_digest": answer_digest,
        "source_message_id": source_message_id,
        "channel": channel,
        "iat": now,
        "nbf": now,
        "exp": now + 120,
    });
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(kp.kid.clone());
    let jws = encode(
        &header,
        &claims,
        &EncodingKey::from_rsa_pem(kp.private_key_pem.as_bytes()).unwrap(),
    )
    .unwrap();
    format!("v1.jws.{jws}")
}

fn build_app(pool: sqlx::PgPool, jwks_url: String) -> axum::Router {
    let config = HttpConfig {
        admission: common::admitting_config(),
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        request_body_max_bytes: 1_048_576,
        request_timeout_seconds: 30,
        jwks_config: JwksConfig {
            jwks_url: jwks_url.clone(),
            issuer: "auth-service".to_string(),
            audience: "svc-workflow".to_string(),
            cache_ttl_secs: 300,
            http_timeout_secs: 5,
            max_stale_secs: 600,
            clock_skew_seconds: 60,
        },
        provisioning_config: ProvisioningConfig::new(Vec::new()),
        execution_control: ExecutionControlConfig {
            max_returns_per_edge: 3,
            max_assistance_per_node: 5,
        },
        auth_v1_canary_config: AuthV1CanaryConfig {
            enabled: true,
            write_enabled: true,
            allowed_client_id: String::new(),
            allowed_sub: String::new(),
            allowed_delegating_sub: String::new(),
            jwks_url,
            issuer: "auth-service".to_string(),
            audience: "svc-workflow".to_string(),
            cache_ttl_secs: 300,
            http_timeout_secs: 5,
            max_stale_secs: 600,
            clock_skew_seconds: 60,
        },
    };
    let state = AppState::new(pool, &config);
    http::router(state, &config)
}

const LIST: &str = "/human-inbox/actionable-items";
const CASES: &str = "/assistance-cases";
const INST: &str = "/workflow-instances";
const SENTINEL: &str = "never-return-raw-request";
fn id(v: &Value, field: &str) -> Uuid {
    Uuid::parse_str(v[field].as_str().expect(field)).unwrap()
}
fn uid() -> Uuid {
    Uuid::new_v4()
}
fn owner_key() -> String {
    format!("p0-{}", uid().simple())
}
fn items(v: &Value) -> &[Value] {
    v["items"].as_array().expect("items array")
}
fn proof(name: &str, facts: Value) {
    println!("HIA_EVIDENCE {}", json!({"name":name,"facts":facts}));
}
fn ok(result: (u16, Value), expected: u16) -> Value {
    let (status, body) = result;
    assert_eq!(
        status, expected,
        "status mismatch: error code {}",
        body["error"]["code"]
    );
    body
}
#[derive(Clone, Copy)]
struct Visit {
    w: Uuid,
    v: Uuid,
    edge: Uuid,
}
struct Server {
    addr: String,
    task: tokio::task::JoinHandle<()>,
    client: reqwest::Client,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort()
    }
}
impl Server {
    async fn start(pool: &PgPool, keys: &common::MockJwksServer) -> Self {
        let app = build_app(pool.clone(), keys.url.clone());
        let socket = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = format!("http://{}/internal/v1", socket.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap();
        Self { addr, task, client }
    }
    async fn http(&self, m: &str, path: &str, tok: &str, k: &str, b: Value) -> (u16, Value) {
        assert!(path.starts_with('/'));
        let mut req = self
            .client
            .request(m.parse().unwrap(), format!("{}{path}", self.addr));
        if !tok.is_empty() {
            req = req.bearer_auth(tok);
        }
        if !k.is_empty() {
            req = req.header("idempotency-key", k);
        }
        if !b.is_null() {
            req = req.json(&b);
        }
        let res = req.send().await.expect("local Svc HTTP");
        let status = res.status().as_u16();
        let bytes = res.bytes().await.unwrap();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        proof(
            "http",
            json!({"method":m,"path":path.split('?').next().unwrap(),"status":status}),
        );
        (status, value)
    }
    async fn read(&self, p: &str, t: &str) -> (u16, Value) {
        self.http("GET", p, t, "", Value::Null).await
    }
    async fn write(&self, m: &str, p: &str, t: &str, b: Value, n: u16) -> Value {
        ok(self.http(m, p, t, &owner_key(), b).await, n)
    }
}
async fn ephemeral() -> PgPool {
    // Reject missing isolation before any connection. No shared database fallback.
    let var = |s: &str| std::env::var(s).expect("use private test launcher");
    let port: u16 = var("HIA_PORT").parse().unwrap();
    assert!(port >= 1024 && port != 5432);
    let root = std::path::PathBuf::from(var("HIA_PRIVATE_PGDATA"));
    assert!(root.is_absolute() && root.ends_with("pgdata"));
    assert!(root.join("postmaster.pid").exists());
    assert_eq!(
        std::path::PathBuf::from(var("HOME")),
        root.parent().unwrap().join("home")
    );
    let secret = var("HIA_TEMP_PASSWORD");
    assert!(secret.len() == 64 && secret.bytes().all(|x| x.is_ascii_hexdigit()));
    let base = format!("postgres://hia_test:{secret}@127.0.0.1:{port}");
    assert!(var("TEST_DATABASE_URL") == format!("{base}/postgres"));
    let admin = PgPool::connect(&var("TEST_DATABASE_URL"))
        .await
        .expect("private db");
    let (dir, current): (String, i32) =
        sqlx::query_as("SELECT current_setting('data_directory'),inet_server_port()")
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(std::path::PathBuf::from(dir), root);
    assert_eq!(current, port as i32);
    let db = format!("hia_{}", uid().simple());
    sqlx::query(&format!("CREATE DATABASE {db}"))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let pool = PgPool::connect(&format!("{base}/{db}")).await.unwrap();
    let migrator = sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap();
    migrator.run(&pool).await.unwrap();
    let migrations: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations WHERE success")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(migrations, migrator.iter().count() as i64);
    proof(
        "isolated",
        json!({"migrations":migrations,"pg_port":port,"data_directory_verified":true}),
    );
    pool
}
struct Fixture {
    pool: PgPool,
    keys: common::MockJwksServer,
    s: Server,
    domain: Uuid,
    a: Uuid,
    b: Uuid,
    owner: Uuid,
    creator: Uuid,
    clock: Uuid,
    ta: String,
    tb: String,
    to: String,
    tc: String,
    ts: String,
}
impl Fixture {
    async fn start(managed: bool) -> Self {
        let pool = ephemeral().await;
        let keys = common::MockJwksServer::start().await;
        let s = Server::start(&pool, &keys).await;
        let (a, domain) = common::seed_principal_and_domain(&pool).await;
        let b = uid();
        sqlx::query(
            "INSERT INTO principals (principal_id,principal_type,display_name,enabled)
            VALUES ($1,'HUMAN','Second reader',TRUE)",
        )
        .bind(b)
        .execute(&pool)
        .await
        .unwrap();
        let owner = common::seed_second_principal(&pool).await;
        common::seed_domain_owner(&pool, domain, owner).await;
        let creator = common::seed_domain_member(&pool, domain, true).await;
        let clock = common::seed_second_principal(&pool).await;
        sqlx::query(
            "INSERT INTO global_role_bindings (binding_id,principal_id,role_key,enabled)
            VALUES ($1,$2,'GLOBAL_SCHEDULER_READ',TRUE)",
        )
        .bind(uid())
        .bind(clock)
        .execute(&pool)
        .await
        .unwrap();
        let human = |x| {
            sign_decision_human_token(
                &keys.key_pair,
                x,
                "workflow.decision.answer workflow.decision.read",
            )
        };
        let agent = |x| {
            common::v1_token(
                x,
                "workflow.execute workflow.read",
                "p0-test",
                300,
                &keys.key_pair,
            )
        };
        let (ta, tb, to, tc, ts) = (
            human(a),
            human(b),
            agent(owner),
            agent(creator),
            agent(clock),
        );
        let f = Self {
            pool,
            keys,
            s,
            domain,
            a,
            b,
            owner,
            creator,
            clock,
            ta,
            tb,
            to,
            tc,
            ts,
        };
        if managed {
            f.s.write(
                "PUT",
                &format!("/domains/{domain}/decision-cohort"),
                &f.to,
                json!({"enabled":true}),
                200,
            )
            .await;
        }
        for h in [a, b] {
            assert_eq!(f.designate(h, true).await, 1);
        }
        f
    }
    async fn designate(&self, h: Uuid, active: bool) -> i64 {
        let val = self
            .s
            .write(
                "PUT",
                &format!("/domains/{}/decision-designations", self.domain),
                &self.to,
                json!({"humanPrincipalId":h,"active":active}),
                200,
            )
            .await;
        val["designationEpoch"].as_i64().unwrap()
    }
    fn sign(&self, h: Uuid) -> Value {
        json!({"human_inbox":{"admission":"signoff","human_principal_id":h,
        "designation_epoch":1,"title":"Acceptance sheet","prompt":"Confirm the original checklist"}})
    }
    fn emergency(&self, h: Uuid) -> Value {
        json!({"sla_seconds":3600,"human_inbox":{"admission":"emergency",
        "human_principal_id":h,"designation_epoch":1,"fault_domain":"storage"}})
    }
    async fn publish(&self, meta: Value) -> (Uuid, Uuid) {
        let (d, ver, node, done, tid) = (uid(), uid(), uid(), uid(), uid());
        let p = &self.pool;
        sqlx::query("INSERT INTO workflow_definitions(workflow_definition_id,domain_id,definition_key,display_name)
            VALUES ($1,$2,$3,'Acceptance flow')").bind(d).bind(self.domain)
            .bind(format!("p0_{}",d.simple())).execute(p).await.unwrap();
        sqlx::query("INSERT INTO workflow_definition_versions(definition_version_id,workflow_definition_id,
            version_number,version_status,semantic_model_version,metadata) VALUES ($1,$2,1,'DRAFT',3,'{}')")
            .bind(ver).bind(d).execute(p).await.unwrap();
        sqlx::query("INSERT INTO workflow_node_definitions(node_id,definition_version_id,node_key,display_name,
            order_index,node_type,assignee_ref_type,instructions,metadata) VALUES
            ($1,$2,'check','Check sample',0,'TASK','WORKFLOW_CREATOR','Review sample',$3),
            ($4,$2,'finish','Finish',1,'TERMINAL',NULL,NULL,'{}')")
            .bind(node).bind(ver).bind(meta).bind(done).execute(p).await.unwrap();
        sqlx::query(
            "INSERT INTO workflow_transition_definitions(transition_id,definition_version_id,
            transition_key,display_name,source_node_id,target_node_id,transition_effect)
            VALUES ($1,$2,'verified','Confirm sample',$3,$4,'ADVANCE')",
        )
        .bind(tid)
        .bind(ver)
        .bind(node)
        .bind(done)
        .execute(p)
        .await
        .unwrap();
        sqlx::query("UPDATE workflow_node_definitions SET primary_advance_transition_id=$1 WHERE node_id=$2")
            .bind(tid).bind(node).execute(p).await.unwrap();
        sqlx::query("UPDATE workflow_definition_versions SET version_status='PUBLISHED' WHERE definition_version_id=$1")
            .bind(ver).execute(p).await.unwrap();
        (ver, tid)
    }
    async fn create(&self, (ver, edge): (Uuid, Uuid)) -> Visit {
        let r = self
            .s
            .write(
                "POST",
                INST,
                &self.tc,
                json!({"domainId":self.domain,"definitionVersionId":ver,
            "metadata":{"title":"Synthetic fixture","human_inbox":self.sign(self.b)["human_inbox"]},
            "contextPayload":{"title":"Synthetic fixture"}}),
                201,
            )
            .await;
        assert_eq!(r["workflowStateVersion"], 1);
        Visit {
            w: id(&r, "workflowInstanceId"),
            v: id(&r, "currentNodeVisitId"),
            edge,
        }
    }
    async fn visit(&self, meta: Value) -> Visit {
        self.create(self.publish(meta).await).await
    }
    fn request(&self, x: Visit, n: i32) -> Value {
        json!({"currentNodeVisitId":x.v,"expectedWorkflowStateVersion":n,
        "request":{"message":SENTINEL,"supportingPayload":{"fault_domain":"storage","human_required":true,
        "human_inbox":self.emergency(self.b)["human_inbox"],"options":[{"label":"Ignore this"}]}}})
    }
    async fn open(&self, x: Visit, n: i32) -> Uuid {
        let body = self
            .s
            .write(
                "POST",
                &format!("{INST}/{w}{CASES}", w = x.w),
                &self.tc,
                self.request(x, n),
                201,
            )
            .await;
        assert_eq!(body["workflowStateVersion"], n + 1);
        assert_eq!(body["status"], "OWNER_PENDING");
        id(&body, "assistanceCaseId")
    }
    async fn close(&self, c: Uuid, n: i32) -> i32 {
        let r=self.s.write("POST",&format!("{CASES}/{c}/resolve"),&self.to,
            json!({"expectedWorkflowStateVersion":n,"resolution":{"message":"Original operator completed repair"}}),200).await;
        assert_eq!(r["workflowStateVersion"], n + 1);
        n + 1
    }
    async fn owner_sees(&self, c: Uuid, t: &str, status: &str) {
        let out = ok(
            self.s
                .read(&format!("{CASES}/owner-inbox?limit=100"), t)
                .await,
            200,
        );
        let row = items(&out)
            .iter()
            .find(|v| v["assistanceCaseId"] == json!(c))
            .expect("Owner lacks original case");
        assert_eq!(row["status"], status);
        let r = ok(self.s.read(&format!("{CASES}/{c}"), t).await, 200);
        assert_eq!(r["assistanceCaseId"], json!(c));
        assert_eq!(r["status"], status);
    }
    async fn count(&self, x: Visit) -> (i64, i64, i64) {
        sqlx::query_as("SELECT (SELECT count(*) FROM workflow_assistance_cases WHERE workflow_instance_id=$1),
            (SELECT count(*) FROM workflow_decision_questions WHERE workflow_instance_id=$1),
            (SELECT count(*) FROM workflow_events WHERE workflow_instance_id=$1 AND event_type='ASSISTANCE_REQUESTED')")
            .bind(x.w).fetch_one(&self.pool).await.unwrap()
    }
    async fn due(&self, x: Visit, c: Option<Uuid>) {
        let target = c
            .map(|z| format!("owner-assistance-sla:{z}"))
            .unwrap_or_else(|| format!("visit-step-sla:{}", x.v));
        assert_eq!(sqlx::query("UPDATE workflow_timers SET next_fire_at=clock_timestamp()-interval '1 minute',
            hard_deadline_at=clock_timestamp()-interval '1 minute' WHERE workflow_instance_id=$1 AND node_visit_id=$2
            AND target_key=$3 AND state='ARMED'").bind(x.w).bind(x.v).bind(&target).execute(&self.pool).await.unwrap().rows_affected(),1);
    }
    async fn reconcile(&self, n: usize) {
        let mut config = TimerReconcilerConfig::from_env();
        config.enabled = true;
        let stats = run_once(&self.pool, &config).await;
        assert_eq!(
            (stats.claimed, stats.fired, stats.failures),
            (n, n, 0),
            "timer stats {stats:?}"
        );
        assert_eq!(run_once(&self.pool, &config).await.claimed, 0);
        proof("reconcile", json!({"claimed":n,"fired":n,"replay":0}));
    }
}
#[tokio::test]
#[ignore = "requires disposable local PostgreSQL 16 via isolated P0 launcher"]
async fn p0_fixture_http() {
    let f = Fixture::start(false).await;
    let x = f.visit(f.emergency(f.a)).await;
    let c = f.open(x, 1).await;
    f.owner_sees(c, &f.to, "OWNER_PENDING").await;
    assert_eq!(f.count(x).await, (1, 0, 1));
    let next = f.close(c, 2).await;
    let second = f.open(x, next).await;
    assert_ne!(c, second);
    assert_eq!(f.count(x).await, (2, 0, 2));
    proof(
        "verified_http_setup",
        json!({"instance":x.w,"visit":x.v,"first":c,"second":second}),
    );
}

// Independent oracle. No lookups of a candidate inbox, SQL view, or projection.
#[derive(Clone, Copy)]
struct Want {
    x: Visit,
    case: Option<Uuid>,
    q: Option<(Uuid, i32)>,
    tag: &'static str,
    version: i32,
}
impl Want {
    fn creator(x: Visit, n: i32) -> Self {
        Self {
            x,
            case: None,
            q: None,
            tag: "creator",
            version: n,
        }
    }
    fn nav(x: Visit, c: Uuid, tag: &'static str, n: i32) -> Self {
        Self {
            x,
            case: Some(c),
            q: None,
            tag,
            version: n,
        }
    }
    fn decision(x: Visit, c: Uuid, q: Uuid, rev: i32) -> Self {
        Self {
            x,
            case: Some(c),
            q: Some((q, rev)),
            tag: "decision",
            version: 3,
        }
    }
    fn key(self) -> String {
        match self.tag {
            "creator" => format!("human-gate:{}", self.x.v),
            "decision" => format!("question:{}", self.q.unwrap().0),
            _ => format!("{}:{}", self.tag, self.case.unwrap()),
        }
    }
    fn check(&self, v: &Value, d: Uuid) {
        assert_eq!(v["admission"], self.tag);
        assert_eq!(v["item_key"], self.key());
        assert_eq!(v["workflow_instance_id"], json!(self.x.w));
        assert_eq!(v["node_visit_id"], json!(self.x.v));
        assert_eq!(v["domain_id"], json!(d));
        assert_eq!(v["workflow_state_version"], self.version);
        assert_eq!(v["assistance_case_id"], json!(self.case));
        for k in ["title", "prompt"] {
            assert!(!v[k].as_str().unwrap().trim().is_empty());
        }
        assert!(!v.to_string().contains(SENTINEL));
        for k in [
            "metadata",
            "request_payload",
            "human_principal_id",
            "designation_epoch",
        ] {
            assert!(v.get(k).is_none(), "disclosed field {k}");
        }
        if self.tag != "emergency" {
            assert!(v["fault_domain"].is_null());
        }
        if self.tag != "decision" {
            assert!(v["question_id"].is_null() && v["source_revision"].is_null());
        }
        let opts = v["options"].as_array().unwrap();
        for o in opts {
            for k in ["option_id", "label", "consequence"] {
                assert!(!o[k].as_str().unwrap().trim().is_empty());
            }
        }
        match self.tag {
            "creator" => {
                assert_eq!(v["kind"], "HUMAN_GATE");
                assert_eq!(opts.len(), 1);
                assert_eq!(opts[0]["transition_definition_id"], json!(self.x.edge));
                assert_eq!(opts[0]["transition_effect"], "ADVANCE");
            }
            "signoff" => {
                assert!(opts.is_empty());
                assert_eq!(v["title"], "Acceptance sheet");
                assert_eq!(v["prompt"], "Confirm the original checklist");
            }
            "emergency" => {
                assert_eq!(v["kind"], "OWNER_PENDING_ESCALATED");
                assert!(opts.is_empty());
                assert_eq!(v["fault_domain"], "storage");
            }
            "decision" => {
                let (q, n) = self.q.unwrap();
                assert_eq!(v["question_id"], json!(q));
                assert_eq!(v["kind"], "HUMAN_REQUIRED");
                assert_eq!(v["source_revision"], n);
                assert_eq!(v["prompt"], format!("Approve sample revision {n}?"));
                assert_eq!(opts.len(), 2);
                assert_eq!(opts[0]["option_id"], "ok");
                assert_eq!(opts[1]["option_id"], "DECLINE");
                assert_eq!(v["evidence_summary"], refs(n));
            }
            _ => unreachable!(),
        }
    }
}
impl Fixture {
    fn url(&self) -> String {
        format!("{LIST}?domainId={}", self.domain)
    }
    async fn page(&self, t: &str, more: &str, status: u16) -> Value {
        ok(
            self.s.read(&format!("{}{more}", self.url()), t).await,
            status,
        )
    }
    async fn exact(&self, t: &str, expected: &[Want], limit: usize) -> String {
        let map: BTreeMap<_, _> = expected.iter().map(|r| (r.key(), r)).collect();
        assert_eq!(map.len(), expected.len());
        let keys = map.keys().cloned().collect::<Vec<_>>();
        let mut offset = 0;
        let mut snapshot = String::new();
        loop {
            let mut suffix = format!("&limit={limit}&offset={offset}");
            if offset > 0 {
                suffix.push_str(&format!("&snapshotId={snapshot}"));
            }
            let page = self.page(t, &suffix, 200).await;
            assert_eq!(page["schema_version"], "svc-workflow-actionable-items.v2");
            assert_eq!(page["total_items"], keys.len());
            let sig = page["snapshot_id"].as_str().unwrap();
            assert_eq!(sig.len(), 64);
            assert!(sig
                .bytes()
                .all(|x| x.is_ascii_hexdigit() && !x.is_ascii_uppercase()));
            if offset == 0 {
                snapshot = sig.to_owned();
            } else {
                assert_eq!(sig, snapshot);
            }
            let end = (offset + limit).min(keys.len());
            let rows = items(&page);
            assert_eq!(rows.len(), end - offset);
            for (k, row) in keys[offset..end].iter().zip(rows) {
                map[k].check(row, self.domain);
            }
            proof(
                "ordered_page",
                json!({"snapshot":snapshot,"independent_total":keys.len(),"offset":offset,
                "checked_keys":&keys[offset..end]}),
            );
            let next = page.get("next_offset").expect("explicit next_offset");
            if end == keys.len() {
                assert!(next.is_null());
                break;
            }
            assert_eq!(*next, end);
            offset = end;
        }
        snapshot
    }
    async fn restart(&mut self) {
        self.s = Server::start(&self.pool, &self.keys).await;
        proof(
            "new_http_router",
            json!({"same_database":true,"same_jwks":true}),
        );
    }
}
#[tokio::test]
#[ignore = "requires disposable local PostgreSQL 16 via isolated P0 launcher"]
async fn p0_dual_audience_creator_and_signatures() {
    let f = Fixture::start(true).await;
    let mut meta = f.sign(f.a);
    meta["human_gate"] = json!(true);
    meta["surface"] = json!("personal_workbench");
    let x = f.visit(meta).await;
    f.exact(&f.tc, &[Want::creator(x, 1)], 2).await;
    f.exact(&f.ta, &[], 2).await;
    let c = f.open(x, 1).await;
    let y = f.visit(f.sign(f.b)).await;
    let cy = f.open(y, 1).await;
    let z = f
        .visit(json!({"human_gate":"true","surface":"personal_workbench"}))
        .await;
    let cz = f.open(z, 1).await;
    let a = Want::nav(x, c, "signoff", 2);
    let b = Want::nav(y, cy, "signoff", 2);
    let creator = Want::creator(x, 2);
    f.exact(&f.ta, &[a], 2).await;
    f.exact(&f.tb, &[b], 2).await;
    f.exact(&f.tc, &[creator], 2).await;
    let no_domain = ok(f.s.read(LIST, &f.tc).await, 200);
    assert_eq!(items(&no_domain).len(), 1);
    creator.check(&items(&no_domain)[0], f.domain);
    for m in [&f.to, &f.ts] {
        f.exact(m, &[], 1).await;
    }
    let obo = |sub, act| {
        common::v1_obo_token(
            sub,
            act,
            "workflow.read",
            Some("p0-client"),
            300,
            &f.keys.key_pair,
        )
    };
    f.exact(&obo(f.creator, f.owner), &[creator], 1).await;
    f.exact(&obo(f.owner, f.creator), &[], 1).await;
    f.page("", "", 401).await;
    let low = common::v1_token(
        f.creator,
        "workflow.execute",
        "p0-client",
        300,
        &f.keys.key_pair,
    );
    f.page(&low, "", 403).await;
    let low = sign_decision_human_token(&f.keys.key_pair, f.a, "workflow.decision.answer");
    f.page(&low, "", 403).await;
    assert!([400, 403].contains(&f.s.read(LIST, &f.ta).await.0));
    let (_, other) = common::seed_principal_and_domain(&f.pool).await;
    ok(
        f.s.read(&format!("{LIST}?domainId={other}"), &f.ta).await,
        403,
    );
    assert!(matches!(
        f.s.read(&format!("{CASES}/owner-inbox"), &f.ta).await.0,
        401 | 403
    ));
    for (case, v) in [(c, x), (cy, y), (cz, z)] {
        f.owner_sees(case, &f.to, "OWNER_PENDING").await;
        assert_eq!(f.count(v).await, (1, 0, 1));
    }
    let old = f.exact(&f.ta, &[a], 1).await;
    f.designate(f.a, false).await;
    f.page(&f.ta, &format!("&offset=1&snapshotId={old}"), 403)
        .await;
    assert!(f.designate(f.a, true).await > 1);
    f.exact(&f.ta, &[], 1).await;
    f.exact(&f.tb, &[b], 1).await;
    f.exact(&f.tc, &[creator], 1).await;
    f.owner_sees(c, &f.to, "OWNER_PENDING").await;
    proof(
        "ACC-HIA-003",
        json!({"creator":creator.key(),"A":a.key(),"B":b.key(),"spoof_blocked":cz,"rebinding_restored_old":false}),
    );
}
#[tokio::test]
#[ignore = "requires disposable local PostgreSQL 16 via isolated P0 launcher"]
async fn p0_hr_per_case_twenty_and_equal_count_pages() {
    let mut f = Fixture::start(false).await;
    let d = f.publish(f.emergency(f.a)).await;
    let mut group = Vec::new();
    for _ in 0..20 {
        let x = f.create(d).await;
        let c = f.open(x, 1).await;
        group.push(Want::nav(x, c, "emergency", 2));
        f.due(x, Some(c)).await;
    }
    let x = group[0].x;
    let old = group[0].case.unwrap();
    f.exact(&f.ta, &[], 3).await; // ARMED alone isn't a settled deadline
    f.reconcile(20).await;
    for r in &group {
        assert_eq!(f.count(r.x).await, (1, 0, 1));
    }
    let cut = f.exact(&f.ta, &group, 3).await;
    f.exact(&f.tb, &[], 3).await;
    f.exact(&f.ts, &[], 3).await;
    f.page(&f.ta, "&limit=3&offset=3", 409).await;
    f.page(
        &f.ta,
        &format!("&offset=3&snapshotId={}", "0".repeat(64)),
        409,
    )
    .await;
    f.page(&f.ta, &format!("&offset=21&snapshotId={cut}"), 400)
        .await;
    f.restart().await;
    assert_eq!(cut, f.exact(&f.ta, &group, 7).await);
    let n = f.close(old, 2).await;
    group.remove(0);
    f.exact(&f.ta, &group, 5).await;
    let fresh = f.open(x, n).await;
    assert_ne!(fresh, old);
    f.due(x, None).await;
    f.reconcile(1).await;
    f.exact(&f.ta, &group, 4).await;
    f.owner_sees(fresh, &f.to, "OWNER_PENDING").await;
    assert_eq!(f.count(x).await, (2, 0, 2));
    f.due(x, Some(fresh)).await;
    f.reconcile(1).await;
    group.push(Want::nav(x, fresh, "emergency", 4));
    f.page(&f.ta, &format!("&limit=3&offset=3&snapshotId={cut}"), 409)
        .await;
    let second = f.exact(&f.ta, &group, 3).await;
    assert_ne!(cut, second);
    assert_eq!(f.count(x).await, (2, 0, 2));
    let suffix = format!("&limit=3&offset=3&snapshotId={second}");
    f.designate(f.a, false).await;
    f.page(&f.ta, &suffix, 403).await;
    assert!(f.designate(f.a, true).await > 1);
    f.exact(&f.ta, &[], 3).await;
    f.owner_sees(fresh, &f.to, "OWNER_PENDING").await;
    proof(
        "ACC-HIA-004/005",
        json!({"members":group.len(),"original":old,"replacement":fresh,"same_visit":x.v,"old_cut":cut,"new_cut":second}),
    );
}

fn refs(n: i32) -> Value {
    if n == 1 {
        json!([{"sourceType":"acceptance","id":"goal-v1"}])
    } else {
        json!([{"sourceType":"spec","id":"goal-v2"}])
    }
}
fn draft(h: Uuid, n: i32) -> Value {
    json!({"prompt":format!("Approve sample revision {n}?"),"recipientDesignationRef":h,
    "options":[{"optionId":"ok","label":"Accept","consequence":"Record signed checklist"},
        {"optionId":"DECLINE","label":"Decline","consequence":"Return original to owner"}]})
}
impl Fixture {
    async fn route(&self, c: Uuid, h: Uuid) -> Value {
        self.route_draft(c, h, draft(h, 1)).await
    }
    async fn route_draft(&self, c: Uuid, h: Uuid, choice: Value) -> Value {
        let body=self.s.write("PUT",&format!("{CASES}/{c}/decision-routing"),&self.to,
        json!({"expectedWorkflowStateVersion":2,"expectedDecisionRevision":0,"classification":"PERSONAL_DECISION",
        "evidenceRefs":refs(1),"disposition":{"kind":"PERSONAL_DECISION","responsiblePrincipalId":h},
        "questionDraft":choice}),200).await;
        assert_eq!(body["decisionRevision"], 1);
        let d: QuestionDraft = serde_json::from_value(choice).unwrap();
        let hash = compute_question_draft_digest(&d).unwrap();
        assert_eq!(body["questionDraftDigest"], hash);
        json!({"expectedWorkflowStateVersion":2,"escalation":{"message":"Need new human approval for sample",
            "supportingPayload":{"decisionRouting":{"decisionRevision":1,"questionDraftDigest":hash}}}})
    }
    async fn escalate(&self, x: Visit, c: Uuid, h: Uuid, command: Value) -> Uuid {
        let path = format!("{CASES}/{c}/escalate-to-human");
        let key = owner_key();
        let a = ok(
            self.s
                .http("POST", &path, &self.to, &key, command.clone())
                .await,
            200,
        );
        assert_eq!(a["status"], "HUMAN_REQUIRED");
        assert_eq!(
            ok(
                self.s.http("POST", &path, &self.to, &key, command).await,
                200
            ),
            a
        );
        // Independent question identity and authorization generation from real escalation/witness/receipt.
        let rows:Vec<(Uuid,i64)>=sqlx::query_as(
          "SELECT e.event_id,q.designation_epoch FROM workflow_events e
           JOIN workflow_decision_questions q ON q.question_id=e.event_id
           JOIN workflow_m5_escalation_witnesses w ON w.question_id=q.question_id
            AND w.command_id=e.command_id AND w.designation_epoch=q.designation_epoch
            AND w.assistance_case_id=q.assistance_case_id AND w.human_principal_id=q.designated_human_principal_id
           JOIN workflow_command_receipts r ON r.command_id=e.command_id AND r.principal_id=$4
           WHERE q.assistance_case_id=$1 AND q.workflow_instance_id=$2 AND q.node_visit_id=$3
            AND q.designated_human_principal_id=$5 AND q.resolution_due_at=q.escalation_at+interval '24 hours'")
            .bind(c).bind(x.w).bind(x.v).bind(self.owner).bind(h).fetch_all(&self.pool).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, 1);
        assert_eq!(self.count(x).await, (1, 1, 1));
        rows[0].0
    }
    async fn targeted(&self, t: &str) -> Vec<Value> {
        let page = ok(
            self.s
                .read(
                    &format!(
                        "{CASES}/decision-questions?domainId={}&limit=20",
                        self.domain
                    ),
                    t,
                )
                .await,
            200,
        );
        items(&page).to_owned()
    }
    fn answer(&self, x: Visit, c: Uuid, q: Uuid, n: i32, h: Uuid, valid: bool) -> (Uuid, Value) {
        let req = uid();
        let msg = format!("test-{req}");
        let text = "Review accepted";
        let digest = compute_answer_digest(
            self.domain,
            x.w,
            x.v,
            c,
            q,
            n,
            h,
            "CHOOSE",
            Some("ok"),
            text,
        )
        .unwrap();
        let proof = sign_confirmation_proof(
            &self.keys.key_pair,
            h,
            self.domain,
            x.w,
            x.v,
            c,
            q,
            n,
            req,
            if valid {
                digest.as_str()
            } else {
                "0000000000000000000000000000000000000000000000000000000000000000"
            },
            &msg,
            "personal_workbench",
        );
        (
            req,
            json!({"domainId":self.domain,"workflowInstanceId":x.w,"nodeVisitId":x.v,"sourceRevision":n,
            "requestId":req,"action":"CHOOSE","optionId":"ok","answerText":text,"sourceMessageId":msg,
            "channel":"personal_workbench","verifierAuthorityRef":proof}),
        )
    }
}
#[tokio::test]
#[ignore = "requires disposable local PostgreSQL 16 via isolated P0 launcher"]
async fn p0_evidence_revision_answer_and_original_receipt() {
    let mut f = Fixture::start(true).await;
    let x = f.visit(json!({})).await;
    let c = f.open(x, 1).await;
    let cmd = f.route(c, f.a).await;
    let y = f.visit(json!({})).await;
    let cy = f.open(y, 1).await;
    let other = f.route(cy, f.a).await;
    source::attest(&f.pool, cy, "acceptance", "goal-v1", None).await;
    // Match prompt, option digest, version, member, and goal id. Only the other R has evidence.
    let path = format!("{CASES}/{c}/escalate-to-human");
    f.s.write("POST", &path, &f.to, cmd.clone(), 422).await;
    assert_eq!(f.count(x).await, (1, 0, 1));
    f.owner_sees(c, &f.to, "OWNER_PENDING").await;
    assert!(f.targeted(&f.ta).await.is_empty());
    f.exact(&f.ta, &[], 2).await;
    let qy = f.escalate(y, cy, f.a, other).await;
    let sibling = Want::decision(y, cy, qy, 1);
    f.exact(&f.ta, &[sibling], 1).await;
    source::attest(&f.pool, c, "acceptance", "goal-v1", None).await;
    let q = f.escalate(x, c, f.a, cmd).await;
    let original = Want::decision(x, c, q, 1);
    let snap = f.exact(&f.ta, &[original, sibling], 1).await;
    f.exact(&f.tb, &[], 1).await;
    f.exact(&f.to, &[], 1).await;
    let target = f.targeted(&f.ta).await;
    assert_eq!(target.len(), 2);
    for want in [q, qy] {
        assert_eq!(
            target
                .iter()
                .filter(|v| id(v, "questionId") == want && v["sourceRevision"] == 1)
                .count(),
            1
        );
    }
    assert!(f.targeted(&f.tb).await.is_empty());
    let url = format!("{CASES}/{c}/decision-questions/{q}");
    let v1 = ok(f.s.read(&url, &f.ta).await, 200);
    assert_eq!(v1["sourceRevision"], 1);
    assert!(matches!(f.s.read(&url, &f.tb).await.0, 403 | 404));
    let mut d = draft(f.a, 2);
    let d2: QuestionDraft = serde_json::from_value(d.clone()).unwrap();
    let digest = compute_question_draft_digest(&d2).unwrap();
    d["expectedWorkflowStateVersion"] = json!(3);
    d["expectedSourceRevision"] = json!(1);
    d["evidenceSummary"] = refs(2);
    let denied =
        f.s.http("PUT", &url, &f.to, &owner_key(), d.clone())
            .await
            .0;
    assert!(matches!(denied, 409 | 422));
    assert_eq!(snap, f.exact(&f.ta, &[original, sibling], 1).await);
    source::attest_revision(&f.pool, c, "goal-v2", &digest).await;
    let new = f.s.write("PUT", &url, &f.to, d, 200).await;
    assert_eq!(new["sourceRevision"], 2);
    assert_eq!(new["humanGateEscalation"], v1["humanGateEscalation"]);
    f.page(&f.ta, &format!("&offset=1&limit=1&snapshotId={snap}"), 409)
        .await;
    let revised = Want::decision(x, c, q, 2);
    f.exact(&f.ta, &[revised, sibling], 1).await;
    let ans = format!("{url}/answers");
    let (_, wrong) = f.answer(x, c, q, 2, f.b, true);
    assert!(matches!(
        f.s.http("POST", &ans, &f.tb, "", wrong).await.0,
        403 | 404
    ));
    let (_, stale) = f.answer(x, c, q, 1, f.a, true);
    ok(f.s.http("POST", &ans, &f.ta, "", stale).await, 409);
    let (_, invalid) = f.answer(x, c, q, 2, f.a, false);
    ok(f.s.http("POST", &ans, &f.ta, "", invalid).await, 403);
    let (key, answer) = f.answer(x, c, q, 2, f.a, true);
    let ack = ok(f.s.http("POST", &ans, &f.ta, "", answer.clone()).await, 200);
    assert_eq!(ack["status"], "VERIFIED");
    let receipt = id(&ack["verifiedHumanAnswer"], "verificationReceiptId");
    f.restart().await;
    assert_eq!(
        ok(f.s.http("POST", &ans, &f.ta, "", answer).await, 200),
        ack
    );
    let rb = ok(f.s.read(&format!("{ans}/{key}"), &f.ta).await, 200);
    assert_eq!(rb["status"], "VERIFIED");
    assert_eq!(
        id(&rb["verifiedHumanAnswer"], "verificationReceiptId"),
        receipt
    );
    assert_eq!(
        ok(f.s.read(&format!("{ans}/{}", uid()), &f.ta).await, 202)["status"],
        "UNKNOWN"
    );
    f.exact(&f.ta, &[sibling], 2).await;
    let targeted = f.targeted(&f.ta).await;
    assert_eq!(targeted.len(), 1);
    assert_eq!(id(&targeted[0], "questionId"), qy);
    f.owner_sees(c, &f.to, "HUMAN_REQUIRED").await;
    let resolved =
        f.s.write(
            "POST",
            &format!("{ans}/{key}/resolve"),
            &f.to,
            json!({"expectedWorkflowStateVersion":3,
        "verificationReceiptId":receipt,"resolution":{"message":"Original review accepted"}}),
            200,
        )
        .await;
    assert_eq!(resolved["status"], "RESOLVED");
    assert_eq!(f.count(x).await, (1, 1, 1));
    let (unused, old) = f.answer(y, cy, qy, 1, f.a, true);
    f.designate(f.a, false).await;
    f.page(&f.ta, "", 403).await;
    assert!(f.designate(f.a, true).await > 1);
    f.exact(&f.ta, &[], 1).await;
    assert!(f.targeted(&f.ta).await.is_empty());
    let yp = format!("{CASES}/{cy}/decision-questions/{qy}");
    assert!(matches!(f.s.read(&yp, &f.ta).await.0, 403 | 404));
    assert!(matches!(
        f.s.http("POST", &format!("{yp}/answers"), &f.ta, "", old)
            .await
            .0,
        403 | 404 | 409
    ));
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM workflow_decision_answers WHERE question_id=$1")
            .bind(qy)
            .fetch_one(&f.pool)
            .await
            .unwrap();
    assert_eq!(count, 0);
    f.owner_sees(cy, &f.to, "HUMAN_REQUIRED").await;
    proof(
        "ACC-HIA-001",
        json!({"case":c,"question":q,"revisions":[1,2],"answer":key,"sibling":qy,
        "blocked_old_answer":unused,"same_case_only":true,"notification_rows":1}),
    );
}

#[tokio::test]
#[ignore = "requires disposable local PostgreSQL 16 via isolated P0 launcher"]
async fn p0_timer_never_impersonates_owner_gap_and_recovery() {
    let mut f = Fixture::start(false).await;
    let meta = json!({"sla_seconds":3600});
    let x = f.visit(meta.clone()).await;
    f.due(x, None).await;
    f.reconcile(1).await;
    assert_eq!(f.count(x).await, (0, 0, 0));
    let y = f.visit(meta.clone()).await;
    let z = f.visit(meta).await;
    let cz = f.open(z, 1).await;
    f.owner_sees(cz, &f.to, "OWNER_PENDING").await;
    let disable = sqlx::query(
        "UPDATE domain_role_bindings SET enabled=FALSE WHERE domain_id=$1
        AND principal_id=$2 AND role_key='DOMAIN_OWNER' AND enabled",
    )
    .bind(f.domain)
    .bind(f.owner)
    .execute(&f.pool)
    .await
    .unwrap();
    assert_eq!(disable.rows_affected(), 1);
    f.due(y, None).await;
    f.due(z, Some(cz)).await;
    f.reconcile(2).await;
    f.restart().await;
    let tp = format!("/workflow-execution/timers?workflowInstanceId={}", y.w);
    let timer = ok(f.s.read(&tp, &f.ts).await, 200);
    assert!(timer["timers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["nodeVisitId"] == json!(y.v)
            && t["timerKind"] == "STEP_SLA"
            && t["state"] == "FIRED"));
    let path = format!("{INST}/{}/assistance-cases", y.w);
    let bad =
        f.s.http("POST", &path, &f.tc, &owner_key(), f.request(y, 1))
            .await;
    assert!(matches!(bad.0, 403 | 404 | 409 | 422 | 503));
    assert_eq!(f.count(y).await, (0, 0, 0));
    assert_eq!(f.count(z).await, (1, 0, 1));
    let next = common::seed_second_principal(&f.pool).await;
    common::seed_domain_owner(&f.pool, f.domain, next).await;
    let new_token = common::v1_token(
        next,
        "workflow.execute workflow.read",
        "p0-replacement",
        300,
        &f.keys.key_pair,
    );
    f.owner_sees(cz, &new_token, "OWNER_PENDING").await;
    let old = f.s.read(&format!("{CASES}/owner-inbox"), &f.to).await;
    assert!(matches!(old.0, 403 | 404) || (old.0 == 200 && items(&old.1).is_empty()));
    let key = owner_key();
    let call = || f.s.http("POST", &path, &f.tc, &key, f.request(y, 1));
    let (a, b) = tokio::join!(call(), call());
    assert!(matches!((a.0, b.0), (201, 200) | (200, 201)));
    let c = id(&a.1, "assistanceCaseId");
    assert_eq!(id(&b.1, "assistanceCaseId"), c);
    assert_eq!(f.count(y).await, (1, 0, 1));
    f.owner_sees(c, &new_token, "OWNER_PENDING").await;
    // Scheduler and assignee race for the same visit. A second command cannot create a second R.
    let api = format!("{INST}/{}/execution-escalations", x.w);
    let key1 = owner_key();
    let exhausted = json!({"nodeVisitId":x.v,"attemptCount":3,"lastAttemptId":format!("wfeat-{}",uid()),"reason":"ATTEMPTS_EXHAUSTED"});
    let scheduled = || f.s.http("POST", &api, &f.ts, &key1, exhausted.clone());
    let wrong =
        f.s.http("POST", &api, &f.tc, &owner_key(), exhausted.clone())
            .await;
    assert!(matches!(wrong.0, 401 | 403));
    let xp = format!("{INST}/{}/assistance-cases", x.w);
    let key2 = owner_key();
    let (auto, explicit) = tokio::join!(
        scheduled(),
        f.s.http("POST", &xp, &f.tc, &key2, f.request(x, 1))
    );
    assert_eq!(auto.0, 200);
    let cx = id(&auto.1, "assistanceCaseId");
    if explicit.0 == 201 {
        assert_eq!(cx, id(&explicit.1, "assistanceCaseId"));
    } else {
        assert_eq!(explicit.0, 409);
    }
    assert_eq!(id(&ok(scheduled().await, 200), "assistanceCaseId"), cx);
    assert_eq!(f.count(x).await, (1, 0, 1));
    f.owner_sees(cx, &new_token, "OWNER_PENDING").await;
    let w = f.visit(json!({})).await;
    let wp = format!("{INST}/{}/execution-escalations", w.w);
    let entered =
        f.s.write(
            "POST",
            &wp,
            &f.ts,
            json!({"nodeVisitId":w.v,"reason":"STALE_LOOP_EXHAUSTED",
        "attemptCount":4,"lastAttemptId":format!("wfeat-{}",uid())}),
            200,
        )
        .await;
    let cw = id(&entered, "assistanceCaseId");
    assert_eq!(entered["escalated"], true);
    f.owner_sees(cw, &new_token, "OWNER_PENDING").await;
    for v in [w, x, y, z] {
        let principal:Uuid=sqlx::query_scalar("SELECT requested_by_principal_id FROM workflow_assistance_cases WHERE workflow_instance_id=$1")
        .bind(v.w).fetch_one(&f.pool).await.unwrap();
        if v.v == w.v {
            assert_eq!(principal, f.clock);
        } else if v.v != x.v {
            assert_eq!(principal, f.creator);
        } else {
            assert_eq!(
                principal,
                if explicit.0 == 201 {
                    f.creator
                } else {
                    f.clock
                }
            );
        }
    }
    f.exact(&f.ta, &[], 2).await;
    f.exact(&f.tb, &[], 2).await;
    proof(
        "ACC-HIA-002",
        json!({"unassigned_timer_seen":y.v,"same_key":c,"original_case":cz,
       "scheduler_vs_assignee":cx,"scheduler_alone":cw,"recovered_owner":true}),
    );
}

#[tokio::test]
#[ignore = "requires disposable local PostgreSQL 16 via isolated P0 launcher"]
async fn p0_preserve_single_choice_without_minting_decline() {
    let f = Fixture::start(true).await;
    let x = f.visit(f.sign(f.a)).await;
    let c = f.open(x, 1).await;
    f.exact(&f.ta, &[Want::nav(x, c, "signoff", 2)], 1).await;
    let mut only = draft(f.a, 1);
    only["options"].as_array_mut().unwrap().truncate(1);
    let cmd = f.route_draft(c, f.a, only).await;
    source::attest(&f.pool, c, "acceptance", "goal-v1", None).await;
    let q = f.escalate(x, c, f.a, cmd).await;
    let directed = f.targeted(&f.ta).await;
    assert_eq!(directed.len(), 1);
    assert_eq!(id(&directed[0], "questionId"), q);
    let page = f.page(&f.ta, "", 200).await;
    assert_eq!(page["total_items"], 1);
    let r = &items(&page)[0];
    assert_eq!(r["item_key"], format!("question:{q}"));
    assert_eq!(r["options"].as_array().unwrap().len(), 1);
    assert_eq!(r["options"][0]["option_id"], "ok");
    let api = format!("{CASES}/{c}/decision-questions/{q}/answers");
    let (decline_req, mut decline) = f.answer(x, c, q, 1, f.a, true);
    let digest =
        compute_answer_digest(f.domain, x.w, x.v, c, q, 1, f.a, "DECLINE", None, "No").unwrap();
    let signed = sign_confirmation_proof(
        &f.keys.key_pair,
        f.a,
        f.domain,
        x.w,
        x.v,
        c,
        q,
        1,
        decline_req,
        &digest,
        decline["sourceMessageId"].as_str().unwrap(),
        "personal_workbench",
    );
    decline["action"] = json!("DECLINE");
    decline["optionId"] = Value::Null;
    decline["answerText"] = json!("No");
    decline["verifierAuthorityRef"] = json!(signed);
    let rejection = f.s.http("POST", &api, &f.ta, "", decline).await.0;
    assert!(matches!(rejection, 409 | 422));
    assert_eq!(f.page(&f.ta, "", 200).await, page);
    let (_, selected) = f.answer(x, c, q, 1, f.a, true);
    let accepted = ok(f.s.http("POST", &api, &f.ta, "", selected).await, 200);
    assert_eq!(accepted["status"], "VERIFIED");
    f.exact(&f.ta, &[], 1).await;
    f.owner_sees(c, &f.to, "HUMAN_REQUIRED").await;
    proof(
        "single_choice",
        json!({"case":c,"question":q,"decline":rejection,"choose":"VERIFIED","post_answer_hint":false}),
    );
}

#[tokio::test]
#[ignore = "requires disposable local PostgreSQL 16 via isolated P0 launcher"]
async fn p0_invalid_parameters_are_not_snapshot_conflicts() {
    let f = Fixture::start(true).await;
    let mut mismatches = Vec::new();
    for suffix in [
        "&limit=201",
        "&limit=0",
        "&offset=-1",
        "&limit=3&limit=5",
        "&offset=18446744073709551616",
        "&snapshotId=short",
        "&snapshotId=",
        "&limit=bad",
        "&reader=other",
        "&domainId=bad",
    ] {
        let (code, val) = f.s.read(&format!("{}{suffix}", f.url()), &f.ta).await;
        proof(
            "invalid_query",
            json!({"suffix":suffix,"status":code,"code":val["error"]["code"]}),
        );
        if code != 400 {
            mismatches.push((suffix, code));
        }
    }
    assert!(
        mismatches.is_empty(),
        "invalid query returned other than 400: {mismatches:?}"
    );
}
