//! CTR-CW-001..006 through the existing model-3 service, router, and PG.
use super::*;
use svc_workflow::application::workflow_instance::assistance::request_assistance;
use svc_workflow::auth::admission::AdmissionClient;
use svc_workflow::domain::workflow_instance::assistance::{
    AssistanceError, AssistancePayload, RequestAssistanceCommand,
};
use svc_workflow::forum_sync::SealedWakes;
use svc_workflow::store::postgres::responsibility_worker;

const SUB: &str = "/internal/v1/workflow-subscriptions";

struct Pair {
    a: Rig,
    b: Model3Fixture,
    app: axum::Router,
    auth: common::MockJwksServer,
}

async fn version(
    pool: &PgPool,
    domain: Uuid,
    owner: Uuid,
    reviewer: Uuid,
    level: Option<Value>,
) -> Model3Fixture {
    let v = seed_model3_draft(pool, domain, reviewer, Some(schema())).await;
    let mut context = json!({"type":"object"});
    if let Some(l) = level {
        context["x-workflow-wake-level"] = l;
    }
    sqlx::query(
        "UPDATE workflow_definition_versions SET context_schema=$1 WHERE definition_version_id=$2",
    )
    .bind(context)
    .bind(v.version_id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE workflow_transition_definitions SET submission_schema=$1 WHERE transition_id=$2",
    )
    .bind(json!({"type":"object"}))
    .bind(v.advance_start_work)
    .execute(pool)
    .await
    .unwrap();
    publish_draft(pool, owner, v.version_id).await.unwrap();
    v
}

impl Pair {
    async fn new() -> Self {
        let pool = common::create_pool().await;
        let (_, domain) = common::seed_principal_and_domain(&pool).await;
        let owner = common::seed_second_principal(&pool).await;
        let reviewer = common::seed_second_principal(&pool).await;
        common::seed_domain_owner(&pool, domain, owner).await;
        let fx = version(&pool, domain, owner, reviewer, Some(json!(0))).await;
        let b = version(&pool, domain, owner, reviewer, Some(json!(0))).await;
        let auth = common::MockJwksServer::start().await;
        let app = http_roundtrip::build_app(pool.clone(), &auth.url);
        Self {
            a: Rig {
                pool,
                domain,
                owner,
                reviewer,
                fx,
            },
            b,
            auth,
            app,
        }
    }

    fn body(&self) -> Value {
        json!({"domainId":self.a.domain,"sourceDefinitionVersionId":self.a.fx.version_id,
            "targetDefinitionVersionId":self.b.version_id,"enabled":true,"mode":"ACTIVE",
            "payloadTemplate":{"source":"upstreamInstanceId","from":"sourceDefinitionVersionId",
             "receipt":"acceptanceId","digest":"artifactSha256"}})
    }

    fn issue(&self, actor: Uuid, scope: &str) -> String {
        common::v1_token(actor, scope, "test-client", 300, &self.auth.key_pair)
    }

    async fn call(
        &self,
        path: &str,
        key: &str,
        token: &str,
        payload: Option<Value>,
    ) -> (u16, Value) {
        let method = match payload {
            None => "GET",
            Some(_) if path.starts_with(SUB) && path != SUB => "PATCH",
            _ => "POST",
        };
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json");
        if !key.is_empty() {
            request = request.header("idempotency-key", key);
        }
        let res = self
            .app
            .clone()
            .oneshot(
                request
                    .body(payload.map_or_else(Body::empty, |v| Body::from(v.to_string())))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status().as_u16();
        let bytes = to_bytes(res.into_body(), 8192).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).expect("response JSON"),
        )
    }

    async fn write(&self, path: &str, key: &str, payload: Value) -> (u16, Value) {
        self.call(
            path,
            key,
            &self.issue(self.a.owner, "workflow.execute"),
            Some(payload),
        )
        .await
    }
    async fn register(&self, body: Value) -> String {
        let res = self.write(SUB, "register", body).await;
        assert_eq!(res.0, 200, "{res:?}");
        res.1["subscriptionId"].as_str().unwrap().into()
    }
    async fn seal(&self) -> Uuid {
        let (id, _, v) = self.a.start().await;
        let command = self.a.produce(id, v).await;
        self.a.submit(command.clone()).await.expect("seal");
        self.a.submit(command).await.expect("replay");
        id
    }
    async fn ids(&self, id: Uuid) -> Vec<Uuid> {
        sqlx::query_scalar("SELECT wake_id FROM workflow_wake_ledger WHERE upstream_instance_id=$1")
            .bind(id)
            .fetch_all(&self.a.pool)
            .await
            .unwrap()
    }
    async fn delivery(&self, wake: Uuid) -> Value {
        let result = self
            .call(
                &format!("/internal/v1/workflow-wakes/{wake}"),
                "",
                &self.issue(self.a.owner, "workflow.read"),
                None,
            )
            .await;
        assert_eq!(result.0, 200, "{result:?}");
        assert!(result.1.get("payload").is_none() && result.1.get("payloadTemplate").is_none());
        result.1
    }
    async fn states(&self, wake: Uuid) -> (String, i32, Option<Uuid>, bool, bool) {
        sqlx::query_as("SELECT w.state,w.attempt_count,w.created_instance_id,
                        o.delivered_at IS NOT NULL,o.dead_lettered_at IS NOT NULL
                   FROM workflow_wake_ledger w JOIN workflow_outbox o USING(outbox_id) WHERE wake_id=$1")
            .bind(wake).fetch_one(&self.a.pool).await.unwrap()
    }
}

fn worker() -> SealedWakes {
    SealedWakes::configured(
        true,
        Some("true"),
        Some(AdmissionClient::new(common::admitting_config()).unwrap()),
    )
    .unwrap()
}

