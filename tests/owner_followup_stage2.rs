//! ACC-OF-001 / CTR-OF-001: current enabled Owner detail projection.
//!
//! The original Case's `requestCommandId` and birth-derived `decisionCohort`
//! are visible only in the original detail response to the currently enabled
//! Domain Owner of the enabled Domain. Lists, other readers, coordinator
//! projections, external payloads and wakes stay unchanged.

mod common;
#[path = "25_workflow_assistance/helpers.rs"]
mod helpers;

use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use svc_workflow::application::provisioning::{replace_owner, ProvisioningConfig};
use svc_workflow::application::workflow_instance::assistance::{
    get_assistance_case, get_human_required_assistance_case, list_assistance,
    list_human_required_assistance, request_assistance, AssistanceListView,
};
use svc_workflow::auth::{AuthV1CanaryConfig, JwksConfig};
use svc_workflow::domain::ids::{DomainId, PrincipalId};
use svc_workflow::domain::provisioning::ReplaceOwnerCommand;
use svc_workflow::domain::workflow_instance::assistance::DecisionCohort;
use svc_workflow::http::{self, AppState, HttpConfig};
use svc_workflow::store::postgres::decision_handoff as adh;

use helpers::*;

async fn request_new_case(pool: &PgPool, fixture: &Fixture, expected_version: i32) -> (Uuid, Uuid) {
    let mut command = request_command(fixture, Uuid::new_v4().to_string());
    command.expected_workflow_state_version = expected_version;
    let created = request_assistance(pool, command, 5).await.unwrap();
    let request_command_id: Uuid = sqlx::query_scalar(
        "SELECT request_command_id FROM workflow_assistance_cases
         WHERE assistance_case_id=$1",
    )
    .bind(created.assistance_case_id)
    .fetch_one(pool)
    .await
    .unwrap();
    (created.assistance_case_id, request_command_id)
}

async fn set_owner_binding(pool: &PgPool, fixture: &Fixture, enabled: bool) {
    sqlx::query(
        "UPDATE domain_role_bindings
         SET enabled=$2, disabled_at=CASE WHEN $2 THEN NULL ELSE now() END
         WHERE domain_id=$1 AND principal_id=$3 AND role_key='DOMAIN_OWNER'",
    )
    .bind(fixture.domain)
    .bind(enabled)
    .bind(fixture.owner)
    .execute(pool)
    .await
    .unwrap();
}

async fn detail_json(pool: &PgPool, actor: Uuid, case_id: Uuid) -> Value {
    let view = get_assistance_case(pool, actor, case_id).await.unwrap();
    serde_json::to_value(view).unwrap()
}

fn assert_owner_projection(value: &Value, expected_command: Uuid, expected: DecisionCohort) {
    let rendered = value["requestCommandId"]
        .as_str()
        .expect("Owner detail carries requestCommandId");
    let canonical = expected_command.to_string();
    assert_eq!(rendered, canonical);
    assert_eq!(rendered, rendered.to_ascii_lowercase());
    assert_eq!(Uuid::parse_str(rendered).unwrap().to_string(), rendered);
    assert_eq!(value["decisionCohort"], serde_json::to_value(expected).unwrap());
}

fn assert_redacted(value: &Value) {
    assert!(
        value.get("requestCommandId").is_none(),
        "unexpected requestCommandId in {value}"
    );
    assert!(
        value.get("decisionCohort").is_none(),
        "unexpected decisionCohort in {value}"
    );
}

async fn insert_extra_request_receipt(pool: &PgPool, principal: Uuid) -> Uuid {
    let command_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO workflow_command_receipts
         (command_id, principal_id, idempotency_key, command_type, request_hash,
          receipt_status, response_status, response_body, response_digest, completed_at)
         VALUES ($1,$2,$3,'REQUEST_WORKFLOW_ASSISTANCE',$4,
                 'COMPLETED',201,'{}'::jsonb,$5,now())",
    )
    .bind(command_id)
    .bind(principal)
    .bind(Uuid::new_v4().to_string())
    .bind(request_hash("wrong-coordinate request"))
    .bind(request_hash("wrong-coordinate response"))
    .execute(pool)
    .await
    .unwrap();
    command_id
}

