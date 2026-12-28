//! Two regression surfaces, both motivated by production incidents:
//!
//! 1. SMV3 (`semantic_model_version = 3`, Visit Activation) graph replacement
//!    must persist `submission_schema` on ADVANCE and RETURN edges alike.
//!    The binary that served production before the 2026-12-05 reload
//!    (PID 29889, build source no longer reachable after the main re-root)
//!    silently dropped ADVANCE-edge schemas — the published v8 of
//!    `global-stall-governance-recovery-v1` carried NULL advance schemas
//!    while its RETURN schema survived. This test locks the invariant at the
//!    HTTP authoring round-trip level so the drop can never come back
//!    silently.
//!
//! 2. Control-plane thinning guard (CTR-TCP-001, aligned with the thin
//!    control-plane slice of mayf3/primitives#38, merged at
//!    `e46a165cf7f9b7504a34029c3b1aef667ba04837`): an edge whose
//!    `submission_schema` declares the `x-control-plane` reference-only
//!    policy hard-rejects inline body carriers (`inline_body_forbidden`)
//!    and oversized payloads (`control_plane_payload_too_large`) with
//!    structured 422 codes, while edges without the keyword remain
//!    untouched (backward compatibility with the transitional blog v10).

#![allow(unused_imports, unused_variables)]

#[path = "common/mod.rs"]
mod common;

use axum::body::{to_bytes, Body};
use axum::http::Request;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use svc_workflow::application::definition::repository::DefinitionRepository;
use svc_workflow::application::provisioning::ProvisioningConfig;
use svc_workflow::application::workflow_instance::create::create_workflow_instance;
use svc_workflow::application::workflow_instance::execute_transition::execute_workflow_transition;
use svc_workflow::auth::{AuthV1CanaryConfig, JwksConfig};
use svc_workflow::domain::ids::*;
use svc_workflow::domain::workflow_instance::commands::{
    CreateWorkflowInstanceCommand, ExecuteWorkflowTransitionCommand,
};
use svc_workflow::domain::workflow_instance::errors::ExecuteWorkflowTransitionError;
use svc_workflow::http::{self, AppState, HttpConfig};
use svc_workflow::store::postgres::definition_repository::PgDefinitionRepository;

fn build_app(pool: sqlx::PgPool, jwks_url: &str) -> axum::Router {
    let config = HttpConfig {
        admission: common::admitting_config(),
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        request_body_max_bytes: 2_097_152,
        request_timeout_seconds: 30,
        jwks_config: JwksConfig {
            jwks_url: jwks_url.to_string(),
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
            allowed_client_id: "test-client".to_string(),
            allowed_sub: String::new(),
            allowed_delegating_sub: String::new(),
            jwks_url: jwks_url.to_string(),
            issuer: "auth-service".to_string(),
            audience: "svc-workflow".to_string(),
            cache_ttl_secs: 300,
            http_timeout_secs: 5,
            max_stale_secs: 600,
            clock_skew_seconds: 60,
        },
    };
    http::router(AppState::new(pool, &config), &config)
}

