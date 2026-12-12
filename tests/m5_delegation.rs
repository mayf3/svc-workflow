//! CTR-M5B-001..005. Run only with the isolated PG socket and generated
//! loopback certificate fixtures; no database or network fallback.
mod common;
#[path = "m5_delegation/denials.rs"]
mod denials;
#[path = "m5_delegation/eligibility.rs"]
mod eligibility;
#[path = "authorized_actions_r4/fixture.rs"]
#[allow(dead_code)]
mod fixture;
mod m5_delegation_transport;
#[path = "m5_delegation/publication.rs"]
mod publication;
#[path = "m5_delegation/replicas.rs"]
mod replicas;
#[path = "m5_delegation/vectors.rs"]
mod vectors;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use fixture::Fixture;
use m5_delegation_transport::Server;
use reqwest::{RequestBuilder, Response};
use serde_json::{json, Value};
use sqlx::{postgres::PgConnectOptions, PgPool};
use uuid::Uuid;

mod support {
    pub fn persist_probe(name: &str, body: &serde_json::Value) {
        let dir = std::path::PathBuf::from(std::env::var_os("CARGO_TARGET_DIR").unwrap());
        std::fs::write(
            dir.join(format!("m5-{name}.json")),
            serde_json::to_vec(body).unwrap(),
        )
        .unwrap();
    }
}

const DECISIONS: &str = "/internal/v1/m5/decisions";
const PURPOSE: &str = "isolated review";
const SESSION: &str = "test-task-session";
const SUMMARY: &str = "Approved task summary.";

struct FixtureState {
    pool: PgPool,
    http: Server,
    f: Fixture,
    instance: Uuid,
    visit: Uuid,
    binding: Uuid,
    issuer: String,
    recipient: String,
    verifier: String,
}

async fn setup() -> FixtureState {
    use std::{env, path::PathBuf};
    let socket = PathBuf::from(env::var_os("PGHOST").expect("isolated PG socket"));
    assert!(socket.is_absolute());
    let options: PgConnectOptions = env::var("TEST_DATABASE_URL")
        .expect("disposable DB")
        .parse()
        .unwrap();
    assert_eq!(options.get_socket(), Some(&socket));
    assert!(env::var("M503B_TLS_DIR").is_ok() && env::var("M503B_STUB_PORT_3").is_ok());
    let pool = PgPool::connect_with(options.application_name("m5-svc-a"))
        .await
        .unwrap();
    sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();
    let http = m5_delegation_transport::start(&pool).await;
    let f = fixture::setup(&pool, 3).await;
    fixture_state(pool, http, f).await
}
async fn fixture_state(pool: PgPool, http: Server, f: Fixture) -> FixtureState {
    let instance = fixture::create(&pool, f).await;
    let visit = sqlx::query_scalar(
        "SELECT current_node_visit_id FROM workflow_instances WHERE workflow_instance_id=$1",
    )
    .bind(instance)
    .fetch_one(&pool)
    .await
    .unwrap();
    let issuer = http.token(f.agent, "workflow.read");
    let recipient = http.token(f.outsider, "workflow.read");
    let verifier = http.token(f.coordinator, "workflow.read");
    let mut s = FixtureState {
        pool,
        http,
        f,
        instance,
        visit,
        binding: Uuid::nil(),
        issuer,
        recipient,
        verifier,
    };
    for op in ["workflow_instance_detail", "fresh-read"] {
        s.grant(f.outsider, op, instance, false).await;
        s.grant(f.agent, op, instance, false).await;
    }
    s.binding = s.disclosure(SUMMARY, 300).await;
    s
}

impl FixtureState {
    async fn grant(&self, actor: Uuid, operation: &str, instance: Uuid, secondary: bool) -> Uuid {
        self.try_grant(actor, operation, instance, secondary)
            .await
            .unwrap()
    }

    async fn try_grant(
        &self,
        actor: Uuid,
        operation: &str,
        instance: Uuid,
        secondary: bool,
    ) -> Result<Uuid, sqlx::Error> {
        let id = Uuid::new_v4();
        let channel = if secondary {
            self.http.other_channel_id()
        } else {
            self.http.channel_id()
        };
        sqlx::query("INSERT INTO workflow_m5_grants
            (grant_id,domain_id,actor_principal_id,channel_id,operation,instance_id,approved_by,approval_id,valid_from,expires_at)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,now(),now()+interval '10 minutes')")
            .bind(id).bind(self.f.domain).bind(actor).bind(channel).bind(operation)
            .bind(instance).bind(self.f.owner).bind(Uuid::new_v4()).execute(&self.pool).await?;
        Ok(id)
    }

