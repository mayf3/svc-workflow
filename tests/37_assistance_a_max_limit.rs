//! CTR-T12b (GOAL-WPBC-PHASE2 2026-12-05): the cumulative per-(instance,
//! node) request_assistance cap (`WORKFLOW_POLICY_MAX_ASSISTANCE_PER_NODE`).
//! With aMax = 1: the FIRST assistance round on the node completes normally;
//! the SECOND round (after the first case is resolved) is refused
//! fail-closed with a deterministic 409 `assistance_limit_exceeded` — no
//! unbounded AI-to-AI help loop around the T7 escalation oracle.

#[allow(dead_code, unused_imports)]
#[path = "common/mod.rs"]
mod common;
#[allow(dead_code)]
#[path = "25_workflow_assistance/helpers.rs"]
mod helpers;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use svc_workflow::application::provisioning::ProvisioningConfig;
use svc_workflow::auth::{AuthV1CanaryConfig, JwksConfig};
use svc_workflow::http::{self, AppState, HttpConfig};

fn token(principal_id: Uuid, scope: &str, key_pair: &common::RsaTestKeyPair) -> String {
    common::v1_token(principal_id, scope, "assistance-a-max", 300, key_pair)
}

fn request(
    method: &str,
    uri: &str,
    token: &str,
    key: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"));
    if let Some(key) = key {
        builder = builder.header("idempotency-key", key);
    }
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    builder
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .unwrap()
}

async fn json_body(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn assistance_a_max_node_limit_refuses_second_round_deterministically() {
    let pool = common::create_pool().await;
    let fixture = helpers::setup(&pool).await;
    let mock = common::MockJwksServer::start().await;
    let config = HttpConfig {
        admission: svc_workflow::auth::admission::AdmissionConfig::disabled(),
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        request_body_max_bytes: 2_097_152,
        request_timeout_seconds: 30,
        jwks_config: JwksConfig {
            jwks_url: mock.url.clone(),
            issuer: "auth-service".to_string(),
            audience: "svc-workflow".to_string(),
            cache_ttl_secs: 300,
            http_timeout_secs: 5,
            max_stale_secs: 600,
            clock_skew_seconds: 60,
        },
        provisioning_config: ProvisioningConfig::new(Vec::new()),
        execution_control: svc_workflow::http::ExecutionControlConfig {
            max_returns_per_edge: 3,
            max_assistance_per_node: 1,
        },
        auth_v1_canary_config: AuthV1CanaryConfig {
            enabled: true,
            write_enabled: true,
            allowed_client_id: "assistance-a-max".to_string(),
            allowed_sub: String::new(),
            allowed_delegating_sub: String::new(),
            jwks_url: mock.url.clone(),
            issuer: "auth-service".to_string(),
            audience: "svc-workflow".to_string(),
            cache_ttl_secs: 300,
            http_timeout_secs: 5,
            max_stale_secs: 600,
            clock_skew_seconds: 60,
        },
    };
    let state = AppState::new(pool.clone(), &config);
    let app = http::router(state, &config);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;

    let agent = token(fixture.agent, "workflow.execute workflow.read", &mock.key_pair);
    let owner = token(fixture.owner, "workflow.execute workflow.read", &mock.key_pair);

    // Round 1 (a=0 -> a=1): the only permitted round under aMax=1.
    let first = app
        .clone()
        .oneshot(request(
            "POST",
            &format!(
                "/internal/v1/workflow-instances/{}/assistance-cases",
                fixture.instance
            ),
            &agent,
            Some("a-max-round-1"),
            Some(json!({
                "currentNodeVisitId": fixture.visit,
                "expectedWorkflowStateVersion": 1,
                "request": {"message": "Round 1 under aMax=1"}
            })),
        ))
        .await
        .unwrap();
    assert_eq!(first.status(), StatusCode::CREATED, "round 1 must be admitted");
    let first = json_body(first).await;
    let case_id = first["assistanceCaseId"].as_str().unwrap().to_string();
    assert_eq!(first["workflowStateVersion"], 2);

    // Close round 1 deterministically (owner resolve; workflow state v2 -> v4).
    let resolved = app
        .clone()
        .oneshot(request(
            "POST",
            &format!("/internal/v1/assistance-cases/{case_id}/resolve"),
            &owner,
            Some("a-max-resolve-1"),
            Some(json!({
                "expectedWorkflowStateVersion": 2,
                "resolution": {
                    "message": "Resolve round 1",
                    "supportingPayload": {"approvalReference": "A-MAX-1"}
                }
            })),
        ))
        .await
        .unwrap();
    assert_eq!(resolved.status(), StatusCode::OK, "round-1 resolve failed");
    let resolved_version = json_body(resolved).await["workflowStateVersion"]
        .as_i64()
        .expect("resolve must carry the new workflow state version");

    // Round 2 (a=1 -> would be a=2 > aMax): the SAME node already carries 1
    // prior case, so the request is refused fail-closed BEFORE any state
    // change, with the deterministic T12b envelope.
    let second = app
        .clone()
        .oneshot(request(
            "POST",
            &format!(
                "/internal/v1/workflow-instances/{}/assistance-cases",
                fixture.instance
            ),
            &agent,
            Some("a-max-round-2"),
            Some(json!({
                "currentNodeVisitId": fixture.visit,
                "expectedWorkflowStateVersion": resolved_version,
                "request": {"message": "Round 2 must be refused"}
            })),
        ))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::CONFLICT, "round 2 must be 409");
    let second = json_body(second).await;
    assert_eq!(
        second["error"]["code"], "assistance_limit_exceeded",
        "deterministic T12b envelope required, got {second}"
    );
}

