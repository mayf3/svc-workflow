#![allow(clippy::needless_borrow)]
//! WPBC-LEAK-V1（2026-12-03）：`register_failure` 终态守卫 + 幂等去重回归。
//!
//! 背景：现役 agent-core 每 30s 对同一 delivery_failed attempt 周期性重登记
//! （decideDeliveryReentry 恒 open_durable_reconciliation_no_redispatch），
//! 曾造成 65s/+56 行责任表泄漏。本文件钉死三道门：
//!   1. cancelled / archived / 当前节点 TERMINAL 的实例 → TerminalNoop 零行写入；
//!   2. 同 (instance, visit, original_op_key, effect_evidence) 的 open 记录
//!      幂等返回原 responsibility_id（不重复插行）；
//!   3. 不同 op_key 的正常新登记回归不受影响。

mod common;

use svc_workflow::store::postgres::responsibility_chain::{
    register_failure, EffectEvidence, RegisterOutcome, ResponsibilityRegistration,
};

async fn seeded_instance_with_task_visit(
    pool: &sqlx::PgPool,
) -> (uuid::Uuid, uuid::Uuid, uuid::Uuid, uuid::Uuid) {
    let (creator_id, domain_id) = common::seed_principal_and_domain(pool).await;
    let (_, def_ver_id, node_id, _) = common::seed_workflow_definition(pool, domain_id).await;

    let instance_id = uuid::Uuid::new_v4();
    let ctx_id = uuid::Uuid::new_v4();
    let visit_id = uuid::Uuid::new_v4();
    let digest = sha256_hex(b"{}");

    let mut tx = pool.begin().await.expect("begin tx");
    sqlx::query(
        r#"
        INSERT INTO workflow_instances
            (workflow_instance_id, domain_id, definition_version_id,
             created_by_principal_id, current_context_revision_id,
             current_node_visit_id, workflow_state_version)
        VALUES ($1, $2, $3, $4, $5, $6, 1)"#,
    )
    .bind(instance_id)
    .bind(domain_id)
    .bind(def_ver_id)
    .bind(creator_id)
    .bind(ctx_id)
    .bind(visit_id)
    .execute(&mut *tx)
    .await
    .expect("insert instance");

    sqlx::query(
        r#"
        INSERT INTO workflow_context_revisions
            (context_revision_id, workflow_instance_id, revision_number,
             previous_revision_id, payload, payload_digest, created_by_principal_id)
        VALUES ($1, $2, 1, NULL, '{}'::jsonb, $3, $4)"#,
    )
    .bind(ctx_id)
    .bind(instance_id)
    .bind(&digest)
    .bind(creator_id)
    .execute(&mut *tx)
    .await
    .expect("insert context revision");

    sqlx::query(
        r#"
        INSERT INTO workflow_node_visits
            (node_visit_id, workflow_instance_id, node_id, visit_number,
             assignee_principal_id, entered_by_transition_id)
        VALUES ($1, $2, $3, 1, $4, NULL)"#,
    )
    .bind(visit_id)
    .bind(instance_id)
    .bind(node_id)
    .bind(creator_id)
    .execute(&mut *tx)
    .await
    .expect("insert node visit");

    tx.commit().await.expect("commit tx");
    (instance_id, visit_id, node_id, creator_id)
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(data))
}

fn reg_for(instance: uuid::Uuid, visit: uuid::Uuid, op_key: &str) -> ResponsibilityRegistration {
    ResponsibilityRegistration {
        workflow_instance_id: instance,
        node_visit_id: Some(visit),
        dispatch_intent_id: Some(uuid::Uuid::new_v4()),
        attempt_id: Some(format!("wfeat-test-{}", op_key)),
        generation: Some(1),
        recovery_owner_role: "domain_owner".into(),
        wait_reason: "wpbc leak gate".into(),
        effect_evidence: EffectEvidence::EffectUnknown,
        wake_event_id: None,
        wake_condition: None,
        original_op_key: op_key.to_string(),
        next_eligible_at: None,
    }
}

async fn count_rows(pool: &sqlx::PgPool, instance: uuid::Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM workflow_responsibility_records WHERE workflow_instance_id = $1")
        .bind(instance)
        .fetch_one(pool)
        .await
        .expect("count rows")
}

// ── ① 终态守卫 ──

#[tokio::test]
async fn test_register_rejects_cancelled_instance_with_zero_writes() {
    let pool = common::create_pool().await;
    let (instance, visit, _, _) = seeded_instance_with_task_visit(&pool).await;
    sqlx::query("UPDATE workflow_instances SET cancelled = TRUE WHERE workflow_instance_id = $1")
        .bind(instance)
        .execute(&pool)
        .await
        .expect("mark cancelled");

    let outcome = register_failure(&pool, &reg_for(instance, visit, "occ:cancel-test")).await;
    assert!(matches!(outcome, Ok(RegisterOutcome::TerminalNoop)), "expected TerminalNoop, got {outcome:?}");
    assert_eq!(count_rows(&pool, instance).await, 0, "cancelled 实例必须零行写入");
}

