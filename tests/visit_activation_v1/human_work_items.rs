//! CTR-HWI-001..005 through the HTTP router, JWKS and migrated primary.
use super::*;
#[cfg(unix)]
#[path = "human_grant.rs"]
mod grants;
#[cfg(unix)]
#[path = "human_issuer.rs"]
mod issuer;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};

const ROOT: &str = "/internal/v1/human-work-items";
const READ: &str = "workflow.work_item.read";
const WRITE: &str = "workflow.work_item.read workflow.work_item.submit";

struct Case {
    pool: PgPool,
    jwks: common::MockJwksServer,
    app: axum::Router,
    actor: Uuid,
    domain: Uuid,
    epoch: i64,
}

struct Submission {
    id: Uuid,
    key: String,
    proof: Value,
    body: Value,
}

fn channel(domain: Uuid) -> axum::Extension<http::work_item_channel::ClientBinding> {
    axum::Extension(http::work_item_channel::ClientBinding {
        client: "test-client".to_owned(),
        domain,
        expires: chrono::Utc::now().timestamp() + 600,
    })
}

fn paired(
    domain: Uuid,
    pool: &PgPool,
    jwks: &str,
    client: Option<&str>,
    socket: Option<std::path::PathBuf>,
) -> axum::Router {
    let cfg = app_config(jwks, vec![], true);
    let state =
        AppState::with_work_item_pairing(pool.clone(), &cfg, client.map(str::to_string), socket);
    http::router(state, &cfg).layer(channel(domain))
}

async fn work_item_get(app: axum::Router, path: &str, token: &str) -> (u16, Value) {
    let req = Request::builder()
        .uri(path)
        .header("work-item-attestation", token)
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let status = resp.status().as_u16();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(json!({})))
}