    async fn disclosure(&self, summary: &str, seconds: i32) -> Uuid {
        let snapshot = self
            .grant(self.f.agent, "snapshot", self.instance, false)
            .await;
        let consume = self
            .grant(self.f.outsider, "consume", self.instance, false)
            .await;
        let binding = Uuid::new_v4();
        sqlx::query("INSERT INTO workflow_m5_disclosures
            (binding_id,domain_id,root_instance_id,instance_id,visit_id,issuer_principal_id,recipient_principal_id,
             snapshot_grant_id,consume_grant_id,purpose,target_session_id,summary_policy_id,sanitized_summary,
             approved_by,approval_id,valid_from,expires_at)
            VALUES ($1,$2,$3,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,now(),now()+make_interval(secs=>$15::integer))")
            .bind(binding).bind(self.f.domain).bind(self.instance).bind(self.visit)
            .bind(self.f.agent).bind(self.f.outsider).bind(snapshot).bind(consume)
            .bind(PURPOSE).bind(SESSION).bind(Uuid::new_v4()).bind(summary)
            .bind(self.f.owner).bind(Uuid::new_v4()).bind(seconds).execute(&self.pool).await.unwrap();
        binding
    }

    fn check(&self, action: &str, actor: Uuid) -> Value {
        json!({"domain_id":self.f.domain,"correlation_id":Uuid::new_v4(),"action":action,
               "actor_principal_id":actor,"root_instance_id":self.instance,"instance_id":self.instance,"visit_id":self.visit})
    }

    fn detail(&self, mode: &str, id: Uuid, target: Uuid, token: &str) -> RequestBuilder {
        self.http
            .request(
                "GET",
                &format!("/internal/v1/workflow-instances/{target}"),
                token,
            )
            .header("workflow-m5-mode", mode)
            .header("workflow-m5-domain", self.f.domain.to_string())
            .header("workflow-m5-binding", id.to_string())
    }

    async fn post(&self, path: &str, token: &str, body: &Value, status: u16) -> Value {
        let res = self
            .http
            .request("POST", path, token)
            .json(body)
            .send()
            .await
            .unwrap();
        let (code, body) = read(res).await;
        assert_eq!(code, status, "{path}: {body}");
        body
    }

    async fn projection(&self, id: Uuid) -> (Value, Value) {
        self.read_projection(self.detail("snapshot-v1", id, self.instance, &self.issuer))
            .await
    }

    async fn read_projection(&self, request: RequestBuilder) -> (Value, Value) {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), 200);
        let headers = response.headers();
        let encoded = headers["workflow-m5-snapshot"].to_str().unwrap();
        assert!(encoded.len() <= 4096 && !encoded.contains('='));
        let decoded = String::from_utf8(URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap();
        assert_eq!(jcs_canonicalize::canonicalize(&decoded).unwrap(), decoded);
        let snapshot: Value = serde_json::from_str(&decoded).unwrap();
        assert_eq!(snapshot.as_object().unwrap().len(), 15);
        assert_eq!(
            snapshot["request_id"],
            headers["workflow-m5-request-id"].to_str().unwrap()
        );
        assert!(!headers.contains_key("workflow-m5-decision-id"));
        let (_, native) = read(response).await;
        assert_eq!(native["visibility"], "full");
        assert_eq!(native.as_object().unwrap().len(), 2);
        assert!(native["detail"].get("authorized_actions").is_some());
        assert_eq!(
            native["detail"]["current_node_visit_id"],
            snapshot["visit_id"]
        );
        assert_eq!(
            native["detail"]["current_visit"]["assignee_principal_id"],
            snapshot["issuer_principal_id"]
        );
        assert_eq!(snapshot["sanitized_summary"], SUMMARY);
        let payload = json!({"root_instance_id":self.instance,"instance_id":self.instance,
            "visit_id":self.visit,"definition_version":self.f.version,"step_id":self.f.start,
            "state":"ACTIVE","sanitized_summary":SUMMARY});
        for (k, v) in payload.as_object().unwrap() {
            assert_eq!(snapshot[k], *v);
        }
        let binding = json!({"issuer_principal_id":self.f.agent,"recipient_principal_id":self.f.outsider,
            "purpose":PURPOSE,"target_session_id":SESSION,"authority_epoch":snapshot["authority_epoch"],
            "workflow_state_version":snapshot["workflow_state_version"],"issued_at":snapshot["issued_at"],
            "expires_at":snapshot["expires_at"],"max_hop":0});
        let mut q = self.check("consume", self.f.outsider);
        q["binding"] = binding;
        q["content_digest"] = json!(digest(&payload, &q["binding"]));
        q["request_id"] = snapshot["request_id"].clone();
        (q, payload)
    }
}

