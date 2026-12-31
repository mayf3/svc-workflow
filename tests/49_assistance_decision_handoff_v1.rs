#![allow(clippy::needless_borrow)]
//! End-to-end PostgreSQL + Axum HTTP + RS256 JWKS acceptance tests for accepted
//! `SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1` (CTR-ADH-001..007 / ACC-ADH-001..007).
//!
//! Covers:
//! 1. Non-personal TECHNICAL routing blocks `escalate-to-human` (422, 0 HUMAN_REQUIRED, 0 Q).
//! 2. Verified PERSONAL_DECISION routing atomically creates Q (questionId == escalationEventId,
//!    resolutionDueAt == escalationAt + 24h) and surfaces ONLY to designated human H.
//! 3. Role isolation: agent/owner token rejected on `/decision-questions`; undesignated human
//!    rejected (403/404); human token rejected on `/resolve` (401).
//! 4. Signed confirmation proof verification: tampered digest/coords rejected (403); valid RS256
//!    proof records `200 VERIFIED`, keeps Case `HUMAN_REQUIRED`, removes answered card from
//!    discovery, replays idempotently on same requestId, and rejects opposite answer with `409`.
//! 5. Original-key readback: `200 VERIFIED` for committed key, `202 UNKNOWN` for unseen key.
//! 6. Revision supersede (`PUT <Q>`): advances `1 -> 2`, preserves rev-1 answer, keeps 24h
//!    `resolutionDueAt` byte-identical, rejects stale rev-1 submissions with `409`.
//! 7. Lawful Domain Owner resolve (`POST <Q>/answers/{reqId}/resolve`): binds `humanGateResolutionLink`,
//!    transitions human readback from `AWAITING_RESOLUTION` to `RESOLVED`.
//! 8. Designation revocation immediately invalidates human reads (403/404).

mod common;
#[allow(dead_code)]
#[path = "25_workflow_assistance/helpers.rs"]
mod fixture;
#[path = "decision_handoff/custody.rs"]
mod custody;
#[path = "m5_assistance/source.rs"]
mod source;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::{DateTime, Duration, Utc};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use svc_workflow::application::provisioning::ProvisioningConfig;
use svc_workflow::auth::{AuthV1CanaryConfig, JwksConfig};
use svc_workflow::http::{self, AppState, ExecutionControlConfig, HttpConfig};
use svc_workflow::store::postgres::decision_handoff::{
    compute_answer_digest, compute_question_draft_digest, DecisionOption, QuestionDraft,
};

fn sign_decision_human_token(
    kp: &common::RsaTestKeyPair,
    human_id: Uuid,
    scope: &str,
) -> String {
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

async fn send_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    bearer: &str,
    idem_key: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {bearer}"));
    if let Some(k) = idem_key {
        builder = builder.header("idempotency-key", k);
    }
    let req = if let Some(v) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(v.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1_048_576)
        .await
        .unwrap();
    let val = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes) }));
    (status, val)
}

async fn seed_instance_with_owner_and_visit(
    pool: &sqlx::PgPool,
) -> (Uuid, Uuid, Uuid, Uuid, Uuid) {
    let (owner_id, domain_id) = common::seed_principal_domain_with_owner(pool).await;
    let assignee_id = common::seed_domain_member(pool, domain_id, true).await;
    let (_, def_ver_id, node_id, _) = common::seed_workflow_definition(pool, domain_id).await;
    let instance_id = Uuid::new_v4();
    let ctx_id = Uuid::new_v4();
    let visit_id = Uuid::new_v4();
    let digest = svc_workflow::domain::definition::digest::compute_json_digest(&json!({})).unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO workflow_instances
            (workflow_instance_id, domain_id, definition_version_id,
             created_by_principal_id, current_context_revision_id,
             current_node_visit_id, workflow_state_version)
         VALUES ($1,$2,$3,$4,$5,$6,1)",
    )
    .bind(instance_id)
    .bind(domain_id)
    .bind(def_ver_id)
    .bind(owner_id)
    .bind(ctx_id)
    .bind(visit_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workflow_context_revisions
            (context_revision_id, workflow_instance_id, revision_number,
             previous_revision_id, payload, payload_digest, created_by_principal_id)
         VALUES ($1,$2,1,NULL,'{}'::jsonb,$3,$4)",
    )
    .bind(ctx_id)
    .bind(instance_id)
    .bind(&digest)
    .bind(owner_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO workflow_node_visits
            (node_visit_id, workflow_instance_id, node_id, visit_number, assignee_principal_id)
         VALUES ($1,$2,$3,1,$4)",
    )
    .bind(visit_id)
    .bind(instance_id)
    .bind(node_id)
    .bind(assignee_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (domain_id, owner_id, assignee_id, instance_id, visit_id)
}

/// Observe both projections before asserting, including the exact URL after a page disappears.
struct Inbox<'a> {
    app: &'a axum::Router,
    human: &'a str,
    domain: Uuid,
    case: Uuid,
    question: Uuid,
}