// Seed the same immutable authority rows the maintenance job writes.
// The real protected CLI is exercised separately on a Unix-socket primary.
async fn grant_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    principal: Uuid,
    permission: &str,
) -> i64 {
    let cmd = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_command_receipts
        (command_id,principal_id,idempotency_key,command_type,request_hash,receipt_status,response_status,response_body,response_digest)
        VALUES ($1,$2,$1::uuid::text,'MANAGE_HUMAN_WORK_ITEM_GRANT',repeat('a',64),'COMPLETED',200,'{}',repeat('b',64))")
        .bind(cmd).bind(principal).execute(&mut **tx).await.unwrap();
    sqlx::query("SELECT workflow_m5_writer($1)")
        .bind(domain)
        .execute(&mut **tx)
        .await
        .unwrap();
    sqlx::query_scalar("INSERT INTO workflow_human_work_item_grants
           (command_id,domain_id,principal_id,client_id,previous_epoch,eligibility_epoch,permission,expires_at)
           SELECT $1,$2,$3,'test-client',
               COALESCE((SELECT max(grant_epoch) FROM workflow_human_work_item_grants
                   WHERE domain_id=$2 AND principal_id=$3 AND client_id='test-client'),0),
               eligibility_epoch,$4,CASE WHEN $4='revoke' THEN NULL ELSE $5::bigint END
           FROM workflow_m5_epochs WHERE domain_id=$2 RETURNING grant_epoch")
        .bind(cmd).bind(domain).bind(principal).bind(permission)
        .bind(chrono::Utc::now().timestamp()+900).fetch_one(&mut **tx).await.unwrap()
}
async fn grant(pool: &PgPool, domain: Uuid, principal: Uuid, permission: &str) -> i64 {
    let mut tx = pool.begin().await.unwrap();
    let epoch = grant_tx(&mut tx, domain, principal, permission).await;
    tx.commit().await.unwrap();
    epoch
}

impl Case {
    async fn new() -> Self {
        let pool = common::create_pool().await;
        let jwks = common::MockJwksServer::start().await;
        let (actor, domain) = common::seed_principal_domain_with_owner(&pool).await;
        let app = paired(domain, &pool, &jwks.url, Some("test-client"), None);
        let epoch = grant(&pool, domain, actor, "submit").await;
        Self {
            pool,
            jwks,
            app,
            actor,
            domain,
            epoch,
        }
    }
    fn sign(&self, claims: &Value) -> String {
        let kp = &self.jwks.key_pair;
        let mut h = Header::new(Algorithm::RS256);
        h.kid = Some(kp.kid.clone());
        encode(
            &h,
            claims,
            &EncodingKey::from_rsa_pem(kp.private_key_pem.as_bytes()).unwrap(),
        )
        .unwrap()
    }
    fn claims(&self) -> Value {
        let now = chrono::Utc::now().timestamp();
        json!({"iss":"auth-service","aud":"svc-workflow","sub":self.actor,"client_id":"test-client",
              "principal_type":"human","token_use":"workflow_work_item_human","type":"work_item_attestation",
              "domain_id":self.domain,"grant_epoch":self.epoch,"jti":Uuid::new_v4(),
              "version":"hwi/1","iat":now,"nbf":now,"exp":now+60})
    }
    fn token(&self, scope: &str) -> String {
        let mut c = self.claims();
        c["scope"] = json!(scope);
        self.sign(&c)
    }
    async fn seed(&self, metadata: Option<Value>, context: Value, target: Uuid) -> (Uuid, Uuid) {
        let (ver, ..) = seed_v1_with_edges(&self.pool, self.domain, target, metadata).await;
        let (wf, visit, _) =
            create_with_context(&self.pool, self.actor, self.domain, ver, context).await;
        (wf, self.activation(visit).await)
    }
    async fn activation(&self, visit: Uuid) -> Uuid {
        sqlx::query_scalar("SELECT activation_id FROM workflow_activations WHERE node_visit_id=$1")
            .bind(visit)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
    async fn start(&self) -> (Uuid, Uuid) {
        self.seed(
            Some(json!({"humanWorkItem":{"material":"none","submission":null}})),
            json!({"private":"never_return_context"}),
            self.actor,
        )
        .await
    }
    async fn item(&self, id: Uuid) -> Value {
        let (code, item) =
            work_item_get(self.app.clone(), &format!("{ROOT}/{id}"), &self.token(READ)).await;
        assert_eq!(code, 200, "{item}");
        assert!(!item.to_string().contains("never_return_context"));
        assert_eq!(item["item_key"], format!("work-item:{id}"));
        item
    }
    fn choice(&self, item: &Value, effect: &str) -> Submission {
        let selected = item["options"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["effect"] == effect)
            .unwrap_or_else(|| panic!("no {effect} option in {item}"));
        let key = Uuid::new_v4().to_string();
        let mut c = self.claims();
        c["token_use"] = json!("work_item_confirmation");
        c["type"] = json!("work_item_confirmation");
        for k in [
            "activation_id",
            "workflow_instance_id",
            "node_visit_id",
            "definition_version_id",
        ] {
            c[k] = item[k].clone()
        }
        for k in ["transition_id", "action_digest", "submission_digest"] {
            c[k] = selected[k].clone()
        }
        c["idempotency_key"] = json!(key);
        c["expected_state_version"] = item["workflow_state_version"].clone();
        c["material_lock_id"] = Value::Null;
        c["entity_id"] = selected["material"]["entityId"].clone();
        c["revision"] = selected["material"]["revision"].clone();
        c["sha256"] = selected["material"]["sha256"].clone();
        let body = json!({"transitionId":c["transition_id"],"expectedStateVersion":c["expected_state_version"],
           "action_digest":c["action_digest"]});
        Submission {
            id: uuid(&item["activation_id"]),
            key,
            proof: c,
            body,
        }
    }
    fn paired_claims(&self, s: &Submission, scope: &str) -> Value {
        let mut claims = self.claims();
        for field in ["iat", "nbf", "exp"] {
            claims[field] = s.proof[field].clone();
        }
        claims["scope"] = json!(scope);
        claims
    }
    fn paired_token(&self, s: &Submission, scope: &str) -> String {
        self.sign(&self.paired_claims(s, scope))
    }
    async fn post(&self, s: &Submission) -> (u16, Value) {
        self.request(&self.app, s, &self.paired_token(s, WRITE), false)
            .await
    }
    async fn request(
        &self,
        app: &axum::Router,
        s: &Submission,
        token: &str,
        get: bool,
    ) -> (u16, Value) {
        let path = format!("{ROOT}/{}/submissions", s.id);
        let r = Request::builder()
            .header("work-item-attestation", token)
            .header("idempotency-key", &s.key);
        let r = if get {
            r.uri(format!("{path}/receipt")).body(Body::empty())
        } else {
            r.method("POST")
                .uri(path)
                .header("work-item-confirmation", self.sign(&s.proof))
                .header("content-type", "application/json")
                .body(Body::from(s.body.to_string()))
        }
        .unwrap();
        let resp = app.clone().oneshot(r).await.unwrap();
        let code = resp.status().as_u16();
        let raw = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        (code, serde_json::from_slice(&raw).unwrap_or_default())
    }
    async fn success(&self, id: Uuid, effect: &str) -> (Submission, Value) {
        let s = self.choice(&self.item(id).await, effect);
        let (code, out) = self.post(&s).await;
        assert_eq!(code, 200, "{out}");
        assert!(out["result"]["eventId"].is_string(), "{out}");
        assert_eq!(out["activationId"], json!(id));
        (s, out)
    }
}

fn uuid(v: &Value) -> Uuid {
    serde_json::from_value(v.clone()).unwrap()
}

#[tokio::test]
async fn signed_advance_lost_response_and_identical_replay() {
    let c = Case::new().await;
    let (wf, id) = c.start().await;
    let (s, out) = c.success(id, "ADVANCE").await;
    assert_eq!(out["result"]["workflowStateVersion"], 2, "{out}");
    assert_eq!(
        c.request(&c.app, &s, &c.token(READ), true).await,
        (200, out.clone())
    );
    assert_eq!(c.post(&s).await, (200, out.clone()));
    assert_eq!(
        work_item_get(c.app.clone(), &format!("{ROOT}/{id}"), &c.token(READ))
            .await
            .0,
        404
    );
    let next = c.activation(uuid(&out["result"]["nextNodeVisitId"])).await;
    let (_, done) = c.success(next, "ADVANCE").await;
    assert!(done["result"]["nextNodeVisitId"].is_null());
    assert_eq!(done["result"]["workflowStateVersion"], 3);
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM workflow_assistance_cases WHERE workflow_instance_id=$1),
           (SELECT count(*) FROM workflow_activations WHERE workflow_instance_id=$1),
           (SELECT count(*) FROM workflow_human_work_item_commands h JOIN workflow_activations a
              ON a.activation_id=h.successful_activation_id WHERE a.workflow_instance_id=$1),
           (SELECT count(*) FROM workflow_events WHERE workflow_instance_id=$1)",
    )
    .bind(wf)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 2, 2, 3));
}

#[tokio::test]
async fn only_one_dedicated_header_and_no_bearer_fallback() {
    let c = Case::new().await;
    let (_, id) = c.start().await;
    let path = format!("{ROOT}/{id}");
    let token = c.token(READ);
    let ordinary = app_with_writes(c.pool.clone(), &c.jwks.url, vec![], true);
    let spoof = Request::builder()
        .uri(&path)
        .header("work-item-attestation", &token)
        .header("x-forwarded-client-cert", "test-client")
        .body(Body::empty())
        .unwrap();
    assert_eq!(ordinary.clone().oneshot(spoof).await.unwrap().status(), 401);
    let mut revoked = channel(c.domain);
    revoked.0.expires = chrono::Utc::now().timestamp() + 1;
    let mut other_client = channel(c.domain);
    other_client.0.client = "other".to_string();
    for binding in [revoked, other_client, channel(Uuid::new_v4())] {
        assert_eq!(
            work_item_get(ordinary.clone().layer(binding), &path, &token)
                .await
                .0,
            403
        );
    }
    assert_eq!(
        work_item_get(
            c.app.clone(),
            &path,
            &c.token("workflow.work_item.submit workflow.work_item.read")
        )
        .await
        .0,
        403
    );
    let old = direct_token(c.actor, "workflow.execute", &c.jwks.key_pair);
    for bearer in [&token, &old] {
        assert_eq!(do_get(c.app.clone(), &path, bearer).await.0, 401);
    }
    for (name, value) in [
        ("work-item-attestation", token.clone()),
        ("authorization", format!("Bearer {old}")),
    ] {
        let req = Request::builder()
            .uri(&path)
            .header("work-item-attestation", &token)
            .header(name, value)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            c.app.clone().oneshot(req).await.unwrap().status().as_u16(),
            401
        );
    }
    let mut legacy = c.claims();
    legacy["version"] = json!("v1");
    legacy["type"] = json!("access");
    legacy["scope"] = json!(READ);
    assert_eq!(
        work_item_get(c.app.clone(), &path, &c.sign(&legacy))
            .await
            .0,
        401
    );
    assert_eq!(work_item_get(c.app.clone(), &path, &token).await.0, 200);
}