#[sqlx::test]
async fn same_visit_cases_bind_owner_detail_to_birth_not_switch(pool: PgPool) {
    let fixture = setup(&pool).await;

    adh::set_domain_cohort(&pool, fixture.domain, true, fixture.owner)
        .await
        .unwrap();
    let (managed_case, managed_command) = request_new_case(&pool, &fixture, 1).await;
    let managed_birth: bool = sqlx::query_scalar(
        "SELECT managed FROM workflow_m5_case_births WHERE assistance_case_id=$1",
    )
    .bind(managed_case)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(managed_birth);

    let resolved = resolve(&pool, &fixture, managed_case, 2).await;
    assert_eq!(resolved.workflow_state_version, 3);

    adh::set_domain_cohort(&pool, fixture.domain, false, fixture.owner)
        .await
        .unwrap();
    let (legacy_case, legacy_command) = request_new_case(&pool, &fixture, 3).await;
    let legacy_birth: bool = sqlx::query_scalar(
        "SELECT managed FROM workflow_m5_case_births WHERE assistance_case_id=$1",
    )
    .bind(legacy_case)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!legacy_birth);
    assert_ne!(managed_case, legacy_case);
    assert_ne!(managed_command, legacy_command);

    let coordinates: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT workflow_instance_id, node_visit_id, domain_id
         FROM workflow_m5_case_births
         WHERE assistance_case_id = ANY($1)
         ORDER BY assistance_case_id",
    )
    .bind(vec![managed_case, legacy_case])
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(coordinates.len(), 2);
    assert_eq!(coordinates[0], coordinates[1], "both Cases share one Visit");
    assert_eq!(coordinates[0].1, fixture.visit);

    // Current switch is OFF: births still decide each Case independently.
    let managed_detail = detail_json(&pool, fixture.owner, managed_case).await;
    assert_owner_projection(&managed_detail, managed_command, DecisionCohort::Managed);
    let legacy_detail = detail_json(&pool, fixture.owner, legacy_case).await;
    assert_owner_projection(&legacy_detail, legacy_command, DecisionCohort::Legacy);

    // Audit after a later switch change: existing Cases are never reclassified.
    adh::set_domain_cohort(&pool, fixture.domain, true, fixture.owner)
        .await
        .unwrap();
    let managed_again = detail_json(&pool, fixture.owner, managed_case).await;
    assert_owner_projection(&managed_again, managed_command, DecisionCohort::Managed);
    let legacy_again = detail_json(&pool, fixture.owner, legacy_case).await;
    assert_owner_projection(&legacy_again, legacy_command, DecisionCohort::Legacy);

    // The original non-Owner requester sees the detail without either field.
    assert_redacted(&detail_json(&pool, fixture.agent, managed_case).await);
    assert_redacted(&detail_json(&pool, fixture.agent, legacy_case).await);

    // Lists never carry the Owner-only projection, even for the Owner.
    let inbox = list_assistance(
        &pool,
        fixture.owner,
        AssistanceListView::OwnerInbox,
        None,
        None,
        50,
    )
    .await
    .unwrap();
    assert_eq!(inbox.items.len(), 1);
    assert_eq!(inbox.items[0].assistance_case_id, legacy_case);
    for item in &inbox.items {
        assert_redacted(&serde_json::to_value(item).unwrap());
    }

    let requested = list_assistance(
        &pool,
        fixture.agent,
        AssistanceListView::RequestedByMe,
        None,
        None,
        50,
    )
    .await
    .unwrap();
    assert_eq!(requested.items.len(), 2);
    for item in &requested.items {
        assert_redacted(&serde_json::to_value(item).unwrap());
    }
}