impl Inbox<'_> {
    async fn read(&self, phase: &str) -> (Option<i64>, Option<i64>) {
        let base = "/internal/v1/assistance-cases";
        let page_url = format!("{base}/decision-questions?domainId={}&limit=1", self.domain);
        let url = format!("{base}/{}/decision-questions/{}", self.case, self.question);
        let (status, page) = send_json(self.app, Method::GET, &page_url, self.human, None, None).await;
        assert_eq!(status, StatusCode::OK);
        let items = page["items"].as_array().unwrap();
        let listed = items.first().map(|item| {
            assert_eq!(item["questionId"], self.question.to_string());
            assert_eq!(page["nextAfterQuestionId"], item["questionId"]);
            item["sourceRevision"].as_i64().unwrap()
        });
        let (status, detail) = send_json(self.app, Method::GET, &url, self.human, None, None).await;
        let exact = match status {
            StatusCode::OK => Some(detail["sourceRevision"].as_i64().unwrap()),
            StatusCode::NOT_FOUND => {
                assert!(detail.get("prompt").is_none());
                None
            }
            _ => panic!("unexpected exact read: {status}"),
        };
        if listed.is_some() && exact.is_some() {
            for field in ["questionId", "prompt", "options", "evidenceSummary", "humanGateEscalation"] {
                assert_eq!(items[0][field], detail[field]);
            }
        }
        eprintln!("OBSERVE {}", json!({"phase":phase, "list":listed, "exact":exact}));
        (listed, exact)
    }
}