#[tokio::test]
async fn dedicated_scope_and_snapshot_are_current_and_complete() {
    let c = Case::new().await;
    let (_, id) = c.start().await;
    let (_, pending) = c.seed(None, json!({}), c.actor).await;
    let path = format!("{ROOT}?domainId={}&limit=1", c.domain);
    let token = c.token(READ);
    let (code, first) = work_item_get(c.app.clone(), &path, &token).await;
    assert_eq!(code, 200, "{first}");
    assert_eq!(first["total_items"], 2);
    assert_eq!(first["next_offset"], 1);
    let page = format!(
        "{path}&offset=1&snapshotId={}",
        first["snapshot_id"].as_str().unwrap()
    );
    let (code, second) = work_item_get(c.app.clone(), &page, &token).await;
    assert_eq!(code, 200, "{second}");
    assert_eq!(first["snapshot_id"], second["snapshot_id"]);
    assert!(second["next_offset"].is_null());
    let mut ids = vec![id, pending];
    ids.sort();
    assert_eq!(
        [
            uuid(&first["items"][0]["activation_id"]),
            uuid(&second["items"][0]["activation_id"])
        ],
        ids.as_slice()
    );
    let item = c.item(pending).await;
    assert_eq!(item["requires_verification"], true);
    assert_eq!(item["options"], json!([]));
    assert_eq!(
        work_item_get(c.app.clone(), &format!("{path}&offset=1"), &token)
            .await
            .0,
        409
    );
    let other = Uuid::new_v4();
    assert_eq!(
        work_item_get(c.app.clone(), &format!("{ROOT}?domainId={other}"), &token)
            .await
            .0,
        404
    );
    assert_eq!(
        work_item_get(c.app.clone(), &format!("{ROOT}/{other}"), &token)
            .await
            .0,
        404
    );
    assert_eq!(
        work_item_get(c.app.clone(), &path, &c.token("workflow.execute"))
            .await
            .0,
        403
    );
    let old = direct_token(c.actor, "workflow.execute", &c.jwks.key_pair);
    assert_eq!(work_item_get(c.app.clone(), &path, &old).await.0, 401);
    for (field, value) in [
        ("token_use", json!("workflow_decision_human")),
        ("version", json!("v1")),
        ("type", json!("access")),
        ("nbf", json!(chrono::Utc::now().timestamp() - 5)),
        ("exp", json!(chrono::Utc::now().timestamp() + 90)),
        ("grant_epoch", json!(9_007_199_254_740_992_i64)),
        ("principal_type", json!("agent")),
        ("client_id", json!("wrong")),
        ("aud", json!(["svc-workflow", "unrelated"])),
        ("exp", json!(0)),
        ("grant_epoch", json!(c.epoch + 1)),
        ("sub", json!(other)),
    ] {
        let mut claims = c.claims();
        claims["scope"] = json!(READ);
        claims[field] = value;
        let code = work_item_get(c.app.clone(), &path, &c.sign(&claims))
            .await
            .0;
        assert!(matches!(code, 401 | 403), "{field} {code}");
    }
    c.success(id, "ADVANCE").await;
    assert_eq!(work_item_get(c.app.clone(), &page, &token).await.0, 409);
}

#[tokio::test]
async fn paired_claims_must_agree_with_distinct_ids_before_the_first_write() {
    let c = Case::new().await;
    let (_, id) = c.start().await;
    let item = c.item(id).await;
    let mut s = c.choice(&item, "ADVANCE");
    let now = chrono::Utc::now().timestamp();
    s.proof["exp"] = json!(now + 42);
    for field in ["iat", "exp", "jti"] {
        let mut claims = c.paired_claims(&s, WRITE);
        match field {
            "iat" => {
                claims["iat"] = json!(now - 2);
                claims["nbf"] = json!(now - 2);
            }
            "exp" => claims["exp"] = json!(now + 41),
            _ => claims["jti"] = s.proof["jti"].clone(),
        }
        assert_eq!(
            c.request(&c.app, &s, &c.sign(&claims), false).await.0,
            401,
            "{field}"
        );
        assert_eq!(c.request(&c.app, &s, &c.token(READ), true).await.0, 404);
    }
    assert_eq!(c.item(id).await, item);
    let created = c.post(&s).await;
    assert_eq!(created.0, 200);
    assert_eq!(c.request(&c.app, &s, &c.token(READ), true).await, created);
}