#[tokio::test]
async fn origin_pair_and_two_consumers() {
    let p = Pair::new().await;
    let unrelated = p.seal().await;
    let subscription = p.register(p.body()).await;
    assert!(p.ids(unrelated).await.is_empty());
    let id = p.seal().await;
    let [wake] = p.ids(id).await.try_into().ok().unwrap();
    assert_eq!(
        p.states(wake).await,
        ("ARMED".into(), 0, None, false, false)
    );
    assert_eq!(p.delivery(wake).await["state"], "ARMED");
    assert!(SealedWakes::configured(false, Some("true"), None).is_none());
    assert!(SealedWakes::configured(true, None, None).is_none());
    assert!(SealedWakes::configured(true, Some("TRUE"), None).is_none());
    let pool = &p.a.pool;
    let first = worker();
    let other = worker();
    let (left, right) = tokio::join!(first.run_once(pool), other.run_once(pool));
    assert_eq!(left.unwrap() + right.unwrap(), 1);
    assert_eq!(first.run_once(pool).await, Some(0));
    let child = p.states(wake).await.2.unwrap();
    assert_eq!(
        p.states(wake).await,
        ("CREATED".into(), 1, Some(child), true, false)
    );
    let body = p.delivery(wake).await;
    assert_eq!(body["createdInstanceId"], json!(child));
    assert_eq!(body["subscriptionId"], subscription);
    let proof:bool=sqlx::query_scalar(
        "SELECT count(*)=1 FROM workflow_wake_ledger w JOIN workflow_instances i
          ON i.workflow_instance_id=w.created_instance_id
         JOIN workflow_events e ON e.workflow_instance_id=i.workflow_instance_id
         JOIN workflow_command_receipts r ON r.command_id=e.command_id
         JOIN workflow_context_revisions c ON c.context_revision_id=i.current_context_revision_id
         JOIN workflow_activations a ON a.workflow_instance_id=i.workflow_instance_id
         JOIN workflow_acceptances src ON src.acceptance_id=w.acceptance_id
         WHERE w.wake_id=$1 AND r.command_id=w.creation_command_id AND r.receipt_status='COMPLETED'
           AND r.principal_id=$2 AND r.idempotency_key='wake:'||w.wake_id::text||':g1'
           AND e.event_sequence=1 AND e.event_type='INSTANCE_CREATED' AND i.definition_version_id=$3
           AND a.activation_kind='DISPATCH_INTENT' AND c.payload=jsonb_build_object('source',w.upstream_instance_id,
            'receipt',src.acceptance_id,'digest',src.artifact_sha256,'from',$4::uuid)")
        .bind(wake).bind(p.a.owner).bind(p.b.version_id).bind(p.a.fx.version_id)
        .fetch_one(pool).await.unwrap();
    assert!(proof);
    let (_, v) = p
        .write(
            &format!("{SUB}/{subscription}"),
            "stop",
            json!({"enabled":false,"expectedGeneration":1}),
        )
        .await;
    assert_eq!(v["generation"], 2);
    assert_eq!(p.states(wake).await.2, Some(child));
    for sql in [
        "UPDATE workflow_wake_ledger SET state='RETIRED' WHERE wake_id=$1",
        "DELETE FROM workflow_wake_ledger WHERE wake_id=$1",
        "UPDATE workflow_outbox SET delivered_at=NULL WHERE event_key='wake:'||$1::uuid::text",
    ] {
        assert!(sqlx::query(sql).bind(wake).execute(pool).await.is_err());
    }
    assert!(p.ids(p.seal().await).await.is_empty());
    assert_eq!(p.a.rows(child).await.len(), 0);
}

#[tokio::test]
async fn owner_commands_are_closed_and_recheck_access() {
    let p = Pair::new().await;
    let pool = &p.a.pool;
    let mut body = p.body();
    body.as_object_mut().unwrap().remove("enabled");
    body.as_object_mut().unwrap().remove("mode");
    let token = p.issue(p.a.owner, "workflow.read");
    assert_eq!(p.call(SUB, "r", &token, Some(body.clone())).await.0, 403);
    let third = p.issue(p.a.reviewer, "workflow.execute");
    assert_eq!(p.call(SUB, "r", &third, Some(body.clone())).await.0, 404);
    let delegated = common::v1_obo_token(
        p.a.owner,
        p.a.reviewer,
        "workflow.execute",
        Some("test-client"),
        300,
        &p.auth.key_pair,
    );
    assert!(matches!(
        p.call(SUB, "obo", &delegated, Some(body.clone())).await.0,
        401 | 403
    ));
    assert_eq!(p.write(SUB, "", body.clone()).await.0, 400);
    assert_eq!(
        p.write(SUB, &format!("wake:{}:g1", Uuid::new_v4()), body.clone())
            .await
            .0,
        400
    );
    let mut unknown = body.clone();
    unknown["level"] = json!(0);
    assert_eq!(p.write(SUB, "unknown", unknown).await.0, 400);
    let mut nested = body.clone();
    nested["payloadTemplate"]["nested"] = json!({"constant":1});
    assert_eq!(p.write(SUB, "nested", nested).await.0, 422);
    let mut same = body.clone();
    same["targetDefinitionVersionId"] = json!(p.a.fx.version_id);
    assert_eq!(p.write(SUB, "same", same).await.0, 422);
    let x = Pair::new().await;
    let foreign = x.register(x.body()).await;
    let mut invalid = body.clone();
    invalid["targetDefinitionVersionId"] = json!(x.b.version_id);
    assert_eq!(p.write(SUB, "foreign", invalid.clone()).await.0, 422);
    assert_eq!(
        p.write(
            &format!("{SUB}/{foreign}"),
            "cross",
            json!({"expectedGeneration":1,"enabled":false})
        )
        .await
        .0,
        404
    );
    for level in [None, Some(json!(1)), Some(json!("0"))] {
        let bad = version(pool, p.a.domain, p.a.owner, p.a.reviewer, level).await;
        invalid["targetDefinitionVersionId"] = json!(bad.version_id);
        assert_eq!(
            p.write(SUB, &bad.version_id.to_string(), invalid.clone())
                .await
                .0,
            422
        );
    }
    let (code, registered) = p.write(SUB, "make", body.clone()).await;
    assert_eq!(code, 200);
    assert_eq!(registered["enabled"], false);
    assert_eq!(registered["mode"], "SHADOW");
    assert_eq!(p.write(SUB, "make", body.clone()).await.1, registered);
    assert_eq!(p.write(SUB, "make", p.body()).await.0, 409);
    assert_eq!(p.write(SUB, "another", body.clone()).await.0, 409);
    let mut reverse = p.body();
    reverse["targetDefinitionVersionId"] = json!(p.a.fx.version_id);
    reverse["sourceDefinitionVersionId"] = json!(p.b.version_id);
    assert_eq!(p.write(SUB, "cycle", reverse).await.0, 422);
    assert!(p.ids(p.seal().await).await.is_empty());
    let path = format!("{SUB}/{}", registered["subscriptionId"].as_str().unwrap());
    assert_eq!(
        p.write(
            &path,
            "stale",
            json!({"enabled":true,"expectedGeneration":2})
        )
        .await
        .0,
        409
    );
    common::set_principal_enabled(pool, p.a.owner, false).await;
    assert_eq!(p.write(SUB, "make", body).await.0, 404);
    common::set_principal_enabled(pool, p.a.owner, true).await;
    assert_eq!(
        p.write(&path, "new", json!({"enabled":true,"expectedGeneration":1}))
            .await
            .0,
        403
    );
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m5r_audits WHERE actor=$1 AND operation LIKE '%SUBSCRIPTION%'",
    )
    .bind(p.a.owner)
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(n >= 12);
}