async fn request(
    app: &axum::Router,
    method: &str,
    path: &str,
    token: &str,
    body: Value,
) -> (u16, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("authorization", format!("Bearer {token}"))
                .header("idempotency-key", Uuid::new_v4().to_string())
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn smv3_graph_with_schemas(id: Uuid) -> Value {
    let advance_schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary"],
        "properties": {"summary": {"type": "string", "minLength": 1}},
    });
    let return_schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["rootCauseNodeVisitId", "reasonCode", "reason", "returnReason", "missingEvidence"],
        "properties": {
            "rootCauseNodeVisitId": {"type": "string"},
            "reasonCode": {"type": "string"},
            "reason": {"type": "string"},
            "returnReason": {"type": "string"},
            "missingEvidence": {"type": "array", "items": {"type": "string"}},
        },
    });
    json!({
        "definitionVersionId": id,
        "nodes": [
            {"node_key": "step_1", "display_name": "Step 1", "order_index": 0, "node_type": "TASK",
             "assignee_ref_type": "WORKFLOW_CREATOR", "primary_advance_transition_key": "advance_1"},
            {"node_key": "step_2", "display_name": "Step 2", "order_index": 1, "node_type": "TASK",
             "assignee_ref_type": "WORKFLOW_CREATOR", "primary_advance_transition_key": "advance_2"},
            {"node_key": "done", "display_name": "Done", "order_index": 2, "node_type": "TERMINAL"},
        ],
        "transitions": [
            {"transition_key": "advance_1", "display_name": "Advance 1", "source_node_key": "step_1",
             "target_node_key": "step_2", "transition_effect": "ADVANCE",
             "submission_schema": advance_schema},
            {"transition_key": "advance_2", "display_name": "Advance 2", "source_node_key": "step_2",
             "target_node_key": "done", "transition_effect": "ADVANCE",
             "submission_schema": advance_schema},
            {"transition_key": "return_2_1", "display_name": "Return", "source_node_key": "step_2",
             "target_node_key": "step_1", "transition_effect": "RETURN",
             "submission_schema": return_schema},
        ],
    })
}

#[tokio::test]
async fn smv3_replace_graph_persists_advance_and_return_schemas_through_publish() {
    let pool = common::create_pool().await;
    let owner = common::seed_second_principal(&pool).await;
    let (_, domain) = common::seed_principal_and_domain(&pool).await;
    common::seed_domain_owner(&pool, domain, owner).await;
    let jwks = common::MockJwksServer::start().await;
    let app = build_app(pool.clone(), &jwks.url);
    let token = common::v1_token(
        owner,
        "workflow.execute workflow.read",
        "test-client",
        300,
        &jwks.key_pair,
    );

    let root = format!("/internal/v1/domains/{domain}/definitions");
    let (status, def) = request(
        &app,
        "POST",
        &root,
        &token,
        json!({"definitionKey": format!("smv3-schema-{}", Uuid::new_v4()),
               "displayName": "SMV3 schema persistence"}),
    )
    .await;
    assert_eq!(status, 200, "{def}");
    let def_id = def["workflowDefinitionId"].as_str().unwrap();
    let base = format!("{root}/{def_id}");

    let (status, version) = request(
        &app,
        "POST",
        &format!("{base}/versions"),
        &token,
        json!({"semanticModelVersion": 3}),
    )
    .await;
    assert_eq!(status, 200, "{version}");
    let id = Uuid::parse_str(version["definitionVersionId"].as_str().unwrap()).unwrap();

    let graph = smv3_graph_with_schemas(id);
    let (status, replaced) = request(&app, "PUT", &format!("{base}/draft"), &token, graph).await;
    assert_eq!(status, 200, "{replaced}");

    // Regression core: ADVANCE and RETURN submission schemas must both be
    // persisted after replace_graph on an SMV3 draft.
    let persisted: Vec<(String, Option<Value>)> = sqlx::query_as(
        "SELECT transition_key, submission_schema FROM workflow_transition_definitions \
         WHERE definition_version_id = $1 ORDER BY transition_key",
    )
    .bind(id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let by_key: std::collections::HashMap<String, Option<Value>> = persisted.into_iter().collect();
    assert_eq!(by_key.len(), 3);
    for key in ["advance_1", "advance_2"] {
        let schema = by_key
            .get(key)
            .expect("transition row")
            .as_ref()
            .unwrap_or_else(|| panic!("{key} submission_schema was dropped on SMV3"));
        assert_eq!(schema["required"][0], "summary", "{key}");
    }
    let return_schema = by_key
        .get("return_2_1")
        .expect("transition row")
        .as_ref()
        .expect("return_2_1 submission_schema was dropped on SMV3");
    assert!(
        return_schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "rootCauseNodeVisitId"),
        "{return_schema}"
    );

    // And the schemas survive publish.
    let (status, published) = request(
        &app,
        "POST",
        &format!("{base}/publish"),
        &token,
        json!({"versionId": id}),
    )
    .await;
    assert_eq!(status, 200, "{published}");
    let after_publish: Vec<(String, Option<Value>)> = sqlx::query_as(
        "SELECT transition_key, submission_schema FROM workflow_transition_definitions \
         WHERE definition_version_id = $1 ORDER BY transition_key",
    )
    .bind(id)
    .fetch_all(&pool)
    .await
    .unwrap();
    let after_by_key: std::collections::HashMap<String, Option<Value>> =
        after_publish.into_iter().collect();
    for key in ["advance_1", "advance_2", "return_2_1"] {
        assert!(
            after_by_key.get(key).expect("row").is_some(),
            "{key} submission_schema lost after publish"
        );
    }
}