fn digest(payload: &Value, binding: &Value) -> String {
    jcs_canonicalize::sha256_jcs_hex(
        &json!({"schema":"M5A.ReadProjection.v1","payload":payload,"binding":binding}),
    )
    .unwrap()
}

async fn read(response: Response) -> (u16, Value) {
    assert_eq!(response.headers()["cache-control"], "no-store");
    let status = response.status().as_u16();
    let body = serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
    (status, body)
}

#[tokio::test]
async fn real_mtls_jwt_and_database_bound_decisions() {
    let s = setup().await;
    let before = business(&s).await;
    let caller = &s.recipient;
    let body = s.check("fresh-read", s.f.outsider);
    assert!(s
        .http
        .request_without_client_cert("POST", DECISIONS, caller)
        .json(&body)
        .send()
        .await
        .is_err());
    s.post(DECISIONS, "", &body, 401).await;
    s.post(
        DECISIONS,
        &s.http.token(s.f.outsider, "workflow.execute"),
        &body,
        403,
    )
    .await;
    s.post(DECISIONS, &s.issuer, &body, 403).await;
    let wrong = s
        .http
        .request_other_peer("POST", DECISIONS, caller)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), 403);
    let mut extra = body.clone();
    extra["role"] = json!("DOMAIN_OWNER");
    s.post(DECISIONS, caller, &extra, 400).await;
    let mut mistyped = body.clone();
    mistyped["action"] = json!({"fresh-read":null});
    s.post(DECISIONS, caller, &mistyped, 400).await;
    let duplicate = body
        .to_string()
        .replacen('{', r#"{"action":"fresh-read","#, 1);
    assert_eq!(
        s.http
            .request("POST", DECISIONS, caller)
            .header("content-type", "application/json")
            .body(duplicate)
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    for op in ["fresh-read", "workflow_instance_detail"] {
        let denied = s
            .post(DECISIONS, caller, &s.check(op, s.f.outsider), 200)
            .await;
        assert_eq!(denied["verdict"], "denied");
        assert_eq!(denied.as_object().unwrap().len(), 3);
        let own = s.check(op, s.f.agent);
        assert_eq!(
            s.post(DECISIONS, &s.issuer, &own, 200).await["verdict"],
            "allowed"
        );
        s.post(DECISIONS, &s.issuer, &own, 403).await;
    }
    // List access is distinct from native detail and the M5 operation grant.
    // An explicitly admitted nonparticipant auditor still has full native read.
    let audit_actor = s.f.coordinator;
    s.post(
        DECISIONS,
        &s.verifier,
        &s.check("workflow_instance_detail", audit_actor),
        403,
    )
    .await;
    s.grant(audit_actor, "workflow_instance_detail", s.instance, false)
        .await;
    assert_eq!(
        s.post(
            DECISIONS,
            &s.verifier,
            &s.check("workflow_instance_detail", audit_actor),
            200
        )
        .await["verdict"],
        "denied"
    );
    sqlx::query("INSERT INTO global_role_bindings(binding_id,principal_id,role_key) VALUES ($1,$2,'GLOBAL_WORKFLOW_AUDITOR')")
        .bind(Uuid::new_v4()).bind(audit_actor).execute(&s.pool).await.unwrap();
    assert_eq!(
        s.post(
            DECISIONS,
            &s.verifier,
            &s.check("workflow_instance_detail", audit_actor),
            200
        )
        .await["verdict"],
        "allowed"
    );
    let refused = s
        .detail("snapshot-v1", s.binding, s.instance, &s.verifier)
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 403);
    assert!(!refused.headers().contains_key("workflow-m5-snapshot"));
    let mut cross = s.check("workflow_instance_detail", s.f.agent);
    cross["domain_id"] = json!(Uuid::new_v4());
    s.post(DECISIONS, &s.issuer, &cross, 403).await;
    native_compatibility(&s).await;
    correlation_rejections(&s).await;
    vectors::run(&s).await;
    denials::run(&s).await;
    retention_and_failure(&s).await;
    let oversize = s.disclosure(&"x".repeat(4097), 300).await;
    let res = s
        .detail("snapshot-v1", oversize, s.instance, &s.issuer)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert!(!res.headers().contains_key("workflow-m5-snapshot"));
    assert_eq!(business(&s).await, before);
    let leaked:bool=sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM workflow_m5_audits a WHERE domain_id=$1
             AND (to_jsonb(a)::text LIKE '%Approved task summary.%' OR to_jsonb(a)::text LIKE '%Bearer %'))")
        .bind(s.f.domain).fetch_one(&s.pool).await.unwrap();
    assert!(!leaked);
    replicas::verify(&s).await;
    publication::verify(&s).await;
    eligibility::run(&s).await;
    let f = fixture::setup_with_gate(&s.pool, 1, true, common::admitting_gate()).await;
    let handoff = fixture_state(s.pool, s.http, f).await;
    denials::foreign(&handoff, s.instance).await;
    publication::reassign(&handoff).await;
}