// The existing entry has already obtained a real creation receipt for the
// same upstream pointers. A shadow record must never mint a second child.
async fn original_entry(p: &Pair, source: Uuid) -> Uuid {
    let payload: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('source',workflow_instance_id,'from',$2::uuid,
                   'receipt',acceptance_id,'digest',artifact_sha256)
           FROM workflow_acceptances WHERE workflow_instance_id=$1",
    )
    .bind(source)
    .bind(p.a.fx.version_id)
    .fetch_one(&p.a.pool)
    .await
    .unwrap();
    let cmd = create_command(p.a.owner, p.a.domain, p.b.version_id, payload, json!({}));
    let key = cmd.idempotency_key.clone();
    let child = svc_workflow::application::workflow_instance::create::create_workflow_instance(
        &p.a.pool,
        common::admitting_gate(),
        cmd,
    )
    .await
    .unwrap()
    .workflow_instance_id;
    let confirmed: bool = sqlx::query_scalar(
        "SELECT count(*)=1 FROM workflow_events e JOIN workflow_command_receipts r USING(command_id)
         WHERE e.workflow_instance_id=$1 AND e.event_type='INSTANCE_CREATED'
           AND r.principal_id=$2 AND r.idempotency_key=$3 AND r.receipt_status='COMPLETED'",
    ).bind(child).bind(p.a.owner).bind(key).fetch_one(&p.a.pool).await.unwrap();
    assert!(confirmed);
    child
}

#[tokio::test]
async fn shadow_is_frozen_across_disable_and_switch() {
    let p = Pair::new().await;
    let q = Pair::new().await;
    let mut body = p.body();
    body["mode"] = json!("SHADOW");
    let path = format!("{SUB}/{}", p.register(body).await);
    let mut other = q.body();
    other["mode"] = json!("SHADOW");
    q.register(other).await;
    let source = p.seal().await;
    let other_source = q.seal().await;
    let old = p.ids(source).await[0];
    let shadow = q.ids(other_source).await[0];
    let first = original_entry(&p, source).await;
    let second = original_entry(&q, other_source).await;
    let wake = worker();
    assert_eq!(wake.run_once(&p.a.pool).await, Some(0));
    assert_eq!(
        p.write(
            &path,
            "flip",
            json!({"enabled":true,"mode":"ACTIVE","expectedGeneration":1})
        )
        .await
        .0,
        409
    );
    let stop = json!({"enabled":false,"expectedGeneration":1});
    assert_eq!(p.write(&path, "off", stop.clone()).await.0, 200);
    assert_eq!(p.write(&path, "off", stop).await.0, 200);
    assert_eq!(
        p.states(old).await,
        ("RETIRED".into(), 0, None, true, false)
    );
    assert_eq!(
        p.write(
            &path,
            "on",
            json!({"enabled":true,"mode":"ACTIVE","expectedGeneration":2})
        )
        .await
        .0,
        200
    );
    let next = p.ids(p.seal().await).await[0];
    let later = q.ids(q.seal().await).await[0];
    assert_eq!(wake.run_once(&p.a.pool).await, Some(1));
    assert_eq!(p.states(old).await.2, None);
    let active = p.states(next).await.2.unwrap();
    assert_ne!(active, first);
    for (pair, ids) in [(&p, vec![first, active]), (&q, vec![second])] {
        let only_expected: bool = sqlx::query_scalar(
            "SELECT count(*)=cardinality($2::uuid[]) AND bool_and(workflow_instance_id=ANY($2))
             FROM workflow_instances WHERE definition_version_id=$1",
        )
        .bind(pair.b.version_id)
        .bind(ids)
        .fetch_one(&pair.a.pool)
        .await
        .unwrap();
        assert!(only_expected);
    }
    for id in [shadow, later] {
        assert_eq!(q.states(id).await, ("ARMED".into(), 0, None, false, false));
        let read = q.delivery(id).await;
        assert_eq!(read["mode"], "SHADOW");
        assert_eq!(read["nextAttemptAt"], Value::Null);
    }
}