/// Seed a published Legacy definition: entry DRAFT node → REVIEW node
/// (ADVANCE with a reference-only control-plane policy bound of 64 bytes)
/// → TERMINAL. A second ADVANCE edge (review → done2) carries NO keyword,
/// proving backward compatibility: inline body keys pass unguarded edges.
#[allow(clippy::too_many_arguments)]
async fn seed_guard_graph(
    pool: &sqlx::PgPool,
    domain_id: Uuid,
    creator: Uuid,
) -> (Uuid, Uuid, Uuid, Uuid, Uuid) {
    let def_id = Uuid::new_v4();
    let ver_id = Uuid::new_v4();
    let def_key = format!("cp-guard-{}", &Uuid::new_v4().to_string()[..8]);

    sqlx::query(
        "INSERT INTO workflow_definitions (workflow_definition_id, domain_id, definition_key, display_name) \
         VALUES ($1, $2, $3, 'CP Guard')",
    )
    .bind(def_id)
    .bind(domain_id)
    .bind(&def_key)
    .execute(pool)
    .await
    .expect("insert def");
    sqlx::query(
        "INSERT INTO workflow_definition_versions (definition_version_id, workflow_definition_id, \
         version_number, version_status, context_schema) VALUES ($1, $2, 1, 'DRAFT', NULL)",
    )
    .bind(ver_id)
    .bind(def_id)
    .execute(pool)
    .await
    .expect("insert version");

    let draft_id = Uuid::new_v4();
    let review_id = Uuid::new_v4();
    let term_id = Uuid::new_v4();
    let term2_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO workflow_node_definitions (node_id, definition_version_id, node_key, \
         display_name, order_index, node_type, assignee_ref_type, fixed_principal_id) \
         VALUES ($1, $2, 'draft', 'Draft', 0, 'DRAFT', 'FIXED_PRINCIPAL', $3)",
    )
    .bind(draft_id)
    .bind(ver_id)
    .bind(creator)
    .execute(pool)
    .await
    .expect("insert draft node");
    sqlx::query(
        "INSERT INTO workflow_node_definitions (node_id, definition_version_id, node_key, \
         display_name, order_index, node_type, assignee_ref_type, fixed_principal_id) \
         VALUES ($1, $2, 'review', 'Review', 1, 'NORMAL', 'FIXED_PRINCIPAL', $3)",
    )
    .bind(review_id)
    .bind(ver_id)
    .bind(creator)
    .execute(pool)
    .await
    .expect("insert review node");
    sqlx::query(
        "INSERT INTO workflow_node_definitions (node_id, definition_version_id, node_key, \
         display_name, order_index, node_type, assignee_ref_type) \
         VALUES ($1, $2, 'done', 'Done', 2, 'TERMINAL', NULL)",
    )
    .bind(term_id)
    .bind(ver_id)
    .execute(pool)
    .await
    .expect("insert terminal node");
    sqlx::query(
        "INSERT INTO workflow_node_definitions (node_id, definition_version_id, node_key, \
         display_name, order_index, node_type, assignee_ref_type) \
         VALUES ($1, $2, 'done2', 'Done 2', 3, 'TERMINAL', NULL)",
    )
    .bind(term2_id)
    .bind(ver_id)
    .execute(pool)
    .await
    .expect("insert second terminal node");

    // The guarded edge: reference-only policy with a tight 64-byte bound.
    let guard_advance = Uuid::new_v4();
    let guard_schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["implementationSummary"],
        "properties": {"implementationSummary": {"type": "string"}},
        "x-control-plane": {"mode": "reference-only", "maxBytes": 64},
    });
    sqlx::query(
        "INSERT INTO workflow_transition_definitions (transition_id, definition_version_id, \
         transition_key, display_name, source_node_id, target_node_id, transition_effect, \
         submission_schema) VALUES ($1, $2, 'advance-review', 'To Review', $3, $4, 'ADVANCE', $5)",
    )
    .bind(guard_advance)
    .bind(ver_id)
    .bind(draft_id)
    .bind(review_id)
    .bind(serde_json::to_value(guard_schema).unwrap())
    .execute(pool)
    .await
    .expect("insert guarded advance");
    sqlx::query("UPDATE workflow_node_definitions SET primary_advance_transition_id = $1 WHERE node_id = $2")
        .bind(guard_advance)
        .bind(draft_id)
        .execute(pool)
        .await
        .expect("set primary");

    // The unguarded edge: no x-control-plane keyword — legacy compatible.
    let free_advance = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workflow_transition_definitions (transition_id, definition_version_id, \
         transition_key, display_name, source_node_id, target_node_id, transition_effect, \
         submission_schema) VALUES ($1, $2, 'advance-free', 'To Done 2', $3, $4, 'ADVANCE', \
         '{\"type\":\"object\",\"properties\":{\"body\":{\"type\":\"string\"},\"note\":{\"type\":\"string\"}}}'::jsonb)",
    )
    .bind(free_advance)
    .bind(ver_id)
    .bind(review_id)
    .bind(term2_id)
    .execute(pool)
    .await
    .expect("insert free advance");
    sqlx::query("UPDATE workflow_node_definitions SET primary_advance_transition_id = $1 WHERE node_id = $2")
        .bind(free_advance)
        .bind(review_id)
        .execute(pool)
        .await
        .expect("set primary on review");

    sqlx::query("UPDATE workflow_definition_versions SET version_status = 'PUBLISHED' WHERE definition_version_id = $1")
        .bind(ver_id)
        .execute(pool)
        .await
        .expect("publish");

    (ver_id, guard_advance, free_advance, review_id, term2_id)
}