async fn correlation_rejections(s: &FixtureState) {
    let body = s.check("fresh-read", s.f.agent);
    let mut swapped = body.clone();
    swapped["actor_principal_id"] = json!(s.f.outsider);
    s.post(DECISIONS, &s.issuer, &swapped, 403).await;
    s.post(DECISIONS, &s.issuer, &body, 403).await;
    let mut other = body.clone();
    other["action"] = json!("workflow_instance_detail");
    s.post(DECISIONS, &s.issuer, &other, 403).await;
    let rejected: i64=sqlx::query_scalar(
        "SELECT count(*) FROM workflow_m5_audits WHERE domain_id=$1 AND channel_id=$2 AND correlation_id=$3
          AND verdict='rejected' AND reason='forbidden' AND operation='fresh-read'")
        .bind(s.f.domain).bind(s.http.channel_id()).bind(Uuid::parse_str(body["correlation_id"].as_str().unwrap()).unwrap())
        .fetch_one(&s.pool).await.unwrap();
    assert_eq!(rejected, 1);

    let body = s.check("fresh-read", s.f.agent);
    let mut malformed = body.clone();
    malformed["role"] = json!("DOMAIN_OWNER");
    s.post(DECISIONS, &s.issuer, &malformed, 400).await;
    s.post(DECISIONS, &s.issuer, &body, 403).await;

    let body = s.check("fresh-read", s.f.agent);
    s.post(
        DECISIONS,
        &s.http.token(s.f.agent, "workflow.execute"),
        &body,
        403,
    )
    .await;
    s.post(DECISIONS, &s.issuer, &body, 403).await;

    // A rejection on another Domain or trusted channel cannot burn this
    // Domain/channel's coordinate. The two concurrent submissions here
    // must then yield just one successful decision.
    let body = s.check("fresh-read", s.f.agent);
    let mut cross = body.clone();
    cross["domain_id"] = json!(Uuid::new_v4());
    s.post(DECISIONS, &s.issuer, &cross, 403).await;
    let other = s
        .http
        .request_other_peer("POST", DECISIONS, &s.issuer)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(other.status(), 403);
    let send = || {
        s.http
            .request("POST", DECISIONS, &s.issuer)
            .json(&body)
            .send()
    };
    let (left, right) = tokio::join!(send(), send());
    let mut responses = [read(left.unwrap()).await, read(right.unwrap()).await];
    responses.sort_by_key(|r| r.0);
    assert_eq!(responses[0].0, 200);
    assert_eq!(responses[0].1["verdict"], "allowed");
    assert_eq!(responses[1].0, 403);
    assert!(responses[1].1.get("verdict").is_none());
}

async fn business(s: &FixtureState) -> (i64, i64, Vec<Uuid>, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM workflow_events WHERE workflow_instance_id=$1),
                (SELECT count(*) FROM workflow_command_receipts),
                ARRAY(SELECT assistance_case_id FROM workflow_assistance_cases WHERE workflow_instance_id=$1 ORDER BY 1),
                (SELECT count(*) FROM workflow_assistance_cases WHERE workflow_instance_id=$1)")
        .bind(s.instance).fetch_one(&s.pool).await.unwrap()
}

