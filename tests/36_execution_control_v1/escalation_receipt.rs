//! CTR-SWEC-004/006/009. An ignored committed reply and a missing wake ACK
//! are two independent cuts. Only the latter permits another wake delivery.
//! Neither closes the case nor establishes that Core ran or resumed a turn.

use super::*;
use axum::{http::HeaderMap, http::StatusCode, routing::post, Json, Router};
use sha2::{Digest, Sha256};
use std::{sync::Arc, time::Duration};
use svc_workflow::forum_sync::{
    run_once, ForumClient, OutboxReconcilerConfig, OwnerAssistanceWakeConfig,
};
use tokio::sync::{mpsc, Notify};

/// Only owner wakes can be sent. The receiver reads the first complete request
/// but withholds its response past the real sender timeout.
pub(super) async fn receiver(hold_first: bool) -> (
    String,
    mpsc::UnboundedReceiver<Value>,
    tokio::task::JoinHandle<()>,
) {
    let (capture, observed) = mpsc::unbounded_channel();
    let release = Arc::new(Notify::new());
    let first = Arc::new(std::sync::atomic::AtomicBool::new(hold_first));
    let app = Router::new()
        .route(
            "/oauth/token",
            post(|| async {
                Json(json!({
                    "access_token": "fixture-only", "token_type": "Bearer",
                    "scope": "workflow.execute", "expires_in": 600
                }))
            }),
        )
        .route(
            "/workflow-execution/owner-assistance-wakes",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let capture = capture.clone();
                let first = first.clone();
                let release = release.clone();
                async move {
                    if headers.get("authorization").and_then(|h| h.to_str().ok())
                        != Some("Bearer fixture-only")
                    {
                        return StatusCode::UNAUTHORIZED;
                    }
                    capture.send(body).unwrap();
                    if first.swap(false, std::sync::atomic::Ordering::SeqCst) {
                        release.notified().await;
                    } else {
                        release.notify_one();
                    }
                    StatusCode::NO_CONTENT
                }
            }),
        );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    (base, observed, server)
}

pub(super) fn wake_client(base: &str) -> ForumClient {
    let config = OutboxReconcilerConfig {
        forum: None,
        kick: None,
        poll_interval_ms: 250,
        owner_assistance_wake: Ok(Some(OwnerAssistanceWakeConfig {
            url: format!("{base}/workflow-execution/owner-assistance-wakes"),
            auth_base_url: base.into(),
            client_id: "fixture-client".into(),
            client_secret: "fixture-only".into(),
            audience: "svc-workflow".into(),
        })),
        hr_escalation_wake: Ok(None),
    };
    ForumClient::new(config)
}