#[tokio::test]
async fn concurrent_reverse_edges_and_revocation() {
    let p = Pair::new().await;
    let mut reverse = p.body();
    reverse["sourceDefinitionVersionId"] = json!(p.b.version_id);
    reverse["targetDefinitionVersionId"] = json!(p.a.fx.version_id);
    let (a, b) = tokio::join!(
        p.write(SUB, "forward", p.body()),
        p.write(SUB, "reverse", reverse)
    );
    assert_eq!(
        usize::from(a.0 == 200) + usize::from(b.0 == 200),
        1,
        "{a:?}/{b:?}"
    );
    let p = Pair::new().await;
    p.register(p.body()).await;
    let pending = p.ids(p.seal().await).await[0];
    let pool = &p.a.pool;
    common::set_principal_enabled(pool, p.a.owner, false).await;
    let path = format!("/internal/v1/workflow-wakes/{pending}");
    assert_eq!(
        p.call(&path, "", &p.issue(p.a.owner, "workflow.read"), None)
            .await
            .0,
        404
    );
    common::set_principal_enabled(pool, p.a.owner, true).await;
    assert_eq!(worker().run_once(pool).await, Some(1));
    assert_eq!(
        p.states(pending).await,
        ("RETIRED".into(), 0, None, true, false)
    );
}

fn denial_client() -> AdmissionClient {
    // Use the real client against the existing directory fixture's 404 route.
    let mut config = common::admitting_config();
    config.auth_base_url.push_str("/absent");
    AdmissionClient::new(config).unwrap()
}

async fn armed_pair() -> (Pair, Uuid) {
    let p = Pair::new().await;
    p.register(p.body()).await;
    let id = p.seal().await;
    let wake = p.ids(id).await[0];
    (p, wake)
}

async fn count_receipts(pool: &PgPool, wake: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM workflow_command_receipts
        WHERE idempotency_key LIKE 'wake:'||$1::uuid::text||':g%'",
    )
    .bind(wake)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn due_now(pool: &PgPool, wake: Uuid) {
    // Exercise the real outbox clock. An old delivery worker may not even
    // move the due date of this row, regardless of which action is attempted.
    assert!(sqlx::query(
        "UPDATE workflow_outbox SET next_attempt_at=clock_timestamp()
                 WHERE event_key='wake:'||$1::uuid::text"
    )
    .bind(wake)
    .execute(pool)
    .await
    .is_err());
    let ms:i64=sqlx::query_scalar("SELECT greatest(0,ceil(1000 * extract(epoch FROM next_trigger_at-clock_timestamp())))::bigint
        FROM workflow_wake_custody WHERE wake_id=$1")
        .bind(wake).fetch_one(pool).await.unwrap();
    assert!((0..=60001).contains(&ms));
    tokio::time::sleep(std::time::Duration::from_millis(ms as u64 + 10)).await;
}

#[tokio::test]
async fn no_child_no_command_until_admitted() {
    let (p, wake) = armed_pair().await;
    let pool = &p.a.pool;
    let offline = SealedWakes::configured(true, Some("true"), None).unwrap();
    for attempt in 1..=2 {
        assert_eq!(offline.run_once(pool).await, Some(1));
        assert_eq!(
            p.states(wake).await,
            ("ARMED".into(), attempt, None, false, false)
        );
        let (role, kind, delay): (String, String, i64) = sqlx::query_as(
            "SELECT role,trigger_kind,round(extract(epoch FROM next_trigger_at-since))::bigint
              FROM workflow_wake_custody WHERE wake_id=$1",
        )
        .bind(wake)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            (role, kind, delay),
            (
                "SY".into(),
                "LEASE".into(),
                if attempt == 1 { 15 } else { 60 }
            )
        );
        assert_eq!(count_receipts(pool, wake).await, 0);
        assert_eq!(worker().run_once(pool).await, Some(0));
        due_now(pool, wake).await;
    }
    assert_eq!(worker().run_once(pool).await, Some(1));
    let child = p.states(wake).await.2.unwrap();
    assert_eq!(
        p.states(wake).await,
        ("CREATED".into(), 3, Some(child), true, false)
    );
    assert_eq!(count_receipts(pool, wake).await, 1);
    assert!(p.a.rows(child).await.is_empty());
}

#[tokio::test]
async fn exhaustion_and_definitive_denial_stop_without_changing_key() {
    let (p, wake) = armed_pair().await;
    let pool = &p.a.pool;
    let offline = SealedWakes::configured(true, Some("true"), None).unwrap();
    for n in 1..=3 {
        assert_eq!(offline.run_once(pool).await, Some(1));
        if n < 3 {
            due_now(pool, wake).await;
        }
    }
    let second = p.ids(p.seal().await).await[0];
    let denied = SealedWakes::configured(true, Some("true"), Some(denial_client())).unwrap();
    assert_eq!(denied.run_once(pool).await, Some(1));
    assert_eq!(worker().run_once(pool).await, Some(0));
    for (id, n, reason) in [
        (wake, 3, "RETRIES_EXHAUSTED"),
        (second, 1, "ADMISSION_REJECTED"),
    ] {
        assert_eq!(
            p.states(id).await,
            ("ESCALATED".into(), n, None, false, true)
        );
        assert_eq!(count_receipts(pool, id).await, 0);
        let (role,closed,r):(String,bool,String)=sqlx::query_as(
          "SELECT role,next_trigger_at IS NULL,reason FROM workflow_wake_custody WHERE wake_id=$1")
          .bind(id).fetch_one(pool).await.unwrap();
        assert_eq!((role, closed, r), ("HU".into(), true, reason.into()));
        let path = format!("/internal/v1/workflow-wakes/{id}/rearm");
        let reset = p
            .write(&path, "no-delegation", json!({"expectedGeneration":1}))
            .await;
        assert_eq!(reset.0, 403, "{reset:?}");
        assert_eq!(
            p.states(id).await,
            ("ESCALATED".into(), n, None, false, true)
        );
    }
}