async fn retention_and_failure(s: &FixtureState) {
    let mut tx = s.pool.begin().await.unwrap();
    // A synthetic audit on each side of the cutoff. Production cleanup never
    // owns or deletes an existing workflow_security_audits record.
    let expired = Uuid::new_v4();
    let retained = Uuid::new_v4();
    for (decision_id, age) in [(expired, 8760i32), (retained, 8759)] {
        sqlx::query(
            "INSERT INTO workflow_m5_audits(decision_id,request_id,actor_principal_id,operation,
            verdict,reason,created_at) VALUES($1,$2,$3,'decisions','rejected','forbidden',
            clock_timestamp()-make_interval(hours=>$4))",
        )
        .bind(decision_id)
        .bind(Uuid::new_v4())
        .bind(s.f.agent)
        .bind(age)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    sqlx::query("SELECT workflow_m5_purge_expired()")
        .execute(&mut *tx)
        .await
        .unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT decision_id FROM workflow_m5_audits WHERE decision_id IN ($1,$2)",
    )
    .bind(expired)
    .bind(retained)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(ids, vec![retained]);
    assert!(
        sqlx::query("DELETE FROM workflow_m5_audits WHERE decision_id=$1")
            .bind(retained)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();

    // Inject a storage fault only for this isolated synthetic actor.
    sqlx::query(&format!(
        "ALTER TABLE workflow_m5_audits ADD CONSTRAINT no_m5_audit_{}
        CHECK (actor_principal_id <> '{}') NOT VALID",
        s.f.agent.simple(),
        s.f.agent
    ))
    .execute(&s.pool)
    .await
    .unwrap();
    let reply = s
        .detail("snapshot-v1", s.binding, s.instance, &s.issuer)
        .send()
        .await
        .unwrap();
    assert!(!reply.headers().contains_key("workflow-m5-snapshot"));
    let (status, body) = read(reply).await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "unavailable");
    assert!(body.get("detail").is_none());
    let burned = s.check("fresh-read", s.f.agent);
    s.post(DECISIONS, &s.issuer, &burned, 503).await;
    sqlx::query(&format!(
        "ALTER TABLE workflow_m5_audits DROP CONSTRAINT no_m5_audit_{}",
        s.f.agent.simple()
    ))
    .execute(&s.pool)
    .await
    .unwrap();
    s.post(DECISIONS, &s.issuer, &burned, 403).await;
}

async fn native_compatibility(s: &FixtureState) {
    use axum::{
        body::{to_bytes, Body},
        http::Request,
    };
    use tower::ServiceExt;
    let path = format!("/internal/v1/workflow-instances/{}", s.instance);
    let get = || {
        Request::builder()
            .uri(&path)
            .header("authorization", format!("Bearer {}", s.issuer))
    };
    let ordinary = s
        .http
        .native
        .clone()
        .oneshot(get().body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(ordinary.status(), 200);
    assert!(!ordinary
        .headers()
        .keys()
        .any(|k| k.as_str().starts_with("workflow-m5-")));
    let native = to_bytes(ordinary.into_body(), 2_097_152).await.unwrap();
    let refused = s
        .http
        .native
        .clone()
        .oneshot(
            get()
                .header("workflow-m5-mode", "snapshot-v1")
                .header("workflow-m5-domain", s.f.domain.to_string())
                .header("workflow-m5-binding", s.binding.to_string())
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(refused.status(), 403);
    assert_eq!(refused.headers()["cache-control"], "no-store");
    let authenticated = s
        .detail("snapshot-v1", s.binding, s.instance, &s.issuer)
        .send()
        .await
        .unwrap();
    assert_eq!(authenticated.status(), 200);
    assert_eq!(native, authenticated.bytes().await.unwrap());
}