#[sqlx::test]
async fn owner_replacement_moves_owner_only_detail_fields(pool: PgPool) {
    let fixture = setup(&pool).await;
    let (case_id, command_id) = request_new_case(&pool, &fixture, 1).await;
    assert_owner_projection(
        &detail_json(&pool, fixture.owner, case_id).await,
        command_id,
        DecisionCohort::Legacy,
    );

    replace_owner(
        &pool,
        &ReplaceOwnerCommand {
            domain_id: DomainId::from_uuid(fixture.domain),
            new_owner_id: PrincipalId::from_uuid(fixture.replacement_owner),
        },
        &Uuid::new_v4().to_string(),
        "owner-followup-owner-switch",
        &PrincipalId::from_uuid(fixture.agent),
    )
    .await
    .unwrap();

    assert!(matches!(
        get_assistance_case(&pool, fixture.owner, case_id).await,
        Err(svc_workflow::domain::workflow_instance::assistance::AssistanceError::AssistanceCaseNotFoundOrNotVisible)
    ));
    let stale_inbox = list_assistance(
        &pool,
        fixture.owner,
        AssistanceListView::OwnerInbox,
        None,
        None,
        50,
    )
    .await
    .unwrap();
    assert!(stale_inbox.items.is_empty());

    assert_owner_projection(
        &detail_json(&pool, fixture.replacement_owner, case_id).await,
        command_id,
        DecisionCohort::Legacy,
    );
    assert_redacted(&detail_json(&pool, fixture.agent, case_id).await);
}

#[sqlx::test]
async fn owner_detail_fields_require_enabled_domain_and_owner_binding(pool: PgPool) {
    let fixture = setup(&pool).await;
    let (case_id, command_id) = request_new_case(&pool, &fixture, 1).await;

    assert_redacted(&detail_json(&pool, fixture.agent, case_id).await);

    // Exercise a handover under the single enabled DOMAIN_OWNER invariant.
    set_owner_binding(&pool, &fixture, false).await;
    let binding_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO domain_role_bindings
         (binding_id, domain_id, principal_id, role_key, enabled)
         VALUES ($1,$2,$3,'DOMAIN_OWNER',TRUE)",
    )
    .bind(binding_id)
    .bind(fixture.domain)
    .bind(fixture.agent)
    .execute(&pool)
    .await
    .unwrap();
    assert_owner_projection(
        &detail_json(&pool, fixture.agent, case_id).await,
        command_id,
        DecisionCohort::Legacy,
    );

    sqlx::query(
        "UPDATE domain_role_bindings
         SET enabled=FALSE, disabled_at=now() WHERE binding_id=$1",
    )
    .bind(binding_id)
    .execute(&pool)
    .await
    .unwrap();
    // Still readable as the original requester, but no longer an enabled Owner.
    assert_redacted(&detail_json(&pool, fixture.agent, case_id).await);

    sqlx::query(
        "UPDATE domain_role_bindings
         SET enabled=TRUE, disabled_at=NULL WHERE binding_id=$1",
    )
    .bind(binding_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE domains SET enabled=FALSE WHERE domain_id=$1")
        .bind(fixture.domain)
        .execute(&pool)
        .await
        .unwrap();
    assert_redacted(&detail_json(&pool, fixture.agent, case_id).await);
    assert!(matches!(
        get_assistance_case(&pool, fixture.owner, case_id).await,
        Err(svc_workflow::domain::workflow_instance::assistance::AssistanceError::AssistanceCaseNotFoundOrNotVisible)
    ));
}