#[tokio::test]
async fn proof_binds_every_choice_and_original_key_without_becoming_a_bearer() {
    let c = Case::new().await;
    let (_, id) = c.start().await;
    let item = c.item(id).await;
    let valid = c.choice(&item, "ADVANCE");
    let ro = app_with_writes(c.pool.clone(), &c.jwks.url, vec![], false).layer(channel(c.domain));
    assert_eq!(
        c.request(&ro, &valid, &c.paired_token(&valid, WRITE), false)
            .await
            .0,
        403
    );
    assert_eq!(
        c.request(&c.app, &valid, &c.paired_token(&valid, READ), false)
            .await
            .0,
        403
    );
    assert_eq!(
        c.request(&c.app, &valid, &c.sign(&valid.proof), false)
            .await
            .0,
        401
    );
    for (field, value) in [
        ("idempotency_key", json!(Uuid::new_v4())),
        ("version", json!("v1")),
        ("type", json!("work_item_attestation")),
        ("nbf", json!(chrono::Utc::now().timestamp() - 5)),
        ("jti", json!("")),
        ("grant_epoch", json!(c.epoch + 1)),
        ("activation_id", json!(Uuid::new_v4())),
        ("domain_id", json!(Uuid::new_v4())),
        ("node_visit_id", json!(Uuid::new_v4())),
        ("definition_version_id", json!(Uuid::new_v4())),
        ("workflow_instance_id", json!(Uuid::new_v4())),
        ("transition_id", json!(Uuid::new_v4())),
        ("expected_state_version", json!(3)),
        ("entity_id", json!("revision")),
        ("revision", json!("2")),
        ("sha256", json!("a".repeat(64))),
        ("action_digest", json!("a".repeat(64))),
        ("submission_digest", json!("b".repeat(64))),
        ("exp", json!(chrono::Utc::now().timestamp() + 90)),
        ("exp", json!(1)),
    ] {
        let mut bad = c.choice(&item, "ADVANCE");
        bad.proof[field] = value;
        let (code, out) = c.post(&bad).await;
        assert!(
            matches!(code, 401 | 403 | 404 | 409 | 422),
            "{field} {code} {out}"
        );
    }
    let mut extra = c.choice(&item, "ADVANCE");
    extra.body["submission"] = json!({"extra":true});
    assert_eq!(c.post(&extra).await.0, 400);
    assert_eq!(c.item(id).await, item);
    let (code, out) = c.post(&valid).await;
    assert_eq!(code, 200, "{out}");
    assert_eq!(
        c.request(&ro, &valid, &c.token(READ), true).await,
        (200, out)
    );
    let mut new_confirm = valid;
    new_confirm.proof["jti"] = json!(Uuid::new_v4());
    assert_eq!(c.post(&new_confirm).await.0, 409);
}