#[tokio::test]
async fn test_register_rejects_archived_instance_with_zero_writes() {
    let pool = common::create_pool().await;
    let (instance, visit, _, _) = seeded_instance_with_task_visit(&pool).await;
    sqlx::query("UPDATE workflow_instances SET archived_at = now() WHERE workflow_instance_id = $1")
        .bind(instance)
        .execute(&pool)
        .await
        .expect("mark archived");

    let outcome = register_failure(&pool, &reg_for(instance, visit, "occ:archive-test")).await;
    assert!(matches!(outcome, Ok(RegisterOutcome::TerminalNoop)), "expected TerminalNoop");
    assert_eq!(count_rows(&pool, instance).await, 0, "archived 实例必须零行写入");
}

#[tokio::test]
async fn test_register_rejects_done_instance_with_zero_writes() {
    let pool = common::create_pool().await;
    let (instance, _, _, creator_id) = seeded_instance_with_task_visit(&pool).await;
    // 把当前 visit 换到 TERMINAL 节点（模拟 done）
    let terminal_node: uuid::Uuid = sqlx::query_scalar(
        "SELECT node_id FROM workflow_node_definitions WHERE definition_version_id = (SELECT definition_version_id FROM workflow_instances WHERE workflow_instance_id = $1) AND node_type = 'TERMINAL'")
        .bind(instance)
        .fetch_one(&pool)
        .await
        .expect("terminal node");
    let done_visit = uuid::Uuid::new_v4();
    let mut tx = pool.begin().await.expect("begin tx");
    sqlx::query("INSERT INTO workflow_node_visits (node_visit_id, workflow_instance_id, node_id, visit_number, assignee_principal_id) VALUES ($1, $2, $3, 2, NULL)")
        .bind(done_visit)
        .bind(instance)
        .bind(terminal_node) // seed 的第二节点为 TERMINAL（触发器要求无 assignee）
        .execute(&mut *tx)
        .await
        .expect("insert terminal visit");
    sqlx::query("UPDATE workflow_instances SET current_node_visit_id = $1 WHERE workflow_instance_id = $2")
        .bind(done_visit)
        .bind(instance)
        .execute(&mut *tx)
        .await
        .expect("switch current visit");
    tx.commit().await.expect("commit");

    let outcome = register_failure(&pool, &reg_for(instance, done_visit, "occ:done-test")).await;
    assert!(matches!(outcome, Ok(RegisterOutcome::TerminalNoop)), "expected TerminalNoop");
    assert_eq!(count_rows(&pool, instance).await, 0, "done 实例必须零行写入");
}

// ── ② 幂等去重 + ③ 正常回归 ──

#[tokio::test]
async fn test_register_is_idempotent_for_same_op_key_on_open_record() {
    let pool = common::create_pool().await;
    let (instance, visit, _, _) = seeded_instance_with_task_visit(&pool).await;
    let op_key = "occ:wpbc-idempotent";

    let first = register_failure(&pool, &reg_for(instance, visit, op_key)).await;
    let Ok(Record::Inserted(r1)) = first else { panic!("first register must Insert, got {first:?}") };

    let second = register_failure(&pool, &reg_for(instance, visit, op_key)).await;
    let Ok(Record::Existing(r2)) = second else { panic!("second register must Existing, got {second:?}") };

    assert_eq!(r1.responsibility_id, r2.responsibility_id, "幂等返回原记录 id");
    assert_eq!(count_rows(&pool, instance).await, 1, "同键重复登记不得产生新行");
}

#[tokio::test]
async fn test_register_new_op_key_still_inserts_normally() {
    let pool = common::create_pool().await;
    let (instance, visit, _, _) = seeded_instance_with_task_visit(&pool).await;

    let a = register_failure(&pool, &reg_for(instance, visit, "occ:regression-a")).await;
    let b = register_failure(&pool, &reg_for(instance, visit, "occ:regression-b")).await;
    let Ok(Record::Inserted(ra)) = a else { panic!("regression A must Insert") };
    let Ok(Record::Inserted(rb)) = b else { panic!("regression B must Insert") };
    assert_ne!(ra.responsibility_id, rb.responsibility_id, "不同 op_key 各自成行");
    assert_eq!(count_rows(&pool, instance).await, 2);
}

// 便捷解构导入（保持与本文件其余测试一致的可读性）
use RegisterOutcome as Record;