// The reconciler selects rows across the database, so use a fresh migrated
// database like 48_outbox_three_channels. Never seed or modify an outbox row.
#[tokio::test]
async fn lost_escalation_reply_keeps_one_owner_wake() {
    let admin = PgPool::connect(&common::admin_database_url())
        .await
        .unwrap();
    let db = format!("wec_receipt_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {db}"))
        .execute(&admin)
        .await
        .unwrap();
    let url = format!("{}/{db}", common::test_database_base());
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate::Migrator::new(std::path::Path::new("migrations"))
        .await
        .unwrap()
        .run(&pool)
        .await
        .unwrap();

    let mock = common::MockJwksServer::start().await;
    let (owner, domain) = common::seed_principal_and_domain(&pool).await;
    common::seed_domain_owner(&pool, domain, owner).await;
    let creator = seed_agent(&pool).await;
    seed_domain_member(&pool, domain, creator).await;
    let poller = seed_agent(&pool).await;
    grant_scheduler_read(&pool, poller).await;
    let read = direct_token(poller, "workflow.read", &mock.key_pair);
    let execute = direct_token(poller, "workflow.execute", &mock.key_pair);
    let (definition, ..) = seed_v1_definition(&pool, domain, seed_agent(&pool).await).await;
    let (instance, visit, version) = create_instance(&pool, creator, domain, definition).await;
    assert_eq!(version, 1);
    let app = build_app_with_policy(pool.clone(), &mock.url, 3);
    let due = collect_all_due(app.clone(), &read).await;
    assert_eq!(due.as_array().unwrap().len(), 1);
    assert_eq!(due[0]["workflowInstanceId"], json!(instance));
    assert_eq!(due[0]["nodeVisitId"], json!(visit));
    let intent: Uuid = sqlx::query_scalar(
        "SELECT activation_id FROM workflow_activations WHERE workflow_instance_id=$1
         AND node_visit_id=$2 AND activation_kind='DISPATCH_INTENT'",
    )
    .bind(instance)
    .bind(visit)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(due[0]["dispatchIntentId"], json!(intent));

    // Exhaustion is a synthetic scheduler input. The opaque producer fence
    // uses this particular Visit and generation, never an unrelated UUID.
    let fence = |generation: u32| {
        let digest = Sha256::digest(format!("{visit}#gen{generation}"));
        format!("wfeat-{}", hex::encode(&digest[..12]))
    };
    let path = format!("/internal/v1/workflow-instances/{instance}/execution-escalations");
    let key = format!("esc-{intent}-3");
    let body = json!({
        "nodeVisitId": visit, "reason": "ATTEMPTS_EXHAUSTED",
        "attemptCount": 3, "lastAttemptId": fence(3), "dispatchIntentId": intent
    });
    let request = Request::post(&path)
        .header("authorization", format!("Bearer {execute}"))
        .header("idempotency-key", &key)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    // Cut 1. Let the actual command finish. Lose the entire HTTP response,
    // including the case id, without consuming its status or response body.
    drop(app.oneshot(request).await.unwrap());
    pool.close().await;

    let pool = PgPool::connect(&url).await.unwrap();
    let app = build_app_with_policy(pool.clone(), &mock.url, 3);
    assert_eq!(collect_all_due(app, &read).await, json!([]));
    // Before any retry, require the same inserting transaction (xmin) for
    // the original scoped receipt, request, case, state bump, event and wake.
    let (case, wake, receipt, support, payload): (Uuid, Uuid, Value, Value, Value) =
        sqlx::query_as(
            "SELECT c.assistance_case_id,o.outbox_id,r.response_body,
                    c.request_payload->'supportingPayload',o.payload
               FROM workflow_instances i
               JOIN workflow_assistance_cases c USING (workflow_instance_id)
               JOIN workflow_m5_case_births b USING (assistance_case_id)
               JOIN workflow_command_receipts q ON q.command_id=c.request_command_id
               JOIN workflow_events e ON e.command_id=q.command_id
               JOIN workflow_command_receipts r ON q.idempotency_key='policy-req:'||r.command_id
               JOIN workflow_outbox o ON o.workflow_instance_id=i.workflow_instance_id
              WHERE i.workflow_instance_id=$1 AND i.current_node_visit_id=$2
                AND i.workflow_state_version=2 AND i.execution_class='BUSINESS'
                AND c.node_visit_id=$2 AND c.status='OWNER_PENDING' AND c.requested_by_principal_id=$3
                AND NOT b.managed AND b.source='SYSTEM_EXECUTION_ESCALATION'
                AND b.initial_owner_id=$5 AND b.domain_id=i.domain_id
                AND r.principal_id=$3 AND r.idempotency_key=$4 AND r.receipt_status='COMPLETED'
                AND r.command_type='SYSTEM_EXECUTION_ESCALATION' AND r.response_status=200
                AND q.command_type='REQUEST_WORKFLOW_ASSISTANCE' AND q.receipt_status='COMPLETED'
                AND e.workflow_instance_id=$1 AND e.event_type='ASSISTANCE_REQUESTED'
                AND e.source_node_visit_id=$2 AND e.target_node_visit_id=$2
                AND e.old_workflow_state_version=1 AND e.new_workflow_state_version=2 AND e.event_sequence=2
                AND o.outbox_kind='OWNER_ASSISTANCE_WAKE'
                AND o.event_key='owner-assistance:'||c.assistance_case_id
                AND o.attempt_count=0 AND o.delivered_at IS NULL AND o.dead_lettered_at IS NULL
                AND i.xmin=r.xmin AND q.xmin=r.xmin AND c.xmin=r.xmin
                AND e.xmin=r.xmin AND o.xmin=r.xmin"
        )
        .bind(instance)
        .bind(visit)
        .bind(poller)
        .bind(&key)
        .bind(owner)
        .fetch_one(&pool)
        .await
        .expect("co-committed receipt, case, state, event and wake");

    assert_eq!(
        support,
        json!({
            "source": "execution_policy", "reason": "ATTEMPTS_EXHAUSTED", "attemptCount": 3,
            "lastAttemptId": fence(3), "dispatchIntentId": intent
        })
    );
    assert_eq!(
        payload,
        json!({
            "workflowInstanceId": instance, "nodeVisitId": visit, "assistanceCaseId": case,
            "ownerPrincipalId": owner, "reason": "ATTEMPTS_EXHAUSTED"
        })
    );
    assert_eq!(
        receipt,
        json!({
            "escalated": true, "assistanceCaseId": case, "ownerPrincipalId": owner,
            "workflowStateVersion": 2, "eventSequence": 2
        })
    );
    let (base, mut observed, receiver_task) = receiver(true).await;
    // Cut 2. The receiver observed the exact committed payload. Without an
    // ACK the durable wake remains pending even though the command succeeded.
    let client = wake_client(&base);
    assert_eq!(run_once(&pool, &client).await, 0);
    assert_eq!(observed.try_recv().unwrap(), payload);
    assert!(observed.try_recv().is_err());
    drop(client);
    pool.close().await;

    let pool = PgPool::connect(&url).await.unwrap();
    // Observe the real backoff without changing any timestamp.
    tokio::time::timeout(
        Duration::from_secs(6),
        sqlx::query(
            "SELECT pg_sleep(GREATEST(0,EXTRACT(EPOCH FROM next_attempt_at-clock_timestamp())))
           FROM workflow_outbox WHERE outbox_id=$1 AND attempt_count=1
            AND delivered_at IS NULL AND dead_lettered_at IS NULL",
        )
        .bind(wake)
        .fetch_one(&pool),
    )
    .await
    .unwrap()
    .expect("original wake is pending");
    let client = wake_client(&base);
    assert_eq!(run_once(&pool, &client).await, 1);
    assert_eq!(observed.try_recv().unwrap(), payload);
    assert!(observed.try_recv().is_err());

    // Only now recover the original command reply. The durable delivery above
    // was independent of any caller retry, even with the Visit off the feed.
    let app = build_app_with_policy(pool.clone(), &mock.url, 3);
    let issue = |body| do_post(app.clone(), &path, &execute, body, &key);
    assert_eq!(issue(body.clone()).await, (200, receipt.clone()));
    let mut other = body.clone();
    other["lastAttemptId"] = json!(fence(2));
    assert_eq!(issue(other).await.0, 409);
    assert_eq!(issue(body).await, (200, receipt));
    assert_eq!(run_once(&pool, &client).await, 0);
    assert!(observed.try_recv().is_err());
    receiver_task.abort();

    // One durable wake, two transport observations, no workflow resume.
    let final_state: (i32, Uuid, i64, i64, i64, bool) = sqlx::query_as(
        "SELECT i.workflow_state_version,i.current_node_visit_id,
                (SELECT count(*) FROM workflow_assistance_cases),
                (SELECT count(*) FROM workflow_events WHERE event_type='ASSISTANCE_REQUESTED'),
                (SELECT count(*) FROM workflow_outbox WHERE outbox_kind='OWNER_ASSISTANCE_WAKE'),
                c.status='OWNER_PENDING' AND o.delivered_at IS NOT NULL AND o.dead_lettered_at IS NULL
           FROM workflow_instances i
           JOIN workflow_assistance_cases c USING (workflow_instance_id)
           JOIN workflow_outbox o USING (workflow_instance_id)
          WHERE i.workflow_instance_id=$1 AND c.assistance_case_id=$2
            AND o.outbox_id=$3 AND o.payload=$4
            AND EXISTS (SELECT 1 FROM workflow_activations a
                         LEFT JOIN workflow_activation_closures x USING (activation_id)
                        WHERE a.activation_id=$5 AND a.node_visit_id=c.node_visit_id
                          AND a.workflow_instance_id=i.workflow_instance_id AND x.activation_id IS NULL)",
    )
    .bind(instance)
    .bind(case)
    .bind(wake)
    .bind(&payload)
    .bind(intent)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(final_state, (2, visit, 1, 1, 1, true));
    assert_eq!(collect_all_due(app, &read).await, json!([]));
    pool.close().await;
    sqlx::query(&format!("DROP DATABASE {db}"))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
}