fn make_create_command(
    principal_id: Uuid,
    domain_id: Uuid,
    definition_version_id: Uuid,
) -> CreateWorkflowInstanceCommand {
    CreateWorkflowInstanceCommand {
        principal_id: PrincipalId::from_uuid(principal_id),
        idempotency_key: Uuid::new_v4().to_string(),
        command_schema_version: "v1".to_string(),
        execution_class: svc_workflow::domain::enums::WorkflowExecutionClass::NonBusinessTest,
        domain_id: DomainId::from_uuid(domain_id),
        definition_version_id: DefinitionVersionId::from_uuid(definition_version_id),
        external_reference: None,
        external_url: None,
        metadata: serde_json::json!({"source": "test"}),
        context_payload: serde_json::json!({"type": "object"}),
    }
}

fn make_transition_command(
    principal_id: Uuid,
    instance_id: Uuid,
    state_version: i32,
    transition_id: Uuid,
    submission_payload: Option<Value>,
) -> ExecuteWorkflowTransitionCommand {
    ExecuteWorkflowTransitionCommand {
        principal_id: PrincipalId::from_uuid(principal_id),
        idempotency_key: Uuid::new_v4().to_string(),
        command_schema_version: "v1".to_string(),
        workflow_instance_id: WorkflowInstanceId::from_uuid(instance_id),
        expected_workflow_state_version: state_version,
        transition_definition_id: TransitionId::from_uuid(transition_id),
        submission_payload,
    }
}