#[tokio::test]
async fn two_writers_one_closure_and_no_cross_command_or_cross_domain_replay() {
    let c = Case::new().await;
    let (wf, id) = c.start().await;
    let item = c.item(id).await;
    let s = c.choice(&item, "ADVANCE");
    let (a, b) = tokio::join!(c.post(&s), c.post(&s));
    assert_eq!(a.0, 200, "{a:?} {b:?}");
    assert_eq!(a, b);
    let next = c.activation(uuid(&a.1["result"]["nextNodeVisitId"])).await;
    let item = c.item(next).await;
    let mut wrong = c.choice(&item, "ADVANCE");
    wrong.proof["jti"] = s.proof["jti"].clone();
    assert_eq!(c.post(&wrong).await.0, 409);
    wrong = c.choice(&item, "ADVANCE");
    wrong.key = s.key.clone();
    wrong.proof["idempotency_key"] = json!(s.key);
    assert_eq!(c.post(&wrong).await.0, 409);
    assert_eq!(c.request(&c.app, &wrong, &c.token(READ), true).await.0, 404);
    wrong.key=sqlx::query_scalar("SELECT idempotency_key FROM workflow_command_receipts WHERE command_id IN
        (SELECT command_id FROM workflow_events WHERE workflow_instance_id=$1 AND event_sequence=1)")
        .bind(wf).fetch_one(&c.pool).await.unwrap();
    wrong.proof["idempotency_key"] = json!(wrong.key);
    assert_eq!(c.post(&wrong).await.0, 409);
    assert_eq!(c.request(&c.app, &wrong, &c.token(READ), true).await.0, 404);
    let s1 = c.choice(&item, "TERMINATE");
    let s2 = c.choice(&item, "ADVANCE");
    let (x, y) = tokio::join!(c.post(&s1), c.post(&s2));
    assert!(matches!((x.0, y.0), (200, 409) | (409, 200)), "{x:?} {y:?}");
    let n: (i64,i64) = sqlx::query_as(
        "SELECT count(*),count(successful_activation_id) FROM workflow_human_work_item_commands WHERE activation_id=$1",
    )
    .bind(next)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(n, (2, 1));
    let token = c.token(READ);
    for (req, reply) in [(&s1, x), (&s2, y)] {
        // Successful lookup is distinct from an accepted command.
        assert_eq!(reply.1["status"], reply.0);
        assert_eq!(c.request(&c.app, req, &token, true).await, (200, reply.1));
    }
    grant(&c.pool, c.domain, c.actor, "revoke").await;
    assert_eq!(c.request(&c.app, &s, &token, true).await.0, 403);
    grant(&c.pool, c.domain, c.actor, "read").await;
    assert_eq!(c.request(&c.app, &s, &token, true).await.0, 403);
}

#[tokio::test]
async fn return_reentry_cannot_reuse_a_signature_or_escape_the_native_budget() {
    let c = Case::new().await;
    let (wf, mut id) = c.start().await;
    let mut last_return = None;
    for i in 1..=3 {
        let (old, advanced) = c.success(id, "ADVANCE").await;
        let next = c
            .activation(uuid(&advanced["result"]["nextNodeVisitId"]))
            .await;
        let (s, returned) = c.success(next, "RETURN").await;
        let result = &returned["result"];
        let expected = 1 + 2 * i + i32::from(i == 3);
        assert_eq!(result["workflowStateVersion"], expected, "{result}");
        assert_eq!(result["eventSequence"], expected);
        let event: (Uuid, String, i32) = sqlx::query_as(
            "SELECT event_id,event_type::text,new_workflow_state_version FROM workflow_events
            WHERE workflow_instance_id=$1 AND event_sequence=$2",
        )
        .bind(wf)
        .bind(expected)
        .fetch_one(&c.pool)
        .await
        .unwrap();
        assert_eq!(uuid(&result["eventId"]), event.0);
        assert_eq!(
            event.1,
            if i == 3 {
                "ASSISTANCE_REQUESTED"
            } else {
                "WORKFLOW_TRANSITION_COMMITTED"
            }
        );
        assert_eq!(event.2, expected);
        assert_eq!(result["assistanceCaseId"].is_string(), i == 3);
        assert_eq!(
            c.request(&c.app, &s, &c.token(READ), true).await,
            (200, returned.clone())
        );
        id = c.activation(uuid(&result["nextNodeVisitId"])).await;
        assert_ne!(id, old.id);
        assert_eq!(c.post(&old).await, (200, advanced));
        let current = c.item(id).await;
        assert_eq!(current["requires_verification"], i == 3);
        assert_eq!(current["workflow_state_version"], expected);
        last_return = Some((s, returned));
    }
    let n:i64=sqlx::query_scalar("SELECT count(*) FROM workflow_assistance_cases WHERE workflow_instance_id=$1 AND status='OWNER_PENDING'")
        .bind(wf).fetch_one(&c.pool).await.unwrap();
    assert_eq!(n, 1);
    let (same_key, last) = last_return.unwrap();
    let case_id = uuid(&last["result"]["assistanceCaseId"]);
    use svc_workflow::domain::workflow_instance::assistance::{
        AssistancePayload, ResolveAssistanceCommand,
    };
    svc_workflow::application::workflow_instance::assistance::resolve_assistance(
        &c.pool,
        ResolveAssistanceCommand {
            principal_id: PrincipalId::from_uuid(c.actor),
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".into(),
            assistance_case_id: AssistanceCaseId::from_uuid(case_id),
            expected_workflow_state_version: 8,
            resolution: AssistancePayload {
                message: "resolved by owner".into(),
                supporting_payload: None,
            },
        },
    )
    .await
    .unwrap();
    let (_, advance) = c.success(id, "ADVANCE").await;
    let terminal_choice = c
        .activation(uuid(&advance["result"]["nextNodeVisitId"]))
        .await;
    let next = c.item(terminal_choice).await;
    assert!(!next["options"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["effect"] == "RETURN"));
    // Even a freshly bound request cannot reset the count on a new Visit.
    let mut attempt = c.choice(&next, "ADVANCE");
    attempt.proof["transition_id"] = same_key.proof["transition_id"].clone();
    attempt.body["transitionId"] = same_key.body["transitionId"].clone();
    let (status, rejected) = c.post(&attempt).await;
    assert_eq!(status, 409, "{rejected}");
    assert_eq!(rejected["error"]["code"], "return_policy_exhausted");
    assert_eq!(c.post(&attempt).await, (409, rejected.clone()));
    assert_eq!(
        c.request(&c.app, &attempt, &c.token(READ), true).await,
        (200, rejected)
    );
    attempt.proof["jti"] = json!(Uuid::new_v4());
    assert_eq!(
        c.post(&attempt).await.1["error"]["code"],
        "work_item_conflict"
    );
    assert_eq!(c.item(terminal_choice).await, next);
    assert_eq!(
        c.request(&c.app, &same_key, &c.token(READ), true).await,
        (200, last)
    );
}

#[tokio::test]
async fn rollback_allows_receipt_reads_and_refuses_new_confirmations() {
    let c = Case::new().await;
    let (_, id) = c.start().await;
    let item = c.item(id).await;
    let s = c.choice(&item, "ADVANCE");
    let disabled = paired(c.domain, &c.pool, &c.jwks.url, None, None);
    assert_eq!(
        c.request(&disabled, &s, &c.paired_token(&s, WRITE), false)
            .await
            .0,
        403
    );
    assert_eq!(c.request(&disabled, &s, &c.token(READ), true).await.0, 404);
    assert_eq!(c.item(id).await, item);
    let out = c.post(&s).await;
    assert_eq!(out.0, 200);
    assert_eq!(c.request(&disabled, &s, &c.token(READ), true).await, out);
    assert_eq!(
        c.request(&disabled, &s, &c.paired_token(&s, READ), false)
            .await,
        out
    );
    // A real second read grant for the same subject does not move the receipt.
    let (_, different) = common::seed_principal_domain_with_owner(&c.pool).await;
    let epoch = grant(&c.pool, different, c.actor, "read").await;
    let mut current = c.claims();
    current["scope"] = json!(READ);
    current["domain_id"] = json!(different);
    current["grant_epoch"] = json!(epoch);
    let other = c.sign(&current);
    assert_eq!(c.request(&c.app, &s, &other, true).await.0, 403);
    let outside = paired(different, &c.pool, &c.jwks.url, Some("test-client"), None);
    assert_eq!(
        work_item_get(
            outside.clone(),
            &format!("{ROOT}?domainId={different}"),
            &other
        )
        .await
        .0,
        200
    );
    assert_eq!(c.request(&outside, &s, &other, true).await.0, 404);
}

#[tokio::test]
async fn no_ordinary_machine_submission_on_an_opted_in_human_visit() {
    let c = Case::new().await;
    let (wf, id) = c.start().await;
    let item = c.item(id).await;
    let s = c.choice(&item, "ADVANCE");
    let direct=svc_workflow::application::workflow_instance::execute_transition::execute_workflow_transition(
       &c.pool,common::admitting_gate(),ExecuteWorkflowTransitionCommand{
           principal_id:PrincipalId::from_uuid(c.actor),idempotency_key:Uuid::new_v4().to_string(),
           command_schema_version:"v1".into(),workflow_instance_id:WorkflowInstanceId::from_uuid(wf),
           transition_definition_id:TransitionId::from_uuid(uuid(&s.body["transitionId"])),
           expected_workflow_state_version:1,submission_payload:None
       }).await;
    assert!(matches!(direct,Err(svc_workflow::domain::workflow_instance::errors::ExecuteWorkflowTransitionError::TransitionNotApplicable(_))));
    assert_eq!(c.item(id).await, item);
    assert_eq!(c.post(&s).await.0, 200);
}

#[tokio::test]
async fn grant_change_serializes_before_submission_and_processing_is_never_taken_over() {
    let c = Case::new().await;
    let (_, id) = c.start().await;
    let item = c.item(id).await;
    let s = c.choice(&item, "ADVANCE");
    let command = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workflow_command_receipts
          (command_id,principal_id,idempotency_key,command_type,request_hash,receipt_status)
          VALUES ($1,$2,$3,'SUBMIT_HUMAN_WORK_ITEM',$4,'PROCESSING')",
    )
    .bind(command)
    .bind(c.actor)
    .bind(&s.key)
    .bind("a".repeat(64))
    .execute(&c.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO workflow_human_work_item_commands
          (command_id,activation_id,transition_id,domain_id,grant_epoch,confirmation_issuer,confirmation_id,action_digest)
          VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
          .bind(command).bind(id).bind(uuid(&s.proof["transition_id"])).bind(c.domain).bind(c.epoch)
          .bind("auth-service").bind(s.proof["jti"].as_str().unwrap()).bind(s.body["action_digest"].as_str().unwrap())
          .execute(&c.pool).await.unwrap();
    assert_eq!(c.request(&c.app, &s, &c.token(READ), true).await.0, 503);
    assert_eq!(c.post(&s).await.0, 409);
    assert_eq!(c.item(id).await, item);
    let other = c.choice(&item, "ADVANCE");
    let mut revoke = c.pool.begin().await.unwrap();
    grant_tx(&mut revoke, c.domain, c.actor, "read").await;
    let fut = c.post(&other);
    tokio::pin!(fut);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), &mut fut)
            .await
            .is_err()
    );
    revoke.commit().await.unwrap();
    assert_eq!(fut.await.0, 403);
    let facts:(i64,i64)=sqlx::query_as("SELECT
        (SELECT count(*) FROM workflow_command_receipts WHERE principal_id=$1 AND idempotency_key=$2),
        (SELECT count(*) FROM workflow_activation_closures WHERE activation_id=$3)")
        .bind(c.actor).bind(&other.key).bind(id).fetch_one(&c.pool).await.unwrap();
    assert_eq!(facts, (0, 0));
}

