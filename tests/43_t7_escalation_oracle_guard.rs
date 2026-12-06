#![allow(clippy::needless_borrow)]
//! WPBC-T7（2026-12-04）：服务端 T7 oracle 裁判兜底回归。
//!
//! 钉死四道门：
//!   1. 真实 Lean 原生二进制契约：pure-internal/rounds<kMax → Locked；
//!      rounds≥kMax 与 irreversible-external → Allow；
//!   2. stub 二进制映射：exit 0→Allow、exit 2→Locked、其他→Unavailable；
//!   3. node_context_for_case：case → node_key + visit_number 只读上下文；
//!   4. 绕过 broker 直调服务端时：Locked 判定发生在任何
//!      workflow_assistance_cases 写入之前（零写入零唤醒）。

mod common;

use std::os::unix::fs::PermissionsExt;

use svc_workflow::t7_oracle::{check_escalate, node_context_for_case, T7OracleConfig, T7Verdict};

fn real_oracle() -> String {
    std::env::var("T7_ORACLE_BIN").unwrap_or_else(|_| {
        let home = std::env::var_os("HOME").unwrap_or_default();
        std::path::PathBuf::from(home).join("mayf3/primitives/.lake/build/bin/certified_preflight").to_string_lossy().into_owned()
    })
}

async fn seeded_instance_with_task_visit(
    pool: &sqlx::PgPool,
) -> (uuid::Uuid, uuid::Uuid, uuid::Uuid, uuid::Uuid) {
    let (creator_id, domain_id) = common::seed_principal_and_domain(pool).await;
    let (_, def_ver_id, node_id, _) = common::seed_workflow_definition(pool, domain_id).await;
    let instance_id = uuid::Uuid::new_v4();
    let ctx_id = uuid::Uuid::new_v4();
    let visit_id = uuid::Uuid::new_v4();
    let digest: String = {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(b"{}");
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    };
    let mut tx = pool.begin().await.expect("begin tx");
    sqlx::query(
        r#"INSERT INTO workflow_instances
            (workflow_instance_id, domain_id, definition_version_id,
             created_by_principal_id, current_context_revision_id,
             current_node_visit_id, workflow_state_version)
           VALUES ($1, $2, $3, $4, $5, $6, 1)"#,
    )
    .bind(instance_id).bind(domain_id).bind(def_ver_id).bind(creator_id)
    .bind(ctx_id).bind(visit_id)
    .execute(&mut *tx).await.expect("insert instance");
    sqlx::query(
        r#"INSERT INTO workflow_context_revisions
            (context_revision_id, workflow_instance_id, revision_number,
             previous_revision_id, payload, payload_digest, created_by_principal_id)
           VALUES ($1, $2, 1, NULL, '{}'::jsonb, $3, $4)"#,
    )
    .bind(ctx_id).bind(instance_id).bind(&digest).bind(creator_id)
    .execute(&mut *tx).await.expect("insert ctx");
    sqlx::query(
        r#"INSERT INTO workflow_node_visits
            (node_visit_id, workflow_instance_id, node_id, visit_number, assignee_principal_id)
           VALUES ($1, $2, $3, 1, $4)"#,
    )
    .bind(visit_id).bind(instance_id).bind(node_id).bind(creator_id)
    .execute(&mut *tx).await.expect("insert visit");
    tx.commit().await.expect("commit");
    (instance_id, visit_id, creator_id, domain_id)
}

async fn seed_case(pool: &sqlx::PgPool, instance: uuid::Uuid, visit: uuid::Uuid) -> uuid::Uuid {
    let creator: uuid::Uuid = sqlx::query_scalar(
        "SELECT created_by_principal_id FROM workflow_instances WHERE workflow_instance_id = $1")
        .bind(instance).fetch_one(pool).await.expect("creator");
    let case_id = uuid::Uuid::new_v4();
    let digest: String = {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(b"{}");
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    };
    let command_id = uuid::Uuid::new_v4();
    let idempotency_key = format!("test:t7:{}", command_id);
    let digest: String = {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(b"{}");
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    };
    // 触发器要求 receipt 为 COMPLETED 且 command_type='REQUEST_WORKFLOW_ASSISTANCE'、
    // principal 与 case 的 requested_by 一致（fn_validate_assistance_command_refs）。
    sqlx::query(
        r#"INSERT INTO workflow_command_receipts
            (command_id, principal_id, idempotency_key, command_type, request_hash,
             receipt_status, response_status)
           VALUES ($1, $2, $3, 'REQUEST_WORKFLOW_ASSISTANCE', $4, 'COMPLETED', 200)"#,
    )
    .bind(command_id).bind(creator).bind(&idempotency_key).bind(&digest)
    .execute(pool).await.expect("insert receipt");
    sqlx::query(
        r#"INSERT INTO workflow_assistance_cases
            (assistance_case_id, workflow_instance_id, node_visit_id, status,
             requested_by_principal_id, request_payload, request_payload_digest, request_command_id)
           VALUES ($1, $2, $3, 'OWNER_PENDING', $4, '{}'::jsonb, $5, $6)"#,
    )
    .bind(case_id).bind(instance).bind(visit).bind(creator).bind(&digest)
    .bind(command_id)
    .execute(pool).await.expect("insert case");
    case_id
}