#[tokio::test]
async fn control_plane_guard_rejects_inline_and_oversized_with_structured_codes() {
    let pool = common::create_pool().await;
    let (creator, domain) = common::seed_principal_domain_with_owner(&pool).await;
    let (ver_id, guard_advance, free_advance, _review, _term2) =
        seed_guard_graph(&pool, domain, creator).await;

    let create_result = create_workflow_instance(
        &pool,
        common::admitting_gate(),
        make_create_command(creator, domain, ver_id),
    )
    .await
    .expect("create instance");
    let instance_id = create_result.workflow_instance_id;

    // 1. Inline body carrier key at the top level → 422 inline_body_forbidden.
    let inline = json!({
        "implementationSummary": "ok",
        "body": "large document body smuggled into the control plane",
    });
    let error = execute_workflow_transition(
        &pool,
        common::admitting_gate(),
        make_transition_command(creator, instance_id, 1, guard_advance, Some(inline)),
    )
    .await
    .expect_err("inline body must be rejected");
    match &error {
        ExecuteWorkflowTransitionError::ControlPlaneInlineBodyForbidden { field } => {
            assert_eq!(field, "body");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(
        svc_workflow::domain::workflow_instance::errors::transition_error_label(&error),
        "inline_body_forbidden"
    );
    assert_eq!(
        svc_workflow::domain::workflow_instance::errors::transition_error_code(&error),
        422
    );

    // 2. Nested carrier key → same rejection.
    let nested = json!({
        "implementationSummary": "ok",
        "evidenceRefs": [{"mediaType": {"content": "x"}}],
    });
    let error = execute_workflow_transition(
        &pool,
        common::admitting_gate(),
        make_transition_command(creator, instance_id, 1, guard_advance, Some(nested)),
    )
    .await
    .expect_err("nested carrier must be rejected");
    assert!(matches!(
        &error,
        ExecuteWorkflowTransitionError::ControlPlaneInlineBodyForbidden { .. }
    ));

    // 3. Clean but oversized payload → 422 control_plane_payload_too_large.
    let oversized = json!({
        "implementationSummary": "x".repeat(200),
    });
    let error = execute_workflow_transition(
        &pool,
        common::admitting_gate(),
        make_transition_command(creator, instance_id, 1, guard_advance, Some(oversized)),
    )
    .await
    .expect_err("oversized payload must be rejected");
    match &error {
        ExecuteWorkflowTransitionError::ControlPlanePayloadTooLarge { size, limit } => {
            assert_eq!(*limit, 64);
            assert!(*size > 64);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(
        svc_workflow::domain::workflow_instance::errors::transition_error_label(&error),
        "control_plane_payload_too_large"
    );
    assert_eq!(
        svc_workflow::domain::workflow_instance::errors::transition_error_code(&error),
        422
    );

    // 4. Clean, small, reference-shaped payload passes the guard.
    let clean = json!({
        "implementationSummary": "ok",
    });
    let result = execute_workflow_transition(
        &pool,
        common::admitting_gate(),
        make_transition_command(creator, instance_id, 1, guard_advance, Some(clean)),
    )
    .await
    .expect("clean reference payload must pass");
    let _ = result;

    // 5. Backward compatibility: the unguarded edge accepts inline body keys.
    //    Second instance: clean pass through the guarded edge first (state 1
    //    → 2), then the keyword-free edge accepts a body-key payload.
    let create2 = create_workflow_instance(
        &pool,
        common::admitting_gate(),
        make_create_command(creator, domain, ver_id),
    )
    .await
    .expect("create second instance");
    let second = create2.workflow_instance_id;
    let clean_advance = json!({"implementationSummary": "ok"});
    execute_workflow_transition(
        &pool,
        common::admitting_gate(),
        make_transition_command(creator, second, 1, guard_advance, Some(clean_advance)),
    )
    .await
    .expect("clean payload passes the guarded edge");
    let legacy = json!({
        "body": "free-form body text",
        "note": "no control-plane keyword on this edge",
    });
    execute_workflow_transition(
        &pool,
        common::admitting_gate(),
        make_transition_command(creator, second, 2, free_advance, Some(legacy)),
    )
    .await
    .expect("unguarded edge keeps accepting inline body keys (blog v10 compat)");
}

#[path = "return_schema/mod.rs"]
mod return_schema;