#[tokio::test]
async fn end_to_end_assistance_decision_handoff_v1_contract() {
    let pool = common::create_pool().await;
    let jwks = common::MockJwksServer::start().await;
    let app = build_app(pool.clone(), jwks.url.clone());

    let (domain_id, owner_id, assignee_id, instance_id, visit_id) =
        seed_instance_with_owner_and_visit(&pool).await;
    let human_id = Uuid::new_v4();
    let other_human_id = Uuid::new_v4();

    let owner_tok = common::v1_token(
        owner_id,
        "workflow.execute workflow.read",
        "test-owner-client",
        300,
        &jwks.key_pair,
    );
    let assignee_tok = common::v1_token(
        assignee_id,
        "workflow.execute workflow.read",
        "test-assignee-client",
        300,
        &jwks.key_pair,
    );
    let human_tok = sign_decision_human_token(
        &jwks.key_pair,
        human_id,
        "workflow.decision.answer workflow.decision.read",
    );
    let other_human_tok = sign_decision_human_token(
        &jwks.key_pair,
        other_human_id,
        "workflow.decision.answer workflow.decision.read",
    );

    // 1. Enable opt-in decision cohort & designate Human H for this domain.
    let (st, _) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/domains/{domain_id}/decision-cohort"),
        &owner_tok,
        None,
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, desig_body) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/domains/{domain_id}/decision-designations"),
        &owner_tok,
        None,
        Some(json!({ "humanPrincipalId": human_id, "active": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(desig_body["designationEpoch"], 1);

    // 2. Assignee submits an assistance case (creates OWNER_PENDING, version 1 -> 2).
    let (st, req_body) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/workflow-instances/{instance_id}/assistance-cases"),
        &assignee_tok,
        Some("req-case-1"),
        Some(json!({
            "currentNodeVisitId": visit_id,
            "expectedWorkflowStateVersion": 1,
            "request": {
                "message": "发布前需要确认是否同意对外署名"
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "request_assistance body={req_body}");
    let case_id = Uuid::parse_str(req_body["assistanceCaseId"].as_str().unwrap()).unwrap();

    // 3. ACC-ADH-007: Non-personal TECHNICAL classification MUST block escalation (zero HUMAN_REQUIRED, zero Q).
    let (st, r1_body) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-routing"),
        &owner_tok,
        Some("routing-technical"),
        Some(json!({
            "expectedWorkflowStateVersion": 2,
            "expectedDecisionRevision": 0,
            "classification": "TECHNICAL",
            "evidenceRefs": [{ "sourceType": "ci_log", "id": "job-99" }],
            "disposition": { "kind": "REPAIR", "responsiblePrincipalId": owner_id },
            "questionDraft": null
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "routing rev1={r1_body}");
    assert_eq!(r1_body["decisionRevision"], 1);

    let (st, esc_fail) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/escalate-to-human"),
        &owner_tok,
        Some("esc-tech-fail"),
        Some(json!({
            "expectedWorkflowStateVersion": 2,
            "escalation": {
                "message": "试图把技术故障甩给真人",
                "supportingPayload": {
                    "decisionRouting": { "decisionRevision": 1, "questionDraftDigest": "0".repeat(64) }
                }
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "tech escalation must fail closed: {esc_fail}");
    assert_eq!(esc_fail["error"]["code"], "decision_routing_guard_failed");

    // Verify 0 cards visible to human H after blocked technical escalation.
    let (st, q_empty) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/decision-questions?domainId={domain_id}&limit=20"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(q_empty["items"].as_array().unwrap().len(), 0);

    // 4. ACC-ADH-001/002: Owner classifies as PERSONAL_DECISION and escalates -> creates Q rev 1 atomically!
    let draft = QuestionDraft {
        prompt: "是否同意以个人名义对外发布本期质检报告？".to_string(),
        options: vec![
            DecisionOption {
                option_id: "approve_release".to_string(),
                label: "同意发布".to_string(),
                consequence: "继续执行发布并对外署名".to_string(),
            },
            DecisionOption {
                option_id: "DECLINE".to_string(),
                label: "暂不发布".to_string(),
                consequence: "保留等待并交回 Owner 处理".to_string(),
            },
        ],
        recipient_designation_ref: human_id,
    };
    let draft_digest = compute_question_draft_digest(&draft).unwrap();

    let (st, r2_body) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-routing"),
        &owner_tok,
        Some("routing-human"),
        Some(json!({
            "expectedWorkflowStateVersion": 2,
            "expectedDecisionRevision": 1,
            "classification": "PERSONAL_DECISION",
            "evidenceRefs": [{ "sourceType": "acceptance", "id": "ac-release-1" }],
            "disposition": { "kind": "PERSONAL_DECISION", "responsiblePrincipalId": human_id },
            "questionDraft": draft
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "routing rev2={r2_body}");
    assert_eq!(r2_body["decisionRevision"], 2);
    assert_eq!(r2_body["questionDraftDigest"], draft_digest);

    // A syntactically valid reference is not an independent decision witness.
    let (st, missing) = send_json(
        &app, Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/escalate-to-human"),
        &owner_tok, Some("esc-personal-missing-source"),
        Some(json!({
            "expectedWorkflowStateVersion": 2,
            "escalation": {"message": "已核验需本人新署名许可", "supportingPayload": {
                "decisionRouting":{"decisionRevision":2,"questionDraftDigest":draft_digest}
            }}
        })),
    ).await;
    assert_eq!(st,StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing["error"]["code"],"decision_routing_guard_failed");
    source::attest(&pool, case_id, "acceptance", "ac-release-1", None).await;

    let (st, esc_ok) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/escalate-to-human"),
        &owner_tok,
        Some("esc-personal-ok"),
        Some(json!({
            "expectedWorkflowStateVersion": 2,
            "escalation": {
                "message": "已核验需本人新署名许可",
                "supportingPayload": {
                    "decisionRouting": {
                        "decisionRevision": 2,
                        "questionDraftDigest": draft_digest
                    }
                }
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "personal escalation failed: {esc_ok}");
    assert_eq!(esc_ok["status"], "HUMAN_REQUIRED");

    // 5. Role isolation & discovery check:
    // 5a. Owner/Agent token MUST be rejected on /decision-questions (401 invalid_token_use).
    let (st, _) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/decision-questions?domainId={domain_id}&limit=20"),
        &owner_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // 5b. Non-designated human H2 MUST be rejected (403).
    let (st, _) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/decision-questions?domainId={domain_id}&limit=20"),
        &other_human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 5c. Bind the closed HG-005 escalation to the real case clock and command.
    let (st, q_page) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/decision-questions?domainId={domain_id}&limit=20"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "q_page={q_page}");
    let items = q_page["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    let q_item = &items[0];
    let question_id = Uuid::parse_str(q_item["questionId"].as_str().unwrap()).unwrap();
    assert_eq!(q_item["sourceRevision"], 1);
    let esc_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT escalated_at FROM workflow_assistance_cases WHERE assistance_case_id=$1",
    )
    .bind(case_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let due_at: DateTime<Utc> = DateTime::parse_from_rfc3339(
        q_item["humanGateEscalation"]["resolutionDueAt"].as_str().unwrap(),
    )
    .unwrap()
    .into();
    assert_eq!(due_at, esc_at + Duration::hours(24));
    let expected_gate = json!({
        "version": 1, "escalationEventId": question_id, "assistanceCaseId": case_id,
        "domainId": domain_id, "workflowInstanceId": instance_id, "nodeVisitId": visit_id,
        "domainOwnerPrincipalId": owner_id, "recipientHumanPrincipalId": human_id,
        "caseStatus": "HUMAN_REQUIRED", "escalationEventSequence": esc_ok["eventSequence"],
        "workflowStateVersion": esc_ok["workflowStateVersion"],
        "escalationAt": esc_at, "resolutionDueAt": due_at,
    });

    let inbox = Inbox { app: &app, human: &human_tok, domain: domain_id, case: case_id, question: question_id };
    let open = inbox.read("open").await;

    // 6. ACC-ADH-003/004: Submit answer (tampered proof rejected, valid proof VERIFIED, replay idempotent, conflict 409).
    let req_id_1 = Uuid::new_v4();
    let message_id = format!("msg-wb-1-{req_id_1}");
    let answer_text = "同意发布 🚀 质检报告";
    let digest_1 = compute_answer_digest(
        domain_id,
        instance_id,
        visit_id,
        case_id,
        question_id,
        1,
        human_id,
        "CHOOSE",
        Some("approve_release"),
        answer_text,
    )
    .unwrap();

    // 6a. Tampered digest proof -> 403
    let bad_proof = sign_confirmation_proof(
        &jwks.key_pair,
        human_id,
        domain_id,
        instance_id,
        visit_id,
        case_id,
        question_id,
        1,
        req_id_1,
        &"f".repeat(64),
        &message_id,
        "personal_workbench",
    );
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers"),
        &human_tok,
        None,
        Some(json!({
            "domainId": domain_id,
            "workflowInstanceId": instance_id,
            "nodeVisitId": visit_id,
            "sourceRevision": 1,
            "requestId": req_id_1,
            "action": "CHOOSE",
            "optionId": "approve_release",
            "answerText": answer_text,
            "sourceMessageId": message_id,
            "channel": "personal_workbench",
            "verifierAuthorityRef": bad_proof
        })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 6b. Valid signed proof -> 200 VERIFIED
    let good_proof = sign_confirmation_proof(
        &jwks.key_pair,
        human_id,
        domain_id,
        instance_id,
        visit_id,
        case_id,
        question_id,
        1,
        req_id_1,
        &digest_1,
        &message_id,
        "personal_workbench",
    );
    let ans_payload = json!({
        "domainId": domain_id,
        "workflowInstanceId": instance_id,
        "nodeVisitId": visit_id,
        "sourceRevision": 1,
        "requestId": req_id_1,
        "action": "CHOOSE",
        "optionId": "approve_release",
        "answerText": answer_text,
        "sourceMessageId": message_id,
        "channel": "personal_workbench",
        "verifierAuthorityRef": good_proof
    });
    let (st, ans_ok) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers"),
        &human_tok,
        None,
        Some(ans_payload.clone()),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "submit answer failed: {ans_ok}");
    assert_eq!(ans_ok["status"], "VERIFIED");
    let receipt_id =
        Uuid::parse_str(ans_ok["verifiedHumanAnswer"]["verificationReceiptId"].as_str().unwrap())
            .unwrap();
    let (received, verified, jti): (DateTime<Utc>, DateTime<Utc>, String) = sqlx::query_as(
        "SELECT r.created_at, a.verified_at, a.verifier_authority_jti
         FROM workflow_decision_answers a JOIN workflow_decision_answer_requests r
           ON r.question_id=a.question_id AND r.request_id=a.winning_request_id
         WHERE a.verification_receipt_id=$1 AND r.request_id=$2",
    )
    .bind(receipt_id)
    .bind(req_id_1)
    .fetch_one(&pool)
    .await
    .unwrap();
    use sha2::{Digest, Sha256};
    let expected_answer = json!({
        "version": 1, "verificationReceiptId": receipt_id, "escalationEventId": question_id,
        "assistanceCaseId": case_id, "domainId": domain_id, "workflowInstanceId": instance_id,
        "nodeVisitId": visit_id, "humanPrincipalId": human_id, "sourceMessageId": message_id,
        "channel": "personal_workbench", "receivedAt": received, "verifiedAt": verified,
        "verifierAuthorityRef": format!("sha256:{:x}", Sha256::digest(jti.as_bytes())),
        "verificationResult": "VERIFIED",
    });

    let answered = inbox.read("verified_pending_resolution").await;

    // 6c. Idempotent replay with same requestId returns exact same receiptId.
    let (st, replay_ok) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers"),
        &human_tok,
        None,
        Some(ans_payload),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        replay_ok["verifiedHumanAnswer"]["verificationReceiptId"],
        receipt_id.to_string()
    );

    // 6d. Opposite DECLINE via different requestId on same revision -> 409 CONFLICT!
    let req_id_2 = Uuid::new_v4();
    let digest_decline = compute_answer_digest(
        domain_id,
        instance_id,
        visit_id,
        case_id,
        question_id,
        1,
        human_id,
        "DECLINE",
        None,
        "改主意拒绝",
    )
    .unwrap();
    let decline_proof = sign_confirmation_proof(
        &jwks.key_pair,
        human_id,
        domain_id,
        instance_id,
        visit_id,
        case_id,
        question_id,
        1,
        req_id_2,
        &digest_decline,
        "msg-wb-2",
        "personal_workbench",
    );
    let (st, conflict_body) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers"),
        &human_tok,
        None,
        Some(json!({
            "domainId": domain_id,
            "workflowInstanceId": instance_id,
            "nodeVisitId": visit_id,
            "sourceRevision": 1,
            "requestId": req_id_2,
            "action": "DECLINE",
            "optionId": null,
            "answerText": "改主意拒绝",
            "sourceMessageId": "msg-wb-2",
            "channel": "personal_workbench",
            "verifierAuthorityRef": decline_proof
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "opposite answer must conflict: {conflict_body}");

    // 6e. Original-key readback: committed -> 200 VERIFIED; unseen -> 202 UNKNOWN.
    let (st, rb_ok) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers/{req_id_1}"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(rb_ok["status"], "VERIFIED");
    assert_eq!(ans_ok, replay_ok);
    assert_eq!(ans_ok, rb_ok);

    let unseen = Uuid::new_v4();
    let (st, rb_unk) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers/{unseen}"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED);
    assert_eq!(rb_unk["status"], "UNKNOWN");

    // 7. CTR-ADH-005: Human cannot resolve (401); before Owner resolve -> AWAITING_RESOLUTION; after -> RESOLVED!
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers/{req_id_1}/resolve"),
        &human_tok,
        Some("human-cannot-resolve"),
        Some(json!({
            "expectedWorkflowStateVersion": 3,
            "verificationReceiptId": receipt_id,
            "resolution": { "message": "human attempt" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let (st, res_before) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers/{req_id_1}/resolution"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(res_before["status"], "AWAITING_RESOLUTION");

    let resolve_url = format!(
        "/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers/{req_id_1}/resolve"
    );
    let resolve = || send_json(
        &app,
        Method::POST,
        &resolve_url,
        &owner_tok,
        Some("owner-resolve-linked-1"),
        Some(json!({
            "expectedWorkflowStateVersion": 3,
            "verificationReceiptId": receipt_id,
            "resolution": { "message": "已依本人授权解案并继续发布" }
        })),
    );
    // Answering alone does not reopen the visit or release the human gate.
    let prior:(String,bool,i32,i64)=sqlx::query_as(
        "SELECT role,next_trigger_at IS NULL,recovery_remaining,assistance_used
         FROM workflow_custody WHERE workflow_instance_id=$1 AND assistance_case_id=$2")
        .bind(instance_id).bind(case_id).fetch_one(&pool).await.unwrap();
    assert_eq!(prior,("HU".into(),true,2,1));
    let (st, res_owner) = resolve().await;
    assert_eq!(resolve().await, (StatusCode::OK, res_owner.clone()));
    assert_eq!(st, StatusCode::OK, "owner resolve failed: {res_owner}");
    assert_eq!(res_owner["status"], "RESOLVED");
    let restored:(i32,i64)=sqlx::query_as(
        "SELECT recovery_remaining,assistance_used FROM workflow_custody
           WHERE workflow_instance_id=$1 AND node_visit_id=$2 AND assistance_case_id IS NULL")
        .bind(instance_id).bind(visit_id).fetch_one(&pool).await.unwrap();
    assert_eq!(restored,(1,0));
    assert_eq!(
        res_owner["humanGateResolutionLink"]["verificationReceiptId"],
        receipt_id.to_string()
    );

    let (st, res_after) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers/{req_id_1}/resolution"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(res_after["status"], "RESOLVED");
    assert_eq!(
        res_after["humanGateResolutionLink"]["verificationReceiptId"],
        receipt_id.to_string()
    );

    let (event_id, command_id, sequence, version): (Uuid, Uuid, i32, i32) = sqlx::query_as(
        "SELECT e.event_id, e.command_id, e.event_sequence, e.new_workflow_state_version
         FROM workflow_events e JOIN workflow_assistance_cases c
           ON c.resolution_command_id=e.command_id
         WHERE c.assistance_case_id=$1 AND e.event_type='ASSISTANCE_RESOLVED'",
    )
    .bind(case_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let expected_link = json!({
        "version": 1, "verificationReceiptId": receipt_id, "escalationEventId": question_id,
        "assistanceCaseId": case_id, "domainId": domain_id, "workflowInstanceId": instance_id,
        "nodeVisitId": visit_id, "resolutionEventId": event_id, "resolutionCommandId": command_id,
        "resolverPrincipalId": owner_id, "resolutionEventSequence": sequence,
        "workflowStateVersion": version,
    });
    // Only report which projections drifted, never print the verifier proof on failure.
    let matches = [
        q_item["humanGateEscalation"] == expected_gate,
        ans_ok["verifiedHumanAnswer"] == expected_answer,
        res_owner["humanGateResolutionLink"] == expected_link,
        res_after == json!({"status":"RESOLVED","humanGateResolutionLink":expected_link}),
    ];
    assert_eq!(
        matches, [true; 4],
        "HG-005 escalation, winner, resolve, readback"
    );
    let resolved = inbox.read("resolved").await;
    assert_eq!([open, answered, resolved], [(Some(1), Some(1)), (None, None), (None, None)]);

    // Fault injection after the genuine commit. A link pointing at the
    // escalation Event must fail both read paths, including receipt replay.
    sqlx::query(
        "UPDATE workflow_decision_resolution_links SET resolve_event_id = question_id
         WHERE question_id = $1 AND verification_receipt_id = $2",
    )
    .bind(question_id)
    .bind(receipt_id)
    .execute(&pool)
    .await
    .unwrap();
    let (st, broken) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers/{req_id_1}/resolution"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert!(broken.get("humanGateResolutionLink").is_none());
    assert_eq!(resolve().await.0, StatusCode::SERVICE_UNAVAILABLE);

    // 8. Revoking human designation immediately invalidates reads (403/404).
    let (st, _) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/domains/{domain_id}/decision-designations"),
        &owner_tok,
        None,
        Some(json!({ "humanPrincipalId": human_id, "active": false })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/decision-questions?domainId={domain_id}&limit=20"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn question_revision_supersede_preserves_prior_answer_and_24h_deadline() {
    let pool = common::create_pool().await;
    let jwks = common::MockJwksServer::start().await;
    let app = build_app(pool.clone(), jwks.url.clone());

    let (domain_id, owner_id, assignee_id, instance_id, visit_id) =
        seed_instance_with_owner_and_visit(&pool).await;
    let human_id = Uuid::new_v4();

    let owner_tok = common::v1_token(
        owner_id,
        "workflow.execute workflow.read",
        "test-owner-client",
        300,
        &jwks.key_pair,
    );
    let assignee_tok = common::v1_token(
        assignee_id,
        "workflow.execute workflow.read",
        "test-assignee-client",
        300,
        &jwks.key_pair,
    );
    let human_tok = sign_decision_human_token(
        &jwks.key_pair,
        human_id,
        "workflow.decision.answer workflow.decision.read",
    );

    // Enable cohort + designate H + create case + route PERSONAL_DECISION + escalate.
    let (st, _) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/domains/{domain_id}/decision-cohort"),
        &owner_tok,
        None,
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/domains/{domain_id}/decision-designations"),
        &owner_tok,
        None,
        Some(json!({ "humanPrincipalId": human_id, "active": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, req_body) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/workflow-instances/{instance_id}/assistance-cases"),
        &assignee_tok,
        Some("req-case-rev"),
        Some(json!({
            "currentNodeVisitId": visit_id,
            "expectedWorkflowStateVersion": 1,
            "request": { "message": "确认版本选择" }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let case_id = Uuid::parse_str(req_body["assistanceCaseId"].as_str().unwrap()).unwrap();

    let draft_v1 = QuestionDraft {
        prompt: "版本 1：选 A 还是 B？".to_string(),
        options: vec![
            DecisionOption {
                option_id: "opt_a".to_string(),
                label: "方案 A".to_string(),
                consequence: "采用方案 A".to_string(),
            },
            DecisionOption {
                option_id: "opt_b".to_string(),
                label: "方案 B".to_string(),
                consequence: "采用方案 B".to_string(),
            },
        ],
        recipient_designation_ref: human_id,
    };
    let digest_v1 = compute_question_draft_digest(&draft_v1).unwrap();
    let (st, _) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-routing"),
        &owner_tok,
        Some("routing-renewal"),
        Some(json!({
            "expectedWorkflowStateVersion": 2,
            "expectedDecisionRevision": 0,
            "classification": "PERSONAL_DECISION",
            "evidenceRefs": [{ "sourceType": "spec", "id": "v1" }],
            "disposition": { "kind": "PERSONAL_DECISION", "responsiblePrincipalId": human_id },
            "questionDraft": draft_v1
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    source::attest(&pool, case_id, "spec", "v1", None).await;
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/escalate-to-human"),
        &owner_tok,
        Some("esc-rev-ok"),
        Some(json!({
            "expectedWorkflowStateVersion": 2,
            "escalation": {
                "message": "升级至真人选方案",
                "supportingPayload": {
                    "decisionRouting": { "decisionRevision": 1, "questionDraftDigest": digest_v1 }
                }
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Fetch rev 1 question & record original resolutionDueAt.
    let (st, q_page) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/decision-questions?domainId={domain_id}&limit=10"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let q1 = &q_page["items"][0];
    let question_id = Uuid::parse_str(q1["questionId"].as_str().unwrap()).unwrap();
    let due_v1 = q1["humanGateEscalation"]["resolutionDueAt"].as_str().unwrap().to_string();

    // Human answers rev 1 with opt_a.
    let req_v1 = Uuid::new_v4();
    let message_v1 = format!("msg-rev-1-{req_v1}");
    let ans_digest_v1 = compute_answer_digest(
        domain_id, instance_id, visit_id, case_id, question_id, 1, human_id,
        "CHOOSE", Some("opt_a"), "先选 A",
    ).unwrap();
    let proof_v1 = sign_confirmation_proof(
        &jwks.key_pair, human_id, domain_id, instance_id, visit_id, case_id,
        question_id, 1, req_v1, &ans_digest_v1, &message_v1, "personal_workbench",
    );
    let (st, a1) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers"),
        &human_tok,
        None,
        Some(json!({
            "domainId": domain_id,
            "workflowInstanceId": instance_id,
            "nodeVisitId": visit_id,
            "sourceRevision": 1,
            "requestId": req_v1,
            "action": "CHOOSE",
            "optionId": "opt_a",
            "answerText": "先选 A",
            "sourceMessageId": message_v1,
            "channel": "personal_workbench",
            "verifierAuthorityRef": proof_v1
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "v1 answer failed: {a1}");

    let inbox = Inbox { app: &app, human: &human_tok, domain: domain_id, case: case_id, question: question_id };
    let first = inbox.read("answered_v1").await;

    // Owner supersedes Q from rev 1 -> rev 2 (adds opt_c). Original 24h resolutionDueAt MUST NOT reset!
    let second = json!({
        "prompt": "版本 2：新增方案 C，请重选",
        "options": [
            { "optionId": "opt_a", "label": "方案 A", "consequence": "采用方案 A" },
            { "optionId": "opt_c", "label": "方案 C", "consequence": "采用方案 C" }
        ],
        "recipientDesignationRef": human_id
    });
    let second_draft: QuestionDraft = serde_json::from_value(second.clone()).unwrap();
    let digest = compute_question_draft_digest(&second_draft).unwrap();
    source::attest_revision(&pool, case_id, "v2", &digest).await;
    let mut revision = second;
    revision["expectedWorkflowStateVersion"] = json!(3);
    revision["expectedSourceRevision"] = json!(1);
    revision["evidenceSummary"] = json!([{"sourceType":"spec","id":"v2"}]);
    let (st, q2) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}"),
        &owner_tok,
        Some("new-decision-basis"),
        Some(revision.clone()),
    ).await;
    assert_eq!(st, StatusCode::OK, "supersede failed: {q2}");
    assert_eq!(q2["sourceRevision"], 2);
    assert_eq!(q2["humanGateEscalation"], q1["humanGateEscalation"]);
    assert_eq!(q2["humanGateEscalation"]["resolutionDueAt"].as_str().unwrap(), due_v1);

    let renewed = inbox.read("renewed_v2").await;
    let revision_url = format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}");
    let (retry_status, retry_body) = send_json(&app, Method::PUT, &revision_url, &owner_tok,
        Some("new-decision-basis"), Some(revision.clone())).await;
    let mut canonical = revision.clone();
    canonical["classification"] = json!("PERSONAL_DECISION");
    canonical["evidenceRefs"] = canonical.as_object_mut().unwrap().remove("evidenceSummary").unwrap();
    let (canonical_status, canonical_body) = send_json(&app, Method::PUT, &revision_url, &owner_tok,
        Some("new-decision-basis"), Some(canonical.clone())).await;
    canonical["classification"] = json!("TECHNICAL");
    let (other_class, _) = send_json(&app, Method::PUT, &revision_url, &owner_tok,
        Some("new-decision-basis"), Some(canonical)).await;
    eprintln!("OBSERVE {}",json!({"phase":"renewal_key","retry":retry_status.as_u16(),
        "same":retry_body == q2,"wire":canonical_status.as_u16(),"other_class":other_class.as_u16()}));

    // Rev 1 answer readback is still preserved!
    let (st, rb_v1) = send_json(
        &app,
        Method::GET,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers/{req_v1}"),
        &human_tok,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(rb_v1["status"], "VERIFIED");
    assert_eq!(rb_v1["sourceRevision"], 1);

    // A revision can change without moving the workflow CAS. A retained v1
    // receipt must remain readable without becoming a basis for resolving v2.
    let stale_resolve = format!(
        "/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers/{req_v1}/resolve"
    );
    let (status, _) = send_json(
        &app,
        Method::POST,
        &stale_resolve,
        &owner_tok,
        Some("historical-receipt-on-new-question"),
        Some(json!({
            "expectedWorkflowStateVersion": 3,
            "verificationReceiptId": rb_v1["verifiedHumanAnswer"]["verificationReceiptId"],
            "resolution": { "message": "Historical response" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let unchanged: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM workflow_assistance_cases c
           JOIN workflow_instances w USING (workflow_instance_id)
           WHERE c.assistance_case_id=$1 AND c.status='HUMAN_REQUIRED'
             AND w.workflow_state_version=3)
         AND NOT EXISTS (SELECT FROM workflow_decision_resolution_links WHERE question_id=$2)
         AND NOT EXISTS (SELECT FROM workflow_command_receipts
                         WHERE principal_id=$3 AND idempotency_key='historical-receipt-on-new-question')",
    )
    .bind(case_id)
    .bind(question_id)
    .bind(owner_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(unchanged);

    // Submitting a NEW answer against stale rev 1 MUST fail (409)!
    let stale_req = Uuid::new_v4();
    let stale_digest = compute_answer_digest(
        domain_id, instance_id, visit_id, case_id, question_id, 1, human_id,
        "CHOOSE", Some("opt_b"), "迟到的 v1 答复",
    ).unwrap();
    let stale_proof = sign_confirmation_proof(
        &jwks.key_pair, human_id, domain_id, instance_id, visit_id, case_id,
        question_id, 1, stale_req, &stale_digest, "msg-stale", "personal_workbench",
    );
    let (st, _) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers"),
        &human_tok,
        None,
        Some(json!({
            "domainId": domain_id,
            "workflowInstanceId": instance_id,
            "nodeVisitId": visit_id,
            "sourceRevision": 1,
            "requestId": stale_req,
            "action": "CHOOSE",
            "optionId": "opt_b",
            "answerText": "迟到的 v1 答复",
            "sourceMessageId": "msg-stale",
            "channel": "personal_workbench",
            "verifierAuthorityRef": stale_proof
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Submitting a fresh answer on rev 2 with opt_c succeeds!
    let req_v2 = Uuid::new_v4();
    let message_v2 = format!("msg-rev-2-{req_v2}");
    let ans_digest_v2 = compute_answer_digest(
        domain_id, instance_id, visit_id, case_id, question_id, 2, human_id,
        "CHOOSE", Some("opt_c"), "改选方案 C",
    ).unwrap();
    let proof_v2 = sign_confirmation_proof(
        &jwks.key_pair, human_id, domain_id, instance_id, visit_id, case_id,
        question_id, 2, req_v2, &ans_digest_v2, &message_v2, "personal_workbench",
    );
    let (st, a2) = send_json(
        &app,
        Method::POST,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}/answers"),
        &human_tok,
        None,
        Some(json!({
            "domainId": domain_id,
            "workflowInstanceId": instance_id,
            "nodeVisitId": visit_id,
            "sourceRevision": 2,
            "requestId": req_v2,
            "action": "CHOOSE",
            "optionId": "opt_c",
            "answerText": "改选方案 C",
            "sourceMessageId": message_v2,
            "channel": "personal_workbench",
            "verifierAuthorityRef": proof_v2
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "v2 answer failed: {a2}");
    assert_eq!(a2["sourceRevision"], 2);
    let last = inbox.read("answered_v2").await;
    // An adviser may keep rewording the same request. It cannot reopen an
    // answered decision without a new basis and a fresh revision.
    let (repeat, _) = send_json(
        &app,
        Method::PUT,
        &format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}"),
        &owner_tok,
        Some("repeat-without-new-basis"),
        Some(json!({
            "expectedWorkflowStateVersion": 3,
            "expectedSourceRevision": 2,
            "prompt": "请再次确认同一选择",
            "options": q2["options"],
            "evidenceSummary":q2["evidenceSummary"],
            "recipientDesignationRef":human_id
        })),
    ).await;
    let repeated = inbox.read("reword_only").await;
    revision["expectedSourceRevision"] = json!(2);
    let url = format!("/internal/v1/assistance-cases/{case_id}/decision-questions/{question_id}");
    let (reuse, _) = send_json(&app, Method::PUT, &url, &owner_tok, Some("recycle-basis"), Some(revision.clone())).await;
    revision["evidenceSummary"] = json!({"updated":true});
    let (unsupported, _) = send_json(&app, Method::PUT, &url, &owner_tok, Some("cosmetic-change"), Some(revision.clone())).await;
    revision["evidenceSummary"] = json!([{"sourceType":"spec","id":"not-issued"}]);
    let (missing, _) = send_json(&app, Method::PUT, &url, &owner_tok, Some("no-record"), Some(revision)).await;
    eprintln!("OBSERVE {}",json!({"phase":"fresh_basis","reuse":reuse.as_u16(),
        "unsupported":unsupported.as_u16(),"missing":missing.as_u16()}));
    let (version, due, answers): (i32, DateTime<Utc>, i64) = sqlx::query_as(
        "SELECT current_revision, resolution_due_at,
         (SELECT count(*) FROM workflow_decision_answers a WHERE a.question_id=q.question_id)
         FROM workflow_decision_questions q WHERE question_id=$1")
        .bind(question_id).fetch_one(&pool).await.unwrap();
    let same_deadline = due == DateTime::parse_from_rfc3339(&due_v1).unwrap();
    eprintln!("OBSERVE {}",json!({"phase":"unchanged_basis","status":repeat.as_u16(),
        "revision":version,"answers":answers,"same_deadline":same_deadline}));
    assert_eq!([first, renewed, last], [(None, None), (Some(2), Some(2)), (None, None)]);
    assert_eq!(repeat, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!([reuse,unsupported,missing],[StatusCode::UNPROCESSABLE_ENTITY;3]);
    assert_eq!(repeated, (None,None));
    assert_eq!((version,answers,same_deadline),(2,2,true));
    assert_eq!((retry_status, canonical_status), (StatusCode::OK,StatusCode::OK));
    assert_eq!(retry_body, q2);
    assert_eq!(canonical_body, q2);
    assert_eq!(other_class, StatusCode::UNPROCESSABLE_ENTITY);
    let (hidden, _) = send_json(&app, Method::PUT, &revision_url, &owner_tok,
        Some("new-decision-basis"), Some({
            let mut data = json!({"expectedWorkflowStateVersion":3,"expectedSourceRevision":1,
                "prompt":q2["prompt"],"options":q2["options"],"recipientDesignationRef":human_id});
            data["evidenceSummary"] = q2["evidenceSummary"].clone();
            data
        })).await;
    assert_eq!(hidden, StatusCode::CONFLICT);
}