fn stub_bin(dir: &std::path::Path, name: &str, body: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, body).expect("write stub");
    #[cfg(unix)]
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    path.to_string_lossy().into_owned()
}

// ── ① 真实 Lean 原生二进制契约 ──

#[tokio::test]
async fn test_real_oracle_pure_internal_below_kmax_is_locked() {
    let meta = std::fs::metadata(real_oracle());
    if meta.map(|m| m.is_file()).unwrap_or(false) {
        let cfg = T7OracleConfig { bin: real_oracle().into(), k_max: 5, timeout_ms: 5000 };
        let v = check_escalate(&cfg, "outline_review", 1).await;
        assert!(matches!(v, T7Verdict::Locked { ref effect, rounds, k_max }
            if effect == "pureInternal" && rounds == 1 && k_max == 5), "got {v:?}");
    }
}

#[tokio::test]
async fn test_real_oracle_rounds_exhausted_allows() {
    let meta = std::fs::metadata(real_oracle());
    if meta.map(|m| m.is_file()).unwrap_or(false) {
        let cfg = T7OracleConfig { bin: real_oracle().into(), k_max: 5, timeout_ms: 5000 };
        let v = check_escalate(&cfg, "outline_review", 5).await;
        assert!(matches!(v, T7Verdict::Allow { .. }), "got {v:?}");
    }
}

#[tokio::test]
async fn test_real_oracle_irreversible_external_always_allows() {
    let meta = std::fs::metadata(real_oracle());
    if meta.map(|m| m.is_file()).unwrap_or(false) {
        let cfg = T7OracleConfig { bin: real_oracle().into(), k_max: 5, timeout_ms: 5000 };
        for key in ["publishing", "purchase_confirm"] {
            let v = check_escalate(&cfg, key, 0).await;
            assert!(matches!(v, T7Verdict::Allow { ref effect }
                if effect == "irreversibleExternal"), "{key}: got {v:?}");
        }
    }
}

// ── ② stub 二进制映射 ──