#[sqlx::test]
async fn missing_birth_is_unknown_owner_detail(pool: PgPool) {
    let fixture = setup(&pool).await;
    set_owner_binding(&pool, &fixture, false).await;
    let case_id = insert_open_case(&pool, &fixture, fixture.visit).await;
    let command_id: Uuid = sqlx::query_scalar(
        "SELECT request_command_id FROM workflow_assistance_cases
         WHERE assistance_case_id=$1",
    )
    .bind(case_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let births: i64 =
        sqlx::query_scalar("SELECT count(*) FROM workflow_m5_case_births WHERE assistance_case_id=$1")
            .bind(case_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(births, 0);

    set_owner_binding(&pool, &fixture, true).await;
    assert_owner_projection(
        &detail_json(&pool, fixture.owner, case_id).await,
        command_id,
        DecisionCohort::Unknown,
    );

    // A later switch flip must not re-judge missing provenance as managed.
    adh::set_domain_cohort(&pool, fixture.domain, true, fixture.owner)
        .await
        .unwrap();
    assert_owner_projection(
        &detail_json(&pool, fixture.owner, case_id).await,
        command_id,
        DecisionCohort::Unknown,
    );
    assert_redacted(&detail_json(&pool, fixture.agent, case_id).await);
}

#[sqlx::test]
async fn wrong_birth_coordinates_or_command_are_unknown(pool: PgPool) {
    let other = setup(&pool).await;

    for wrong in ["domain", "workflowInstance", "nodeVisit", "requestCommand"] {
        let fixture = setup(&pool).await;
        set_owner_binding(&pool, &fixture, false).await;
        let case_id = insert_open_case(&pool, &fixture, fixture.visit).await;
        let original_command: Uuid = sqlx::query_scalar(
            "SELECT request_command_id FROM workflow_assistance_cases
             WHERE assistance_case_id=$1",
        )
        .bind(case_id)
        .fetch_one(&pool)
        .await
        .unwrap();

        let (domain_id, workflow_instance_id, node_visit_id, request_command_id) = match wrong {
            "domain" => (other.domain, fixture.instance, fixture.visit, original_command),
            "workflowInstance" => (
                fixture.domain,
                other.instance,
                fixture.visit,
                original_command,
            ),
            "nodeVisit" => (fixture.domain, fixture.instance, other.visit, original_command),
            "requestCommand" => (
                fixture.domain,
                fixture.instance,
                fixture.visit,
                insert_extra_request_receipt(&pool, fixture.agent).await,
            ),
            _ => unreachable!(),
        };

        // Test-only corruption fixture: the stored birth exists but does not
        // match R, the original command or rule_version=1.
        sqlx::query(
            "INSERT INTO workflow_m5_case_births
             (assistance_case_id, domain_id, workflow_instance_id, node_visit_id,
              request_command_id, source, initial_owner_id, managed, rule_version)
             VALUES ($1,$2,$3,$4,$5,'REQUEST_WORKFLOW_ASSISTANCE',$6,TRUE,1)",
        )
        .bind(case_id)
        .bind(domain_id)
        .bind(workflow_instance_id)
        .bind(node_visit_id)
        .bind(request_command_id)
        .bind(fixture.owner)
        .execute(&pool)
        .await
        .unwrap();

        set_owner_binding(&pool, &fixture, true).await;
        let detail = detail_json(&pool, fixture.owner, case_id).await;
        assert_owner_projection(&detail, original_command, DecisionCohort::Unknown);
        assert_eq!(detail["assistanceCaseId"], json!(case_id));
    }
}

#[sqlx::test]
async fn non_owner_lists_coordinator_and_outbox_never_include_owner_fields(pool: PgPool) {
    let fixture = setup(&pool).await;
    let (case_id, command_id) = request_new_case(&pool, &fixture, 1).await;
    assert_owner_projection(
        &detail_json(&pool, fixture.owner, case_id).await,
        command_id,
        DecisionCohort::Legacy,
    );
    assert_redacted(&detail_json(&pool, fixture.agent, case_id).await);

    let inbox = list_assistance(
        &pool,
        fixture.owner,
        AssistanceListView::OwnerInbox,
        None,
        None,
        50,
    )
    .await
    .unwrap();
    assert_eq!(inbox.items.len(), 1);
    for item in &inbox.items {
        assert_redacted(&serde_json::to_value(item).unwrap());
    }

    let requested = list_assistance(
        &pool,
        fixture.agent,
        AssistanceListView::RequestedByMe,
        None,
        None,
        50,
    )
    .await
    .unwrap();
    assert_eq!(requested.items.len(), 1);
    for item in &requested.items {
        assert_redacted(&serde_json::to_value(item).unwrap());
    }

    let wake: Value = sqlx::query_scalar(
        "SELECT payload FROM workflow_outbox
         WHERE outbox_kind='OWNER_ASSISTANCE_WAKE' AND event_key=$1",
    )
    .bind(format!("owner-assistance:{case_id}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(wake["assistanceCaseId"], json!(case_id));
    assert_redacted(&wake);
    let outbox_payloads: Vec<Value> = sqlx::query_scalar("SELECT payload FROM workflow_outbox")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(!outbox_payloads.is_empty());
    for payload in &outbox_payloads {
        assert_redacted(payload);
    }

    let escalated = escalate(&pool, &fixture, case_id, 2).await;
    assert_eq!(escalated.workflow_state_version, 3);

    let owner_after = detail_json(&pool, fixture.owner, case_id).await;
    assert_owner_projection(&owner_after, command_id, DecisionCohort::Legacy);

    let human = list_human_required_assistance(&pool, fixture.coordinator, None, 50)
        .await
        .unwrap();
    assert_eq!(human.items.len(), 1);
    for item in &human.items {
        assert_redacted(&serde_json::to_value(item).unwrap());
    }
    let minimal = get_human_required_assistance_case(&pool, fixture.coordinator, case_id)
        .await
        .unwrap();
    let minimal = serde_json::to_value(minimal).unwrap();
    assert_redacted(&minimal);
    assert_eq!(minimal.as_object().unwrap().len(), 11);
    assert!(matches!(
        get_assistance_case(&pool, fixture.coordinator, case_id).await,
        Err(svc_workflow::domain::workflow_instance::assistance::AssistanceError::AssistanceCaseNotFoundOrNotVisible)
    ));

    let outbox_after: Vec<Value> = sqlx::query_scalar("SELECT payload FROM workflow_outbox")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(!outbox_after.is_empty());
    for payload in &outbox_after {
        assert_redacted(payload);
    }
}

async fn http_app(pool: &PgPool, mock: &common::MockJwksServer) -> axum::Router {
    let config = HttpConfig {
        admission: common::admitting_config(),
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
        execution_control: http::ExecutionControlConfig {
            max_returns_per_edge: 3,
            max_assistance_per_node: 5,
        },
        auth_v1_canary_config: AuthV1CanaryConfig {
            enabled: true,
            write_enabled: true,
            allowed_client_id: "owner-followup-http".to_string(),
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
    http::router(state, &config)
}

fn http_request(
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

async fn http_json(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn get_json(app: &axum::Router, uri: &str, token: &str) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(http_request("GET", uri, token, None, None))
        .await
        .unwrap();
    let status = response.status();
    (status, http_json(response).await)
}

async fn post_json(
    app: &axum::Router,
    uri: &str,
    token: &str,
    key: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(http_request("POST", uri, token, Some(key), Some(body)))
        .await
        .unwrap();
    let status = response.status();
    (status, http_json(response).await)
}

#[sqlx::test]
async fn http_detail_exposes_fields_only_for_current_owner_and_lists_omit(pool: PgPool) {
    let fixture = setup(&pool).await;
    let mock = common::MockJwksServer::start().await;
    let app = http_app(&pool, &mock).await;
    tokio::time::sleep(Duration::from_millis(500)).await;

    let owner_token = common::v1_token(
        fixture.owner,
        "workflow.read",
        "owner-followup-http",
        300,
        &mock.key_pair,
    );
    let agent_token = common::v1_token(
        fixture.agent,
        "workflow.execute workflow.read",
        "owner-followup-http",
        300,
        &mock.key_pair,
    );
    let coordinator_token = common::v1_token(
        fixture.coordinator,
        "workflow.read",
        "owner-followup-http",
        300,
        &mock.key_pair,
    );

    let (status, created) = post_json(
        &app,
        &format!(
            "/internal/v1/workflow-instances/{}/assistance-cases",
            fixture.instance
        ),
        &agent_token,
        "owner-followup-http-request",
        json!({
            "currentNodeVisitId": fixture.visit,
            "expectedWorkflowStateVersion": 1,
            "request": {"message": "Need help through HTTP"}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let case_id = Uuid::parse_str(created["assistanceCaseId"].as_str().unwrap()).unwrap();
    let command_id: Uuid = sqlx::query_scalar(
        "SELECT request_command_id FROM workflow_assistance_cases
         WHERE assistance_case_id=$1",
    )
    .bind(case_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let detail_uri = format!("/internal/v1/assistance-cases/{case_id}");
    let (status, owner_detail) = get_json(&app, &detail_uri, &owner_token).await;
    assert_eq!(status, StatusCode::OK);
    assert_owner_projection(&owner_detail, command_id, DecisionCohort::Legacy);

    let (status, agent_detail) = get_json(&app, &detail_uri, &agent_token).await;
    assert_eq!(status, StatusCode::OK);
    assert_redacted(&agent_detail);

    let (status, owner_inbox) =
        get_json(&app, "/internal/v1/assistance-cases/owner-inbox", &owner_token).await;
    assert_eq!(status, StatusCode::OK);
    let items = owner_inbox["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    for item in items {
        assert_redacted(item);
    }

    let (status, requested) = get_json(
        &app,
        "/internal/v1/assistance-cases/requested-by-me",
        &agent_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = requested["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    for item in items {
        assert_redacted(item);
    }

    let wake: Value = sqlx::query_scalar(
        "SELECT payload FROM workflow_outbox
         WHERE outbox_kind='OWNER_ASSISTANCE_WAKE' AND event_key=$1",
    )
    .bind(format!("owner-assistance:{case_id}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_redacted(&wake);

    let escalation_uri = format!("/internal/v1/assistance-cases/{case_id}/escalate-to-human");
    let escalation = json!({
        "expectedWorkflowStateVersion": 2,
        "escalation": {"message": "External Human review is required"}
    });
    let (denied, _) = post_json(
        &app,
        &escalation_uri,
        &owner_token,
        "read-scope-cannot-escalate",
        escalation.clone(),
    )
    .await;
    assert_eq!(denied, StatusCode::FORBIDDEN);
    let executor = common::v1_token(
        fixture.owner,
        "workflow.execute workflow.read",
        "owner-followup-http",
        300,
        &mock.key_pair,
    );
    let (status, escalated) = post_json(
        &app,
        &escalation_uri,
        &executor,
        "owner-followup-http-escalate",
        escalation,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(escalated["workflowStateVersion"], 3);

    let (status, owner_after) = get_json(&app, &detail_uri, &owner_token).await;
    assert_eq!(status, StatusCode::OK);
    assert_owner_projection(&owner_after, command_id, DecisionCohort::Legacy);

    let (status, human) = get_json(
        &app,
        "/internal/v1/assistance-cases/human-required",
        &coordinator_token,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let items = human["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    for item in items {
        assert_redacted(item);
    }

    let (status, coordinator_detail) = get_json(&app, &detail_uri, &coordinator_token).await;
    assert_eq!(status, StatusCode::OK);
    assert_redacted(&coordinator_detail);
    assert_eq!(coordinator_detail["status"], "HUMAN_REQUIRED");

    let outbox_payloads: Vec<Value> = sqlx::query_scalar("SELECT payload FROM workflow_outbox")
        .fetch_all(&pool)
        .await
        .unwrap();
    for payload in &outbox_payloads {
        assert_redacted(payload);
    }
}
