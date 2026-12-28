//! CTR-SWER-001..003. Use the real authority, command and fresh migrated PG.
//! Capture only the database outcome of the lost opening response.
use super::*;
use sha2::{Digest, Sha256};

const KEY: &str = "ab34ab34ab34ab34ab34ab34ab34ab34ab34ab34ab34ab34ab34ab34ab34ab34";
const REASON: &str = "ATTEMPTS_EXHAUSTED";

struct Fixture {
    pool: PgPool,
    database: String,
    app: axum::Router,
    signer: common::MockJwksServer,
    actor: Uuid,
    domain: Uuid,
    owner: Uuid,
    instance: Uuid,
    visit: Uuid,
    intent: Uuid,
    last: String,
    case_id: Uuid,
    token: String,
}

impl Fixture {
    async fn open() -> Self {
        let fixture_url =
            std::env::var("TEST_DATABASE_URL").expect("isolated migrated PG required");
        let opts = fixture_url
            .parse::<sqlx::postgres::PgConnectOptions>()
            .unwrap();
        assert!(
            opts.get_socket().is_some()
                || matches!(opts.get_host(), "127.0.0.1" | "::1" | "localhost")
        );
        let database = format!("issued_{}", Uuid::new_v4().simple());
        let admin = PgPool::connect(&common::admin_database_url())
            .await
            .unwrap();
        sqlx::query(&format!("CREATE DATABASE {database}"))
            .execute(&admin)
            .await
            .unwrap();
        admin.close().await;
        let url = format!("{}/{database}", common::test_database_base());
        let pool = PgPool::connect(&url).await.unwrap();
        sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
            .await
            .unwrap()
            .run(&pool)
            .await
            .unwrap();
        let signer = common::MockJwksServer::start().await;
        let (_, domain) = common::seed_principal_and_domain(&pool).await;
        let owner = seed_agent(&pool).await;
        common::seed_domain_owner(&pool, domain, owner).await;
        let creator = seed_agent(&pool).await;
        seed_domain_member(&pool, domain, creator).await;
        let actor = seed_agent(&pool).await;
        grant_scheduler_read(&pool, actor).await;
        let token = direct_token(actor, "workflow.execute", &signer.key_pair);
        let (def, ..) = seed_v1_definition(&pool, domain, seed_agent(&pool).await).await;
        let (instance, visit, version) = create_instance(&pool, creator, domain, def).await;
        assert_eq!(version, 1);
        let intent: Uuid = sqlx::query_scalar(
            "SELECT activation_id FROM workflow_activations
              WHERE workflow_instance_id=$1 AND node_visit_id=$2 AND activation_kind='DISPATCH_INTENT'",
        )
            .bind(instance).bind(visit).fetch_one(&pool).await.unwrap();
        let last = format!(
            "wfeat-{}",
            hex::encode(&Sha256::digest(format!("{visit}#gen3"))[..12])
        );
        let app = build_app_with_policy(pool.clone(), &signer.url, 3);
        let body = json!({"nodeVisitId":visit,"dispatchIntentId":intent,"lastAttemptId":last,"attemptCount":3,"reason":REASON});
        let req = Request::post(format!(
            "/internal/v1/workflow-instances/{instance}/execution-escalations"
        ))
        .header("authorization", format!("Bearer {token}"))
        .header("idempotency-key", KEY)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
        drop(app.oneshot(req).await.unwrap());
        pool.close().await;
        let pool = PgPool::connect(&url).await.unwrap();
        let app = build_app_with_policy(pool.clone(), &signer.url, 3);
        let case_id = sqlx::query_scalar(
            "SELECT assistance_case_id FROM workflow_assistance_cases
              WHERE status='OWNER_PENDING' AND node_visit_id=$1",
        )
        .bind(visit)
        .fetch_one(&pool)
        .await
        .unwrap();
        Self {
            pool,
            database,
            app,
            signer,
            actor,
            domain,
            owner,
            instance,
            visit,
            intent,
            last,
            case_id,
            token,
        }
    }
    async fn close(self) {
        self.pool.close().await;
        let admin = PgPool::connect(&common::admin_database_url())
            .await
            .unwrap();
        sqlx::query(&format!("DROP DATABASE {}", self.database))
            .execute(&admin)
            .await
            .unwrap();
        admin.close().await;
    }
    fn path(&self) -> String {
        format!(
            concat!(
                "/internal/v1/workflow-instances/{}/execution-escalation-receipt",
                "?nodeVisitId={}&dispatchIntentId={}&attemptCount=3&lastAttemptId={}"
            ),
            self.instance, self.visit, self.intent, self.last
        )
    }
    fn request(&self) -> Request<Body> {
        get(&self.path(), &self.token, KEY)
    }
    fn expected(&self) -> Value {
        json!({"evidence":{"idempotencyKey":KEY,"workflowInstanceId":self.instance,
            "nodeVisitId":self.visit,"dispatchIntentId":self.intent,"attemptCount":3,"lastAttemptId":self.last,
            "reason":REASON,"assistanceCaseId":self.case_id,"ownerPrincipalId":self.owner,
            "requestedByPrincipalId":self.actor,"workflowStateVersion":2,"eventSequence":2}})
    }
    async fn state(&self) -> Value {
        sqlx::query_scalar(
            "SELECT jsonb_build_array(
          (SELECT jsonb_agg(to_jsonb(t) ORDER BY command_id) FROM workflow_command_receipts t),
          (SELECT jsonb_agg(to_jsonb(t) ORDER BY event_sequence) FROM workflow_events t),
          (SELECT jsonb_agg(to_jsonb(t)) FROM workflow_instances t),
          (SELECT jsonb_agg(to_jsonb(t)) FROM workflow_assistance_cases t),
          (SELECT jsonb_agg(to_jsonb(t)) FROM workflow_activations t),
          (SELECT jsonb_agg(to_jsonb(t)) FROM workflow_activation_closures t),
          (SELECT jsonb_agg(to_jsonb(t) ORDER BY id) FROM workflow_timers t),
          (SELECT jsonb_agg(to_jsonb(t) ORDER BY outbox_id) FROM workflow_outbox t))",
        )
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

fn get(path: &str, token: &str, key: &str) -> Request<Body> {
    Request::get(path)
        .header("authorization", format!("Bearer {token}"))
        .header("idempotency-key", key)
        .body(Body::empty())
        .unwrap()
}

async fn send(app: axum::Router, request: Request<Body>, expected: u16) -> Value {
    let resp = app.oneshot(request).await.unwrap();
    assert_eq!(resp.status().as_u16(), expected);
    if expected == 200 {
        assert_eq!(resp.headers()["cache-control"], "no-store");
    }
    let data = to_bytes(resp.into_body(), 8192).await.unwrap();
    let value: Value = serde_json::from_slice(&data).unwrap();
    if expected != 200 {
        assert!(value.get("evidence").is_none());
    }
    value
}

#[tokio::test]
async fn committed_self_read_survives_lost_reply() {
    let x = Fixture::open().await;
    let before = x.state().await;
    for _ in 0..2 {
        assert_eq!(send(x.app.clone(), x.request(), 200).await, x.expected());
    }
    assert_eq!(before, x.state().await);
    x.close().await;
}

#[path = "receipt_access.rs"]
mod access;

#[tokio::test]
async fn mismatches_are_empty_and_owner_change_at_same_version_invalidates() {
    let x = Fixture::open().await;
    let other = seed_agent(&x.pool).await;
    grant_scheduler_read(&x.pool, other).await;
    let other_token = direct_token(other, "workflow.execute", &x.signer.key_pair);
    let key = "c".repeat(64);
    let path = x.path();
    let before = x.state().await;
    for req in [
        get(&path, &other_token, KEY),
        get(&path, &x.token, &key),
        get(
            &path.replace(&x.instance.to_string(), &Uuid::new_v4().to_string()),
            &x.token,
            KEY,
        ),
        get(
            &path.replace(&x.visit.to_string(), &Uuid::new_v4().to_string()),
            &x.token,
            KEY,
        ),
        get(
            &path.replace(&x.intent.to_string(), &Uuid::new_v4().to_string()),
            &x.token,
            KEY,
        ),
        get(
            &path.replace("attemptCount=3", "attemptCount=4"),
            &x.token,
            KEY,
        ),
        get(
            &path.replace(&x.last, "wfeat-000000000000000000000000"),
            &x.token,
            KEY,
        ),
    ] {
        assert_eq!(
            send(x.app.clone(), req, 200).await,
            json!({"evidence":null})
        );
    }
    assert_eq!(before, x.state().await);
    // A second command reaches the existing case but is not its issuer.
    let (status, body) = do_post(
        x.app.clone(),
        &format!(
            "/internal/v1/workflow-instances/{}/execution-escalations",
            x.instance
        ),
        &x.token,
        json!({"nodeVisitId":x.visit,"dispatchIntentId":x.intent,"reason":REASON,
            "lastAttemptId":x.last,"attemptCount":3}),
        &key,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["escalated"], false);
    assert_eq!(body["assistanceCaseId"], json!(x.case_id));
    let before = x.state().await;
    assert_eq!(
        send(x.app.clone(), get(&path, &x.token, &key), 200).await,
        json!({"evidence":null})
    );
    assert_eq!(send(x.app.clone(), x.request(), 200).await, x.expected());
    sqlx::query("UPDATE domain_role_bindings SET enabled=false, disabled_at=now() WHERE domain_id=$1 AND role_key='DOMAIN_OWNER'")
        .bind(x.domain).execute(&x.pool).await.unwrap();
    common::seed_domain_owner(&x.pool, x.domain, other).await;
    assert_eq!(
        send(x.app.clone(), x.request(), 200).await,
        json!({"evidence":null})
    );
    assert_eq!(before, x.state().await);
    x.close().await;
}

#[tokio::test]
async fn resolution_and_visit_replacement_retire_the_original_evidence() {
    let x = Fixture::open().await;
    let owner = direct_token(x.owner, "workflow.execute", &x.signer.key_pair);
    let (status, _) = do_post(
        x.app.clone(),
        &format!("/internal/v1/assistance-cases/{}/resolve", x.case_id),
        &owner,
        json!({"expectedWorkflowStateVersion":2,"resolution":{"message":"resolved"}}),
        "resolve-fixture",
    )
    .await;
    assert_eq!(status, 200);
    let before = x.state().await;
    assert_eq!(
        send(x.app.clone(), x.request(), 200).await,
        json!({"evidence":null})
    );
    assert_eq!(before, x.state().await);
    let (actor, advance): (Uuid, Uuid) = sqlx::query_as(
        "SELECT i.created_by_principal_id,t.transition_id FROM workflow_instances i
           JOIN workflow_transition_definitions t USING(definition_version_id)
          WHERE i.workflow_instance_id=$1 AND t.transition_key='advance-1'",
    )
    .bind(x.instance)
    .fetch_one(&x.pool)
    .await
    .unwrap();
    transition(&x.pool, actor, x.instance, 3, advance, 3)
        .await
        .unwrap();
    assert_ne!(
        sqlx::query_scalar::<_, Uuid>(
            "SELECT current_node_visit_id FROM workflow_instances WHERE workflow_instance_id=$1"
        )
        .bind(x.instance)
        .fetch_one(&x.pool)
        .await
        .unwrap(),
        x.visit
    );
    let changed = x.state().await;
    assert_eq!(
        send(x.app.clone(), x.request(), 200).await,
        json!({"evidence":null})
    );
    assert_eq!(changed, x.state().await);
    x.close().await;
}