// ---------------------------------------------------------------------------
// CTR-T10 (GOAL-WPBC-PHASE2): the instance detail projection must carry the
// truthful cancelled/archived_at state so downstream dedup can never mistake
// a cancelled instance for an in-flight one (the 2026-12-05 blog-v5 ghost).
// Black-box through the same HTTP consumer path the agents use.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn instance_detail_projection_carries_cancelled_truthfully() {
    let pool = common::create_pool().await;
    let mock = common::MockJwksServer::start().await;
    let (principal_id, domain_id) = common::seed_principal_domain_with_owner(&pool).await;
    let (_, definition_version_id, _) = seed_published_definition_normal_node(&pool, domain_id).await;

    let config = HttpConfig {
        admission: svc_workflow::auth::admission::AdmissionConfig::disabled(),
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        request_body_max_bytes: 2_097_152,
        request_timeout_seconds: 30,
        jwks_config: JwksConfig {
            jwks_url: mock.url.clone(),
            issuer: "auth-service".to_string(),
            audience: "svc-workflow".to_string(),
            cache_ttl_secs: 300,
            http_timeout_secs: 5,
            max_stale_secs: 600,
            clock_skew_seconds: 60,
        },
        provisioning_config: ProvisioningConfig::new(Vec::new()),
        execution_control: svc_workflow::http::ExecutionControlConfig {
            max_returns_per_edge: 3,
            max_assistance_per_node: 5,
        },
        auth_v1_canary_config: AuthV1CanaryConfig {
            enabled: true,
            write_enabled: true,
            allowed_client_id: "assistance-a-max".to_string(),
            allowed_sub: String::new(),
            allowed_delegating_sub: String::new(),
            jwks_url: mock.url.clone(),
            issuer: "auth-service".to_string(),
            audience: "svc-workflow".to_string(),
            cache_ttl_secs: 300,
            http_timeout_secs: 5,
            max_stale_secs: 600,
            clock_skew_seconds: 60,
        },
    };
    let state = svc_workflow::http::AppState::new(pool.clone(), &config);
    let app = svc_workflow::http::router(state, &config);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;

    let t10 = token(principal_id, "workflow.execute workflow.read", &mock.key_pair);
    let request = |method: &str, uri: &str, token: &str, key: Option<&str>, body: Option<Value>| {
        let mut builder = Request::builder().method(method).uri(uri);
        builder = builder.header("authorization", format!("Bearer {token}"));
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        if let Some(value) = &body {
            builder = builder.header("content-type", "application/json");
            builder.body(Body::from(value.to_string())).unwrap()
        } else {
            builder.body(Body::empty()).unwrap()
        }
    };

    // create (owner = creator; normal-node fixture admits creator-driven flow)
    let created = app
        .clone()
        .oneshot(request(
            "POST",
            "/internal/v1/workflow-instances",
            &t10,
            Some("t10-create"),
            Some(json!({
                "domainId": domain_id,
                "definitionVersionId": definition_version_id,
                "externalReference": format!("t10-{}", Uuid::new_v4()),
                "metadata": {},
                "contextPayload": {}
            })),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let created = json_body(created).await;
    let instance_id = created["workflowInstanceId"].as_str().unwrap().to_string();

    // cancel (owner authority; state version sentinel 0 = server-authoritative)
    let cancelled = app
        .clone()
        .oneshot(request(
            "POST",
            &format!("/internal/v1/workflow-instances/{instance_id}/cancel"),
            &t10,
            Some("t10-cancel"),
            Some(json!({ "reason": "T10 projection probe" })),
        ))
        .await
        .unwrap();
    assert_eq!(cancelled.status(), StatusCode::OK, "cancel must succeed");

    // THE T10 ASSERTION: detail carries the truthful cancelled flag.
    let detail = app
        .clone()
        .oneshot(request(
            "GET",
            &format!("/internal/v1/workflow-instances/{instance_id}"),
            &t10,
            None,
            None,
        ))
        .await
        .unwrap();
    assert_eq!(detail.status(), StatusCode::OK);
    let detail = json_body(detail).await;
    // serde-tagged envelope: {visibility, detail:{instance:{...}} | {...participant...}}
    let inner = detail.get("detail").expect("detail envelope must carry content");
    let inst = inner.get("instance").unwrap_or(inner);
    assert_eq!(
        inst.get("cancelled").and_then(|v| v.as_bool()),
        Some(true),
        "detail projection MUST expose cancelled=true after cancellation (T10 ghost-dedup fix)"
    );
    assert!(
        inst.get("archived_at").is_some(),
        "detail projection MUST expose the archived_at field key (null until archived)"
    );
}

/// Local mirror of the 17-series published normal-node seeder (self-contained;
/// draft -> normal -> done with ADVANCE transitions).
async fn seed_published_definition_normal_node(
    pool: &sqlx::PgPool,
    domain_id: Uuid,
) -> (Uuid, Uuid, Uuid) {
    let def_id = Uuid::new_v4();
    let ver_id = Uuid::new_v4();
    let def_key = format!("t10-{}", &Uuid::new_v4().to_string()[..8]);
    sqlx::query("INSERT INTO workflow_definitions (workflow_definition_id, domain_id, definition_key, display_name) VALUES ($1, $2, $3, 'T10 Def')")
        .bind(def_id).bind(domain_id).bind(&def_key).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO workflow_definition_versions (definition_version_id, workflow_definition_id, version_number, version_status, context_schema) VALUES ($1, $2, 1, 'DRAFT', NULL)")
        .bind(ver_id).bind(def_id).execute(pool).await.unwrap();
    let draft_id = Uuid::new_v4();
    let normal_id = Uuid::new_v4();
    let term_id = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_node_definitions (node_id, definition_version_id, node_key, display_name, order_index, node_type, assignee_ref_type) VALUES ($1, $2, 'draft', 'Draft', 0, 'DRAFT', 'WORKFLOW_CREATOR')")
        .bind(draft_id).bind(ver_id).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO workflow_node_definitions (node_id, definition_version_id, node_key, display_name, order_index, node_type, assignee_ref_type) VALUES ($1, $2, 'review', 'Review', 1, 'NORMAL', 'WORKFLOW_CREATOR')")
        .bind(normal_id).bind(ver_id).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO workflow_node_definitions (node_id, definition_version_id, node_key, display_name, order_index, node_type, assignee_ref_type) VALUES ($1, $2, 'done', 'Done', 2, 'TERMINAL', NULL)")
        .bind(term_id).bind(ver_id).execute(pool).await.unwrap();
    let trans1 = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_transition_definitions (transition_id, definition_version_id, transition_key, display_name, source_node_id, target_node_id, transition_effect) VALUES ($1, $2, 'advance-draft', 'To Review', $3, $4, 'ADVANCE')")
        .bind(trans1).bind(ver_id).bind(draft_id).bind(normal_id).execute(pool).await.unwrap();
    sqlx::query("UPDATE workflow_node_definitions SET primary_advance_transition_id = $1 WHERE node_id = $2")
        .bind(trans1).bind(draft_id).execute(pool).await.unwrap();
    let trans2 = Uuid::new_v4();
    sqlx::query("INSERT INTO workflow_transition_definitions (transition_id, definition_version_id, transition_key, display_name, source_node_id, target_node_id, transition_effect) VALUES ($1, $2, 'advance-review', 'To Done', $3, $4, 'ADVANCE')")
        .bind(trans2).bind(ver_id).bind(normal_id).bind(term_id).execute(pool).await.unwrap();
    sqlx::query("UPDATE workflow_node_definitions SET primary_advance_transition_id = $1 WHERE node_id = $2")
        .bind(trans2).bind(normal_id).execute(pool).await.unwrap();
    sqlx::query("UPDATE workflow_definition_versions SET version_status = 'PUBLISHED' WHERE definition_version_id = $1")
        .bind(ver_id).execute(pool).await.unwrap();
    (domain_id, ver_id, normal_id)
}