#[tokio::test]
async fn escalation_insert_failure_rolls_back_activation_command_and_event() {
    let c = Case::new().await;
    let (wf, mut id) = c.start().await;
    for _ in 0..2 {
        for effect in ["ADVANCE", "RETURN"] {
            let (_, out) = c.success(id, effect).await;
            id = c.activation(uuid(&out["result"]["nextNodeVisitId"])).await;
        }
    }
    let (_, out) = c.success(id, "ADVANCE").await;
    id = c.activation(uuid(&out["result"]["nextNodeVisitId"])).await;
    let item = c.item(id).await;
    let s = c.choice(&item, "RETURN");
    // Connection-local fixture. Refuse only this test's new escalation,
    // after the native transition. No DDL touches the shared schema.
    let isolated = sqlx::postgres::PgPoolOptions::new()
        .after_connect(move |conn, _| {
            Box::pin(async move {
                sqlx::query(&format!(
                    "CREATE TEMP VIEW workflow_assistance_cases AS
           SELECT * FROM workflow_assistance_cases WHERE workflow_instance_id <> '{wf}'::uuid
           WITH LOCAL CHECK OPTION"
                ))
                .execute(conn)
                .await?;
                Ok(())
            })
        })
        .connect(&common::test_database_url())
        .await
        .unwrap();
    let restricted = paired(c.domain, &isolated, &c.jwks.url, Some("test-client"), None);
    let (status, body) = c
        .request(&restricted, &s, &c.paired_token(&s, WRITE), false)
        .await;
    isolated.close().await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(c.item(id).await, item);
    let counts:(i64,i64,i64)=sqlx::query_as(
       "SELECT (SELECT count(*) FROM workflow_events WHERE workflow_instance_id=$1),
               (SELECT count(*) FROM workflow_activation_closures WHERE activation_id=$2),
               (SELECT count(*) FROM workflow_command_receipts WHERE principal_id=$3 AND idempotency_key=$4)")
       .bind(wf).bind(id).bind(c.actor).bind(&s.key).fetch_one(&c.pool).await.unwrap();
    assert_eq!(counts, (6, 0, 0));
}

#[cfg(unix)]
#[tokio::test]
async fn current_material_is_not_a_lock_and_a_changed_revision_preserves_the_task() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use svc_workflow::domain::definition::digest::compute_json_digest;
    let mut c = Case::new().await;
    let pointer = json!({"entityId":"entity_a","revision":"8","sha256":"b".repeat(64)});
    let fixed = json!({"selected":true});
    let edge = json!({"humanWorkItem":{"material":"required","submission":fixed}});
    let (wf, id) = c
        .seed(
            Some(edge.clone()),
            json!({"workItemMaterial":pointer}),
            c.actor,
        )
        .await;
    assert_eq!(c.item(id).await["requires_verification"], true);
    let (_, missing) = c.seed(Some(edge.clone()), json!({}), c.actor).await;
    let (_, invalid) = c
        .seed(
            Some(edge),
            json!({"workItemMaterial":{
        "entityId":"../mutable","revision":"9","sha256":"a".repeat(64)}}),
            c.actor,
        )
        .await;
    let socket = std::env::temp_dir().join(format!("{}.sock", Uuid::new_v4().simple()));
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    let state = Arc::new(AtomicUsize::new(0));
    let stage = state.clone();
    let expected = pointer.clone();
    let lock = Uuid::new_v4();
    let app = axum::Router::new().route(
        "/verify",
        axum::routing::post(
            move |h: axum::http::HeaderMap, axum::Json(q): axum::Json<Value>| {
                let (expected, stage) = (expected.clone(), stage.clone());
                async move {
                    assert!(
                        h.get("authorization").is_none()
                            && h.get("work-item-confirmation").is_none()
                    );
                    assert_eq!(q["material"], expected);
                    assert_eq!(q["activationId"], json!(id));
                    let state = match stage.load(Ordering::SeqCst) {
                        0 => "current",
                        1 => "different_revision",
                        2 if q["hold"]["lockId"] == json!(lock)
                            && q["hold"]["idempotencyKey"].is_string()
                            && q["hold"]["action_digest"].is_string() =>
                        {
                            "held_until_reconciled"
                        }
                        _ => "unavailable",
                    };
                    axum::Json(
                        json!({"request_sha256":compute_json_digest(&q).unwrap(),"state":state}),
                    )
                }
            },
        ),
    );
    let serving = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    c.app = paired(
        c.domain,
        &c.pool,
        &c.jwks.url,
        Some("test-client"),
        Some(socket.clone()),
    );
    for absent in [invalid, missing] {
        assert_eq!(c.item(absent).await["requires_verification"], true);
    }
    let item = c.item(id).await;
    let mut s = c.choice(&item, "ADVANCE");
    let hash = compute_json_digest(&fixed).unwrap();
    let expected_digest = compute_json_digest(&json!([
        "hwi/1",
        c.domain,
        c.actor,
        c.epoch.to_string(),
        wf,
        item["definition_version_id"],
        item["node_visit_id"],
        id,
        "1",
        s.body["transitionId"],
        "ADVANCE",
        "entity_a",
        "8",
        pointer["sha256"],
        hash
    ]))
    .unwrap();
    assert_eq!(s.body["action_digest"], expected_digest);
    let refusal = c.post(&s).await;
    assert_eq!(refusal.0, 422);
    assert_eq!(c.post(&s).await, refusal);
    assert_eq!(refusal.1["status"], 422);
    assert_eq!(
        c.request(&c.app, &s, &c.token(READ), true).await,
        (200, refusal.1.clone())
    );
    s.proof["material_lock_id"] = json!(lock);
    assert_eq!(c.post(&s).await.0, 409);
    assert_eq!(
        c.request(&c.app, &s, &c.token(READ), true).await,
        (200, refusal.1)
    );
    // A different key must also have its own independent confirmation.
    s.key = Uuid::new_v4().to_string();
    s.proof["idempotency_key"] = json!(s.key);
    assert_eq!(c.post(&s).await.0, 409);
    s = c.choice(&item, "ADVANCE");
    s.proof["material_lock_id"] = json!(lock);
    // A point-in-time "current" read never substitutes for a hold.
    assert_eq!(c.post(&s).await.0, 503);
    state.store(1, Ordering::SeqCst);
    assert_eq!(c.item(id).await["options"], json!([]));
    assert_eq!(c.post(&s).await.0, 503);
    assert_eq!(c.request(&c.app, &s, &c.token(READ), true).await.0, 404);
    // A receipt miss alone proves nothing. The fixture also observes the
    // primary rollback and the original peer's exact hold, then checks that
    // only the same signed request can commit on the held branch.
    let reserved: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM workflow_command_receipts
        WHERE principal_id=$1 AND idempotency_key=$2)",
    )
    .bind(c.actor)
    .bind(&s.key)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert!(!reserved);
    let held = s;
    state.store(2, Ordering::SeqCst);
    let (status, out) = c.post(&held).await;
    assert_eq!(status, 200, "{out}");
    assert!(out["result"]["submissionId"].is_string());
    state.store(3, Ordering::SeqCst);
    serving.abort();
    let _ = serving.await;
    std::fs::remove_file(socket).unwrap();
    assert_eq!(
        c.request(&c.app, &held, &c.token(READ), true).await,
        (200, out.clone())
    );
    assert_eq!(c.post(&held).await, (200, out));
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_submissions WHERE workflow_instance_id=$1",
    )
    .bind(wf)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn human_choice_creates_one_eligible_machine_successor_and_never_reissues_its_kick() {
    let mut c = Case::new().await;
    let agent = seed_agent(&c.pool).await;
    seed_domain_member(&c.pool, c.domain, agent).await;
    c.epoch = grant(&c.pool, c.domain, c.actor, "submit").await;
    let (wf, id) = c
        .seed(
            Some(json!({"humanWorkItem":{"material":"none","submission":null}})),
            json!({}),
            agent,
        )
        .await;
    let before:(String,Uuid,bool,i32)=sqlx::query_as(
        "SELECT role,holder_id,next_trigger_at IS NULL AND trigger_kind IS NULL,recovery_remaining
         FROM workflow_custody WHERE workflow_instance_id=$1")
        .bind(wf).fetch_one(&c.pool).await.unwrap();
    assert_eq!(before,("HU".into(),c.actor,true,2));
    let (s, out) = c.success(id, "ADVANCE").await;
    let next = uuid(&out["result"]["nextNodeVisitId"]);
    assert_eq!(
        activation_state(&c.pool, next).await,
        (Some("DISPATCH_INTENT".to_string()), Some(false))
    );
    let after:(String,Uuid,i32,i64)=sqlx::query_as(
        "SELECT role,holder_id,recovery_remaining,assistance_used FROM workflow_custody
         WHERE workflow_instance_id=$1 AND node_visit_id=$2 AND trigger_kind='SLA'")
        .bind(wf).bind(next).fetch_one(&c.pool).await.unwrap();
    assert_eq!(after,("AG".into(),agent,1,0));
    let machine_activation = c.activation(next).await;
    assert_eq!(
        work_item_get(
            c.app.clone(),
            &format!("{ROOT}/{machine_activation}"),
            &c.token(READ)
        )
        .await
        .0,
        404
    );
    assert_eq!(c.post(&s).await, (200, out));
    let kicks:i64=sqlx::query_scalar("SELECT count(*) FROM workflow_outbox WHERE outbox_kind='EXECUTION_KICK' AND workflow_instance_id=$1")
       .bind(wf).fetch_one(&c.pool).await.unwrap();
    assert_eq!(kicks, 1);
}

#[tokio::test]
async fn only_a_bound_human_terminal_submission_can_release_the_dependent() {
    let c = Case::new().await;
    let fixed = json!({"selected":true});
    let (version, _, _, _, _, _, edge, _) = seed_v1_configured(
        &c.pool,
        c.domain,
        c.actor,
        Some(json!({"humanWorkItem":{"material":"none","submission":fixed}})),
        None,
        Some(json!({"type":"object","required":["selected"]})),
    )
    .await;
    let (source, visit, _) =
        create_with_context(&c.pool, c.actor, c.domain, version, json!({})).await;
    let schema = json!({"type":"object","x-workflow-prerequisite-v1":true,
       "required":["workflowPrerequisite"],
       "properties":{"workflowPrerequisite":svc_workflow::domain::definition::prerequisite::property_schema()}});
    let (dv, ..) = seed_v1_configured(&c.pool, c.domain, c.actor, None, Some(schema), None).await;
    let (dependent, _, _) = create_with_context(
        &c.pool,
        c.actor,
        c.domain,
        dv,
        json!({"workflowPrerequisite":{"kind":"TERMINAL_SUBMISSION",
         "workflowInstanceId":source,"definitionVersionId":version,"transitionId":edge}}),
    )
    .await;
    let path = format!("/internal/v1/workflow-instances/{dependent}/readiness");
    let token = direct_token(c.actor, "workflow.read", &c.jwks.key_pair);
    let read = || do_get(c.app.clone(), &path, &token);
    let (code, initial) = read().await;
    assert_eq!(code, 200, "{initial}");
    assert_eq!(initial["prerequisiteReadiness"]["status"], "WAITING");
    let (_, first) = c.success(c.activation(visit).await, "ADVANCE").await;
    assert_eq!(read().await, (200, initial));
    let id = c
        .activation(uuid(&first["result"]["nextNodeVisitId"]))
        .await;
    let (s, terminal) = c.success(id, "ADVANCE").await;
    assert_eq!(terminal["result"]["nextNodeVisitId"], Value::Null);
    let (code, ready) = read().await;
    let proof = &ready["prerequisiteReadiness"];
    assert_eq!(code, 200, "{ready}");
    assert_eq!(proof["status"], "READY", "{ready}");
    assert_eq!(proof["eventId"], terminal["result"]["eventId"]);
    assert_eq!(proof["submissionId"], terminal["result"]["submissionId"]);
    assert_eq!(proof["submissionSha256"], s.proof["submission_digest"]);
    // Deliberately break the binding in the private test database. An event
    // and a command name alone are never enough to release the dependent.
    let damaged = sqlx::query(
        "UPDATE workflow_human_work_item_commands
       SET successful_activation_id=NULL WHERE successful_activation_id=$1",
    )
    .bind(id)
    .execute(&c.pool)
    .await
    .unwrap();
    assert_eq!(damaged.rows_affected(), 1);
    let (code, unknown) = read().await;
    assert_eq!(code, 200);
    assert_eq!(unknown["prerequisiteReadiness"]["status"], "UNKNOWN");
    assert_eq!(
        unknown["prerequisiteReadiness"]["reason"],
        "LINEAGE_INCONSISTENT"
    );
    assert!(unknown["prerequisiteReadiness"]
        .get("submissionId")
        .is_none());
    assert_eq!(c.request(&c.app, &s, &c.token(READ), true).await.0, 503);
}

#[tokio::test]
async fn independently_resolved_question_requires_neither_a_fabricated_answer_nor_a_link() {
    use svc_workflow::application::workflow_instance::assistance as actions;
    use svc_workflow::domain::workflow_instance::assistance::{
        AssistancePayload, EscalateAssistanceCommand, RequestAssistanceCommand,
        ResolveAssistanceCommand,
    };
    use svc_workflow::store::postgres::decision_handoff as decisions;
    let mut c = Case::new().await;
    let designated = Uuid::new_v4();
    decisions::set_domain_cohort(&c.pool, c.domain, true, c.actor)
        .await
        .unwrap();
    decisions::set_human_designation(&c.pool, c.domain, designated, true, c.actor)
        .await
        .unwrap();
    let (wf, id) = c.start().await;
    let visit = c.item(id).await["node_visit_id"].clone();
    let principal = PrincipalId::from_uuid(c.actor);
    let req = actions::request_assistance(
        &c.pool,
        RequestAssistanceCommand {
            principal_id: principal,
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(wf),
            current_node_visit_id: NodeVisitId::from_uuid(uuid(&visit)),
            expected_workflow_state_version: 1,
            request: AssistancePayload {
                message: "selection required".into(),
                supporting_payload: None,
            },
        },
        5,
    )
    .await
    .unwrap();
    let case = req.assistance_case_id;
    let route=decisions::put_decision_routing(&c.pool,c.actor,case,serde_json::from_value(json!({
        "expectedWorkflowStateVersion":2,"expectedDecisionRevision":0,"classification":"PERSONAL_DECISION",
        "evidenceRefs":[{"sourceType":"acceptance","id":"proof-a"}],
        "disposition":{"kind":"PERSONAL_DECISION","responsiblePrincipalId":designated},
        "questionDraft":{"recipientDesignationRef":designated,"prompt":"Confirm choice?",
            "options":[{"optionId":"option_a","label":"Accept","consequence":"Continue"},
                       {"optionId":"DECLINE","label":"Decline","consequence":"Hold"}]}
    })).unwrap()).await.unwrap();
    work_item_evidence::attest(&c.pool, case, "acceptance", "proof-a", None).await;
    let reference = AssistanceCaseId::from_uuid(case);
    let escalation=actions::escalate_assistance_to_human(&c.pool,EscalateAssistanceCommand{
        principal_id:principal,idempotency_key:Uuid::new_v4().to_string(),command_schema_version:"v1".into(),
        assistance_case_id:reference,expected_workflow_state_version:2,
        escalation:AssistancePayload{message:"verify".into(),supporting_payload:Some(json!({
            "decisionRouting":{"decisionRevision":route.decision_revision,"questionDraftDigest":route.question_draft_digest}
        }))}
    }).await.unwrap();
    assert_eq!(escalation.workflow_state_version, 3);
    c.epoch = grant(&c.pool, c.domain, c.actor, "submit").await;
    assert_eq!(c.item(id).await["options"], json!([]));
    actions::resolve_assistance(
        &c.pool,
        ResolveAssistanceCommand {
            principal_id: principal,
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".into(),
            assistance_case_id: reference,
            expected_workflow_state_version: 3,
            resolution: AssistancePayload {
                message: "independent owner action".into(),
                supporting_payload: None,
            },
        },
    )
    .await
    .unwrap();
    let (_, out) = c.success(id, "ADVANCE").await;
    assert_eq!(out["result"]["workflowStateVersion"], 5);
    let facts: (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*),count(a.verification_receipt_id),count(l.resolve_event_id)
         FROM workflow_decision_questions q
         LEFT JOIN workflow_decision_answers a USING(question_id)
         LEFT JOIN workflow_decision_resolution_links l USING(question_id)
         WHERE q.assistance_case_id=$1",
    )
    .bind(case)
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(facts, (1, 0, 0));
}