async fn outcome(pool: &PgPool, child: Uuid) -> (String, Uuid, Option<String>, String, bool) {
    sqlx::query_as(
        "SELECT role,holder_id,trigger_kind,reason,next_trigger_at IS NOT NULL
             FROM workflow_custody WHERE workflow_instance_id=$1",
    )
    .bind(child)
    .fetch_one(pool)
    .await
    .unwrap()
}
async fn hold(pool: &PgPool, child: Uuid) -> (String, String, String, String, Option<String>) {
    sqlx::query_as(
        "SELECT observed_at::text,reason,admission_code,request_digest,disposition
        FROM workflow_wake_admission_holds WHERE workflow_instance_id=$1",
    )
    .bind(child)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn born_admission_clock_does_not_reset_or_replay() {
    let (p, wake) = armed_pair().await;
    let pool = &p.a.pool;
    assert_eq!(worker().run_once(pool).await, Some(1));
    let child = p.states(wake).await.2.unwrap();
    let v = current_visit_of(pool, child).await;
    let cmd = transition_command(
        p.a.owner,
        child,
        1,
        p.b.advance_start_work,
        Some(json!({"result":"completed"})),
    );
    let deny = denial_client();
    let gate = AdmissionGate::new(Some(&deny));
    for admission in [gate, AdmissionGate::disabled()] {
        let err = execute(pool, admission, cmd.clone()).await.unwrap_err();
        assert!(
            matches!(err, ExecuteWorkflowTransitionError::AdmissionFailed(_)),
            "{err:?}"
        );
        assert_eq!(
            outcome(pool, child).await,
            (
                "SY".into(),
                child,
                Some("LEASE".into()),
                "ADMISSION_REJECTED".into(),
                true
            )
        );
        let prior = hold(pool, child).await;
        assert_eq!(prior.3.len(), 64);
        assert!(prior.4.is_none());
        let err = execute(pool, admission, cmd.clone()).await.unwrap_err();
        assert!(
            matches!(err, ExecuteWorkflowTransitionError::AdmissionFailed(_)),
            "{err:?}"
        );
        assert_eq!(hold(pool, child).await, prior);
    }
    let denied = request_assistance(
        pool,
        RequestAssistanceCommand {
            principal_id: PrincipalId::from_uuid(p.a.owner),
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(child),
            current_node_visit_id: NodeVisitId::from_uuid(v),
            expected_workflow_state_version: 1,
            request: AssistancePayload {
                message: "unable to progress".into(),
                supporting_payload: None,
            },
        },
        5,
    )
    .await;
    assert!(
        matches!(denied, Err(AssistanceError::InvalidPayload(_))),
        "{denied:?}"
    );
    assert_eq!(current_visit_of(pool, child).await, v);
    assert!(p.a.rows(child).await.is_empty());
    // Only a fresh, ordinary, fully authorized command can move this child.
    p.a.submit(cmd).await.unwrap();
    assert_ne!(current_visit_of(pool, child).await, v);
    assert_ne!(outcome(pool, child).await.3, "ADMISSION_REJECTED");
    assert!(p.a.rows(child).await.is_empty());
}

// Exact operation guards keep every fault local to the test's own rows.
// Normal API reads are required to fail closed even for a negative answer.
#[tokio::test]
async fn audit_failure_discloses_nothing_and_aborts_writes() {
    let (p, id) = armed_pair().await;
    let pool = &p.a.pool;
    let tag = format!("audit_{}", id.simple());
    let path = format!("/internal/v1/workflow-wakes/{id}");
    let ddl = format!(
        "CREATE FUNCTION {tag}() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN RETURN NULL; END $$;
        CREATE TRIGGER {tag} BEFORE INSERT ON m5r_audits FOR EACH ROW
          WHEN (NEW.actor IN ('{}','{}') AND NEW.operation LIKE '%WORKFLOW_%')
          EXECUTE FUNCTION {tag}()",
        p.a.owner, p.a.reviewer
    );
    sqlx::raw_sql(&ddl).execute(pool).await.unwrap();
    for a in [p.a.owner, p.a.reviewer] {
        let (status, body) = p.call(&path, "", &p.issue(a, "workflow.read"), None).await;
        assert_eq!(status, 503);
        assert!(!body.to_string().contains(&id.to_string()));
    }
    let sub: Uuid =
        sqlx::query_scalar("SELECT subscription_id FROM workflow_wake_ledger WHERE wake_id=$1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    let disable = format!("{SUB}/{sub}");
    let body = json!({"enabled":false,"expectedGeneration":1});
    assert_eq!(p.write(&disable, "close", body.clone()).await.0, 503);
    assert_eq!(worker().run_once(pool).await, Some(0));
    assert_eq!(count_receipts(pool, id).await, 0);
    assert_eq!(p.states(id).await, ("ARMED".into(), 0, None, false, false));
    sqlx::raw_sql(&format!(
        "DROP TRIGGER {tag} ON m5r_audits; DROP FUNCTION {tag}()"
    ))
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(p.write(&disable, "close", body).await.0, 200);
    assert_eq!(p.states(id).await, ("RETIRED".into(), 0, None, true, false));
}

#[tokio::test]
async fn due_current_hold_reaches_gate_moved_or_withdrawn_never_replays() {
    let (p, wake) = armed_pair().await;
    let pool = &p.a.pool;
    let moved = p.ids(p.seal().await).await[0];
    assert_eq!(worker().run_once(pool).await, Some(2));
    let a = p.states(wake).await.2.unwrap();
    let b = p.states(moved).await.2.unwrap();
    let va = current_visit_of(pool, a).await;
    let tag = format!("age_{}", wake.simple());
    let ddl = format!(
        "CREATE FUNCTION {tag}() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN NEW.observed_at=NEW.observed_at-interval '301 seconds';RETURN NEW;END $$;
        CREATE TRIGGER {tag} BEFORE INSERT ON workflow_wake_admission_holds FOR EACH ROW
          WHEN (NEW.workflow_instance_id IN ('{a}','{b}')) EXECUTE FUNCTION {tag}()"
    );
    sqlx::raw_sql(&ddl).execute(pool).await.unwrap();
    for child in [a, b] {
        let cmd = transition_command(
            p.a.owner,
            child,
            1,
            p.b.advance_start_work,
            Some(json!({"result":"done"})),
        );
        let err = execute(pool, AdmissionGate::disabled(), cmd.clone())
            .await
            .unwrap_err();
        assert!(
            matches!(err, ExecuteWorkflowTransitionError::AdmissionFailed(_)),
            "{err:?}"
        );
        assert_eq!(hold(pool, child).await.2, "admission_unavailable");
        if child == b {
            p.a.submit(cmd).await.unwrap();
        }
    }
    sqlx::raw_sql(&format!(
        "DROP TRIGGER {tag} ON workflow_wake_admission_holds; DROP FUNCTION {tag}()"
    ))
    .execute(pool)
    .await
    .unwrap();
    let first = hold(pool, a).await;
    responsibility_worker::tick_with_gate(pool, false).await;
    assert_eq!(hold(pool, a).await, first);
    assert_eq!(
        outcome(pool, a).await,
        (
            "SY".into(),
            a,
            Some("LEASE".into()),
            "ADMISSION_TEMPORARY".into(),
            true
        )
    );
    common::set_principal_enabled(pool, p.a.owner, false).await;
    let _ = tokio::join!(
        responsibility_worker::tick_with_gate(pool, true),
        responsibility_worker::tick_with_gate(pool, true)
    );
    let current = outcome(pool, a).await;
    assert_eq!(current.0, "HU");
    assert_eq!(current.2, None);
    assert_eq!(current.3, "ADMISSION_BLOCKED");
    assert!(!current.4);
    assert_eq!(
        hold(pool, a).await,
        (first.0, first.1, first.2, first.3, Some("BLOCKED".into()))
    );
    assert_eq!(hold(pool, b).await.4.as_deref(), Some("SUPERSEDED"));
    assert_eq!(current_visit_of(pool, a).await, va);
    assert!(p.a.rows(a).await.is_empty() && p.a.rows(b).await.is_empty());
    assert_eq!(worker().run_once(pool).await, Some(0));
}

#[tokio::test]
async fn transaction_loss_at_each_seam_never_leaves_a_half_creation() {
    let (p, wake) = armed_pair().await;
    let pool = &p.a.pool;
    let owned: bool = sqlx::query_scalar(
        "SELECT current_user IN ('unattended_fixture','synthetic')
        AND inet_server_addr() IS NULL AND current_setting('listen_addresses')='' AND
        current_setting('server_version_num')::int/10000=16",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    // Only the disposable PG16 CI fixture may drop its own client connection.
    // Other developer test databases exercise the same statement rollbacks.
    let fault = if owned {
        "PERFORM pg_terminate_backend(pg_backend_pid()); RETURN NEW;"
    } else {
        "RAISE EXCEPTION 'interrupted creation';"
    };
    let v = p.b.version_id;
    let tag = format!("cut_{}", wake.simple());
    let idempotency_key = format!("wake:{wake}:g1");
    let born = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM workflow_instances WHERE definition_version_id=$1",
        )
        .bind(v)
        .fetch_one(pool)
        .await
        .unwrap()
    };
    assert_eq!(born().await, 0);
    let stages = [
        (
            "workflow_command_receipts",
            "AFTER INSERT",
            format!("NEW.idempotency_key='{idempotency_key}'"),
        ),
        (
            "workflow_instances",
            "BEFORE INSERT",
            format!("NEW.definition_version_id='{v}'"),
        ),
        (
            "workflow_instances",
            "AFTER INSERT",
            format!("NEW.definition_version_id='{v}'"),
        ),
        (
            "workflow_wake_ledger",
            "AFTER UPDATE",
            format!("NEW.wake_id='{wake}'"),
        ),
        (
            "workflow_outbox",
            "AFTER UPDATE",
            format!("NEW.event_key='wake:{wake}'"),
        ),
        (
            "workflow_outbox",
            "AT COMMIT",
            format!("NEW.event_key='wake:{wake}'"),
        ),
    ];
    for (table, stage, condition) in stages {
        let trigger = if stage == "AT COMMIT" {
            format!(
                "CONSTRAINT TRIGGER {tag} AFTER UPDATE ON {table} DEFERRABLE INITIALLY DEFERRED"
            )
        } else {
            format!("TRIGGER {tag} {stage} ON {table}")
        };
        let ddl=format!("CREATE FUNCTION {tag}() RETURNS trigger LANGUAGE plpgsql AS $$
              BEGIN {fault} END $$; CREATE {trigger} FOR EACH ROW WHEN ({condition}) EXECUTE FUNCTION {tag}()");
        sqlx::raw_sql(&ddl).execute(pool).await.unwrap();
        assert_eq!(worker().run_once(pool).await, Some(0), "{table} {stage}");
        sqlx::raw_sql(&format!(
            "DROP TRIGGER {tag} ON {table}; DROP FUNCTION {tag}()"
        ))
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(count_receipts(pool, wake).await, 0, "{table} {stage}");
        assert_eq!(born().await, 0);
        assert_eq!(
            p.states(wake).await,
            ("ARMED".into(), 0, None, false, false)
        );
    }
    let _discarded = worker().run_once(pool).await;
    let child = p.states(wake).await.2.unwrap();
    pool.close().await;
    let reopened = common::create_pool().await;
    assert_eq!(worker().run_once(&reopened).await, Some(0));
    assert_eq!(count_receipts(&reopened, wake).await, 1);
    let n:i64=sqlx::query_scalar("SELECT count(*) FROM workflow_events e
          JOIN workflow_command_receipts r USING(command_id)
          WHERE r.idempotency_key=$1 AND r.receipt_status='COMPLETED' AND e.event_type='INSTANCE_CREATED'
            AND e.workflow_instance_id=$2 AND e.event_sequence=1")
        .bind(&idempotency_key).bind(child).fetch_one(&reopened).await.unwrap();
    assert_eq!(n, 1);
    println!("precommit seams=6 own-session disconnect={owned} child_and_receipt={n}");
}

#[tokio::test]
async fn foreign_versions_and_stale_scopes_never_become_subscriptions() {
    let p = Pair::new().await;
    let foreign = Pair::new().await;
    let mut request = p.body();
    request["targetDefinitionVersionId"] = json!(foreign.b.version_id);
    let (status, message) = p.write(SUB, "foreign", request.clone()).await;
    assert_eq!(status, 422);
    request["targetDefinitionVersionId"] = json!(Uuid::new_v4());
    assert_eq!(p.write(SUB, "missing", request).await, (status, message));
    assert_eq!(p.write(SUB, "unknown-owner", foreign.body()).await.0, 404);
    let id = foreign.register(foreign.body()).await;
    let path = format!("{SUB}/{id}");
    assert_eq!(
        p.write(
            &path,
            "off",
            json!({"expectedGeneration":1,"enabled":false})
        )
        .await
        .0,
        404
    );
    let other = foreign.seal().await;
    let row = foreign.ids(other).await[0];
    let query = format!("/internal/v1/workflow-wakes/{row}");
    let hidden = p
        .call(&query, "", &p.issue(p.a.owner, "workflow.read"), None)
        .await;
    let missing = p
        .call(
            &format!("/internal/v1/workflow-wakes/{}", Uuid::new_v4()),
            "",
            &p.issue(p.a.owner, "workflow.read"),
            None,
        )
        .await;
    assert_eq!(hidden.0, 404);
    assert_eq!(hidden, missing);
    // Retire before leaving the shared worker fixture.
    assert_eq!(
        foreign
            .write(
                &path,
                "off",
                json!({"expectedGeneration":1,"enabled":false})
            )
            .await
            .0,
        200
    );
    assert!(p.ids(p.seal().await).await.is_empty());
}

#[tokio::test]
async fn sealing_and_stopping_share_a_single_cut() {
    let p = Pair::new().await;
    let path = format!("{SUB}/{}", p.register(p.body()).await);
    let (id, _, version) = p.a.start().await;
    let review = p.a.produce(id, version).await;
    let stop = json!({"enabled":false,"expectedGeneration":1});
    let (submitted, retire) = tokio::join!(
        p.a.submit(review.clone()),
        p.write(&path, "stop", stop.clone())
    );
    assert!(matches!(retire.0, 200 | 503), "{retire:?}");
    // After contention, use only the original keys, even on a lost answer.
    if submitted.is_err() {
        p.a.submit(review.clone()).await.unwrap();
    }
    assert_eq!(p.write(&path, "stop", stop).await.0, 200);
    let rows = p.ids(id).await;
    assert!(rows.len() <= 1);
    for &wake in &rows {
        assert_eq!(
            p.states(wake).await,
            ("RETIRED".into(), 0, None, true, false)
        );
    }
    assert_eq!(worker().run_once(&p.a.pool).await, Some(0));
    assert_eq!(
        p.write(&path, "new", json!({"enabled":true,"expectedGeneration":2}))
            .await
            .0,
        200
    );
    p.a.submit(review).await.unwrap();
    assert_eq!(rows, p.ids(id).await);
    assert_eq!(worker().run_once(&p.a.pool).await, Some(0));
    assert_eq!(p.a.rows(id).await.len(), 1);
}

#[tokio::test]
async fn stop_and_drain_never_orphan_a_child() {
    let (p, id) = armed_pair().await;
    let pool = &p.a.pool;
    let sub = p.delivery(id).await["subscriptionId"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("{SUB}/{sub}");
    let stop = json!({"enabled":false,"expectedGeneration":1});
    let channel = worker();
    let (stopped, drained) =
        tokio::join!(p.write(&path, "stop", stop.clone()), channel.run_once(pool));
    assert!(matches!(stopped.0, 200 | 503), "{stopped:?}");
    assert_eq!(p.write(&path, "stop", stop).await.0, 200);
    let count = count_receipts(pool, id).await;
    let after = p.states(id).await;
    match drained.unwrap() {
        0 => {
            assert_eq!(count, 0);
            assert_eq!(after, ("RETIRED".into(), 0, None, true, false));
        }
        1 => {
            assert_eq!(count, 1);
            assert!(after.2.is_some());
            assert_eq!(after.0, "CREATED");
        }
        other => panic!("duplicate {other}"),
    }
    assert_eq!(channel.run_once(pool).await, Some(0));
}

#[tokio::test]
async fn mode_requires_an_explicit_string_on_both_commands() {
    let p = Pair::new().await;
    let mut closed = p.body();
    closed["enabled"] = json!(false);
    closed["mode"] = json!("SHADOW");
    let variants = [
        json!({"ACTIVE":null}),
        json!({"SHADOW":null}),
        json!(true),
        json!(null),
        json!(["ACTIVE"]),
    ];
    for v in &variants {
        let mut body = p.body();
        body["mode"] = v.clone();
        assert_eq!(
            p.write(SUB, &Uuid::new_v4().to_string(), body).await.0,
            400,
            "{v}"
        );
    }
    let edge = p.register(closed).await;
    let path = format!("{SUB}/{edge}");
    assert_eq!(
        p.write(&path, "tuple", json!([1, true, "ACTIVE"])).await.0,
        400
    );
    for v in variants {
        let body = json!({"mode":v,"expectedGeneration":1,"enabled":true});
        assert_eq!(
            p.write(&path, &Uuid::new_v4().to_string(), body).await.0,
            400
        );
    }
    assert!(p.ids(p.seal().await).await.is_empty());
    assert_eq!(
        p.write(
            &path,
            "activate",
            json!({"mode":"ACTIVE","expectedGeneration":1,"enabled":true})
        )
        .await
        .0,
        200
    );
}

#[tokio::test]
async fn after_independent_resolution_same_visit_has_a_new_provable_rejection() {
    use svc_workflow::application::workflow_instance::assistance::resolve_assistance;
    use svc_workflow::domain::workflow_instance::assistance::ResolveAssistanceCommand;
    let (p, id) = armed_pair().await;
    let pool = &p.a.pool;
    assert_eq!(worker().run_once(pool).await, Some(1));
    let child = p.states(id).await.2.unwrap();
    let start =
        p.a.submit(transition_command(
            p.a.owner,
            child,
            1,
            p.b.advance_start_work,
            Some(json!({"result":"ready"})),
        ))
        .await
        .unwrap();
    let v = current_visit_of(pool, child).await;
    let version = start.workflow_state_version;
    let tag = format!("age_{}", id.simple());
    let ddl = format!(
        "CREATE FUNCTION {tag}() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN NEW.observed_at=NEW.observed_at-interval '301 seconds';RETURN NEW;END $$;
        CREATE TRIGGER {tag} BEFORE INSERT ON workflow_wake_admission_holds FOR EACH ROW
          WHEN (NEW.workflow_instance_id='{child}') EXECUTE FUNCTION {tag}()"
    );
    sqlx::raw_sql(&ddl).execute(pool).await.unwrap();
    let attempt = |n| transition_command(p.a.reviewer, child, n, p.b.return_work_start, None);
    let err = execute(pool, AdmissionGate::disabled(), attempt(version))
        .await
        .unwrap_err();
    assert!(
        matches!(err, ExecuteWorkflowTransitionError::AdmissionFailed(_)),
        "{err:?}"
    );
    let first = hold(pool, child).await;
    let opened = request_assistance(
        pool,
        RequestAssistanceCommand {
            principal_id: PrincipalId::from_uuid(p.a.reviewer),
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".into(),
            workflow_instance_id: WorkflowInstanceId::from_uuid(child),
            current_node_visit_id: NodeVisitId::from_uuid(v),
            expected_workflow_state_version: version,
            request: AssistancePayload {
                message: "recheck".into(),
                supporting_payload: None,
            },
        },
        5,
    )
    .await
    .unwrap();
    assert_eq!(outcome(pool, child).await.0, "OW");
    let cleared = resolve_assistance(
        pool,
        ResolveAssistanceCommand {
            principal_id: PrincipalId::from_uuid(p.a.owner),
            idempotency_key: Uuid::new_v4().to_string(),
            command_schema_version: "v1".into(),
            assistance_case_id: AssistanceCaseId::from_uuid(opened.assistance_case_id),
            expected_workflow_state_version: opened.workflow_state_version,
            resolution: AssistancePayload {
                message: "rechecked".into(),
                supporting_payload: None,
            },
        },
    )
    .await
    .unwrap();
    assert_eq!(current_visit_of(pool, child).await, v);
    assert!(cleared.workflow_state_version > version);
    assert_eq!(outcome(pool, child).await.0, "AG");
    let cmd = attempt(cleared.workflow_state_version);
    for _ in 0..2 {
        let err = execute(pool, AdmissionGate::disabled(), cmd.clone())
            .await
            .unwrap_err();
        assert!(
            matches!(err, ExecuteWorkflowTransitionError::AdmissionFailed(_)),
            "{err:?}"
        );
        assert_eq!(outcome(pool, child).await.0, "SY");
    }
    sqlx::raw_sql(&format!(
        "DROP TRIGGER {tag} ON workflow_wake_admission_holds; DROP FUNCTION {tag}()"
    ))
    .execute(pool)
    .await
    .unwrap();
    responsibility_worker::tick_with_gate(pool, true).await;
    let rows: Vec<(Uuid, i32, String, String, String)> = sqlx::query_as(
        "SELECT activation_id,state_version,observed_at::text,request_digest,disposition
           FROM workflow_wake_admission_holds WHERE workflow_instance_id=$1 ORDER BY state_version",
    )
    .bind(child)
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        (rows[1].0, version, first.0, first.3, "SUPERSEDED".into())
    );
    assert_eq!(rows[1].1, cleared.workflow_state_version);
    assert_eq!(rows[1].4, "BLOCKED");
    assert_eq!(outcome(pool, child).await.3, "ADMISSION_BLOCKED");
    assert_eq!(current_visit_of(pool, child).await, v);
    assert!(p.a.rows(child).await.is_empty());
}