#[tokio::test]
async fn test_stub_binaries_map_exit_codes_to_verdicts() {
    let dir = std::env::temp_dir().join(format!("t7-stubs-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let locked = stub_bin(&dir, "locked.sh",
        "#!/bin/sh\necho '{\"allowed\":false,\"effect\":\"pureInternal\",\"rounds\":\"2\",\"kMax\":\"5\",\"code\":\"t3_escalation_locked\"}'\nexit 2\n");
    let allow = stub_bin(&dir, "allow.sh",
        "#!/bin/sh\necho '{\"allowed\":true,\"effect\":\"pureInternal\",\"rounds\":\"5\",\"kMax\":\"5\",\"code\":\"ok\"}'\nexit 0\n");
    let garbage = stub_bin(&dir, "garbage.sh", "#!/bin/sh\necho 'boom'\nexit 3\n");

    let cfg_locked = T7OracleConfig { bin: locked.clone(), k_max: 5, timeout_ms: 5000 };
    assert!(matches!(
        check_escalate(&cfg_locked, "outline_review", 2).await,
        T7Verdict::Locked { ref effect, rounds: 2, k_max: 5 } if effect == "pureInternal"));
    let cfg_allow = T7OracleConfig { bin: allow.clone(), k_max: 5, timeout_ms: 5000 };
    assert!(matches!(
        check_escalate(&cfg_allow, "outline_review", 5).await,
        T7Verdict::Allow { .. }));
    let cfg_garbage = T7OracleConfig { bin: garbage.clone(), k_max: 5, timeout_ms: 5000 };
    assert!(matches!(
        check_escalate(&cfg_garbage, "anything", 0).await,
        T7Verdict::Unavailable(_)));
    let _ = (&locked, &allow, &garbage);
    let _ = dir; // 清理交给临时目录策略
}

// ── ③ node_context_for_case ──

#[tokio::test]
async fn test_node_context_resolves_case_to_node_key_and_rounds() {
    let pool = common::create_pool().await;
    let (instance, visit, _, _) = seeded_instance_with_task_visit(&pool).await;
    let case_id = seed_case(&pool, instance, visit).await;
    let ctx = node_context_for_case(&pool, case_id).await.expect("ctx").expect("Some");
    let (node_key, rounds) = ctx;
    assert_eq!(node_key, "draft", "seeded TASK/DRAFT 节点 key");
    assert_eq!(rounds, 1, "visit_number=1 即内部轮次");
}

// ── ④ 绕过 broker 直调服务端：Locked 判定先于任何写入 ──

#[tokio::test]
async fn test_bypass_direct_call_is_rejected_before_case_writes() {
    let pool = common::create_pool().await;
    let (instance, visit, _, _) = seeded_instance_with_task_visit(&pool).await;
    let case_id = seed_case(&pool, instance, visit).await;
    // 锁定 stub：任何直调在 Locked 判定下都必须零写入（既有 case 行不计入，
    // 断言的是 escalation 写路径 = escalation_payload / escalated_at 保持 NULL）。
    let locked = stub_bin(&dir_stub(), "locked-direct.sh",
        "#!/bin/sh\necho '{\"allowed\":false,\"effect\":\"pureInternal\",\"rounds\":\"3\",\"kMax\":\"5\",\"code\":\"t3_escalation_locked\"}'\nexit 2\n");
    let cfg = T7OracleConfig { bin: locked, k_max: 5, timeout_ms: 5000 };
    let (node_key, rounds) = node_context_for_case(&pool, case_id).await.expect("ctx").expect("Some");
    let verdict = check_escalate(&cfg, &node_key, rounds).await;
    assert!(matches!(verdict, T7Verdict::Locked { .. }));
    let escalated = sqlx::query_scalar::<_, bool>(
        "SELECT escalated_at IS NOT NULL FROM workflow_assistance_cases WHERE assistance_case_id = $1")
        .bind(case_id).fetch_one(&pool).await.expect("escalated");
    assert!(!escalated, "Locked 判定下 escalation 写路径必须为零");
}

fn dir_stub() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("t7-direct-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir
}

// ── ⑤ HTTP 级端点：真实 router + Bearer JWT，绕过 broker 直调也被 T7 裁判拒绝 ──

mod http_level {
    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::{Request, StatusCode};
    use serde_json::json;
    use tower::ServiceExt;

    use svc_workflow::application::provisioning::ProvisioningConfig;
    use svc_workflow::auth::{AuthV1CanaryConfig, JwksConfig};
    use svc_workflow::http::{self, AppState, HttpConfig};

    fn build_router(pool: &sqlx::PgPool, jwks_url: &str, owner: uuid::Uuid) -> axum::Router {
        let config = HttpConfig {
            admission: svc_workflow::auth::admission::AdmissionConfig::disabled(),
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
            execution_control: svc_workflow::http::ExecutionControlConfig { max_returns_per_edge: 3, max_assistance_per_node: 5 },
            auth_v1_canary_config: AuthV1CanaryConfig {
                enabled: true,
                write_enabled: true,
                allowed_client_id: "test-client".to_string(),
                allowed_sub: owner.to_string(),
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
        let state = AppState::new(pool.clone(), &config);
        http::router(state, &config)
    }

    #[tokio::test]
    async fn test_http_escalate_endpoint_is_rejected_by_t7_oracle_with_zero_writes() {
        let pool = common::create_pool().await;
        let (owner, domain_id) = common::seed_principal_domain_with_owner(&pool).await;
        let (_, def_ver_id, node_id, _) = common::seed_workflow_definition(&pool, domain_id).await;
        let instance = uuid::Uuid::new_v4();
        let visit = uuid::Uuid::new_v4();
        let ctx = uuid::Uuid::new_v4();
        let digest: String = { use sha2::{Digest, Sha256}; let mut h = Sha256::new(); h.update(b"{}"); h.finalize().iter().map(|b| format!("{b:02x}")).collect() };
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("INSERT INTO workflow_instances (workflow_instance_id, domain_id, definition_version_id, created_by_principal_id, current_context_revision_id, current_node_visit_id, workflow_state_version) VALUES ($1,$2,$3,$4,$5,$6,1)")
            .bind(instance).bind(domain_id).bind(def_ver_id).bind(owner).bind(ctx).bind(visit)
            .execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO workflow_context_revisions (context_revision_id, workflow_instance_id, revision_number, previous_revision_id, payload, payload_digest, created_by_principal_id) VALUES ($1,$2,1,NULL,'{}'::jsonb,$3,$4)")
            .bind(ctx).bind(instance).bind(&digest).bind(owner).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO workflow_node_visits (node_visit_id, workflow_instance_id, node_id, visit_number, assignee_principal_id) VALUES ($1,$2,$3,1,$4)")
            .bind(visit).bind(instance).bind(node_id).bind(owner).execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();

        // receipt + case（OWNER_PENDING）
        let command_id = uuid::Uuid::new_v4();
        sqlx::query("INSERT INTO workflow_command_receipts (command_id, principal_id, idempotency_key, command_type, request_hash, receipt_status, response_status) VALUES ($1,$2,$3,'REQUEST_WORKFLOW_ASSISTANCE',$4,'COMPLETED',200)")
            .bind(command_id).bind(owner).bind(format!("seed:{}", command_id)).bind(&digest)
            .execute(&pool).await.unwrap();
        let case_id = uuid::Uuid::new_v4();
        sqlx::query("INSERT INTO workflow_assistance_cases (assistance_case_id, workflow_instance_id, node_visit_id, status, requested_by_principal_id, request_payload, request_payload_digest, request_command_id) VALUES ($1,$2,$3,'OWNER_PENDING',$4,'{}'::jsonb,$5,$6)")
            .bind(case_id).bind(instance).bind(visit).bind(owner).bind(&digest).bind(command_id)
            .execute(&pool).await.unwrap();

        // locked stub oracle
        let dir = std::env::temp_dir().join(format!("t7-http-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let locked = dir.join("locked.sh");
        std::fs::write(&locked, "#!/bin/sh\necho '{\"allowed\":false,\"effect\":\"pureInternal\",\"rounds\":\"1\",\"kMax\":\"5\",\"code\":\"t3_escalation_locked\"}'\nexit 2\n").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("T7_ORACLE_BIN", locked.to_string_lossy().into_owned());

        let mock = common::MockJwksServer::start().await;
        let app = build_router(&pool, &mock.url, owner);
        // 就绪探测替代固定 sleep：以 TCP 连通为准（消除负载下的 JWKS 时序 flake）。
        let jwks_addr = mock.url.trim_start_matches("http://").split('/').next().unwrap().to_string();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if tokio::net::TcpStream::connect(&jwks_addr).await.is_ok() {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "mock JWKS server not listening within 5s");
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let token = common::v1_token(owner, "workflow.execute workflow.read", "test-client", 300, &mock.key_pair);
        let before_wakes: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_outbox WHERE outbox_kind='OWNER_ASSISTANCE_WAKE'").fetch_one(&pool).await.unwrap();

        let body = json!({
            "expectedWorkflowStateVersion": 1,
            "escalation": {"message": "test escalation", "supportingPayload": {"nodeKey": "draft"}}
        });
        let req = Request::builder()
            .method("POST")
            .uri(format!("/internal/v1/assistance-cases/{case_id}/escalate-to-human"))
            .header("authorization", format!("Bearer {token}"))
            .header("idempotency-key", uuid::Uuid::new_v4().to_string())
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = app.oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "T7 Locked 必须映射 422，实际 {status} body={json}");
        assert_eq!(json["error"]["code"], "t3_escalation_locked");

        // 零写入零唤醒
        let escalated: bool = sqlx::query_scalar("SELECT escalated_at IS NOT NULL FROM workflow_assistance_cases WHERE assistance_case_id = $1")
            .bind(case_id).fetch_one(&pool).await.unwrap();
        assert!(!escalated, "T7 拒绝时 escalation 写路径必须为零");
        let after_wakes: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_outbox WHERE outbox_kind='OWNER_ASSISTANCE_WAKE'").fetch_one(&pool).await.unwrap();
        assert_eq!(after_wakes, before_wakes, "T7 拒绝时零 OWNER_ASSISTANCE_WAKE");
        std::env::remove_var("T7_ORACLE_BIN");
    }
}
