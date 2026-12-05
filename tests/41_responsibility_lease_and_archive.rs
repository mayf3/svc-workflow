#![allow(clippy::needless_borrow)]
//! WPBC-L3A T2（2026-12-04）：责任行有限租约 + 官方历史冻结行归档回归。
//!
//! 钉死两道门：
//!   1. `register_failure` 新插入 open 行的 `lease_expires_at` 必须非 NULL
//!      且有限（≈ now()+300s）——B-2 租约不变量（Lean T2 镜像）；
//!   2. `archive_legacy_frozen_responsibilities` 仅命中切点前
//!      open ∧ effect_unknown ∧ lease IS NULL ∧ claimed_by IS NULL 的历史冻结行，
//!      归档 = 置 status='resolved'，dry-run 零写入、apply 幂等、不误伤候选行。

mod common;

use svc_workflow::store::postgres::responsibility_chain::{
    archive_legacy_frozen_responsibilities, register_failure, EffectEvidence, RegisterOutcome,
    ResponsibilityRegistration,
};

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

fn reg_for(instance: uuid::Uuid, visit: uuid::Uuid, op_key: &str) -> ResponsibilityRegistration {
    ResponsibilityRegistration {
        workflow_instance_id: instance,
        node_visit_id: Some(visit),
        dispatch_intent_id: Some(uuid::Uuid::new_v4()),
        attempt_id: Some(format!("wfeat-l3a-{}", op_key)),
        generation: Some(1),
        recovery_owner_role: "domain_owner".into(),
        wait_reason: "l3a lease gate".into(),
        effect_evidence: EffectEvidence::EffectUnknown,
        wake_event_id: None,
        wake_condition: None,
        original_op_key: op_key.to_string(),
        next_eligible_at: None,
    }
}

async fn seed_frozen_row(pool: &sqlx::PgPool, instance: uuid::Uuid, op_key: &str, age: &str) -> uuid::Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO workflow_responsibility_records
              (workflow_instance_id, recovery_owner_role, wait_reason, effect_evidence, original_op_key, created_at)
           VALUES ($1, 'domain_owner', 'legacy frozen baseline', 'effect_unknown', $2, now() - $3::interval)
           RETURNING responsibility_id"#,
    )
    .bind(instance).bind(op_key).bind(age)
    .fetch_one(pool).await.expect("seed frozen row")
}

// ── ① 有限租约 ──

#[tokio::test]
async fn test_register_inserts_finite_non_null_lease() {
    let pool = common::create_pool().await;
    let (instance, visit, _, _) = seeded_instance_with_task_visit(&pool).await;
    let outcome = register_failure(&pool, &reg_for(instance, visit, "occ:lease-finite")).await;
    let Ok(RegisterOutcome::Inserted(rec)) = outcome else { panic!("expected Inserted, got {outcome:?}") };
    let lease: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "SELECT lease_expires_at FROM workflow_responsibility_records WHERE responsibility_id = $1")
        .bind(rec.responsibility_id).fetch_one(&pool).await.expect("lease");
    let lease = lease.expect("open 行必须写入非 NULL lease_expires_at");
    let now = chrono::Utc::now();
    assert!(lease > now, "租约必须在未来");
    assert!(lease < now + chrono::Duration::minutes(10), "租约必须有限（≈300s，不得为无穷远）");
}

// ── ② 归档：dry-run / apply / 幂等 / 不误伤 ──

#[tokio::test]
async fn test_archive_only_hits_frozen_baseline_and_is_idempotent() {
    let pool = common::create_pool().await;
    let (instance, visit, _, _) = seeded_instance_with_task_visit(&pool).await;

    // 3 条历史冻结行（切点前 1 天）
    let f1 = seed_frozen_row(&pool, instance, "occ:frozen-1", "1 day").await;
    let f2 = seed_frozen_row(&pool, instance, "occ:frozen-2", "2 days").await;
    let f3 = seed_frozen_row(&pool, instance, "occ:frozen-3", "3 days").await;
    // 候选行不变量：新登记行（有限租约，不应命中）
    let outcome = register_failure(&pool, &reg_for(instance, visit, "occ:live-candidate")).await;
    assert!(matches!(outcome, Ok(RegisterOutcome::Inserted(_))));
    // 冻结形状但 created_at 在切点之后（不应命中）
    let fresh = seed_frozen_row(&pool, instance, "occ:frozen-after-cutoff", "-1 hour").await;
    // effect_observed 行（不应命中）
    let observed: uuid::Uuid = sqlx::query_scalar(
        r#"INSERT INTO workflow_responsibility_records
              (workflow_instance_id, recovery_owner_role, wait_reason, effect_evidence, original_op_key, created_at)
           VALUES ($1, 'domain_owner', 'observed', 'effect_observed', 'occ:observed', now() - interval '2 days')
           RETURNING responsibility_id"#,
    ).bind(instance).fetch_one(&pool).await.expect("observed row");

    let cutoff = chrono::Utc::now();
    // 归档函数是全局维护面（设计使然）：用基线差值断言，不假设库内只有本测试的行。
    let baseline_frozen: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM workflow_responsibility_records
           WHERE status = 'open' AND effect_evidence = 'effect_unknown'
             AND lease_expires_at IS NULL AND claimed_by IS NULL AND created_at < $1"#,
    ).bind(cutoff).fetch_one(&pool).await.expect("baseline frozen");
    assert!(baseline_frozen >= 3, "基线至少含本测试 3 条，got {baseline_frozen}");

    // dry-run：只计数不写入
    let (matched, archived) = archive_legacy_frozen_responsibilities(&pool, cutoff, true).await.expect("dry-run");
    assert_eq!(matched, baseline_frozen, "dry-run 命中全部冻结基线");
    assert_eq!(archived, 0, "dry-run 零写入");
    let still_open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_responsibility_records WHERE responsibility_id = ANY($1) AND status = 'open'")
        .bind(&[f1, f2, f3][..]).fetch_one(&pool).await.expect("count open");
    assert_eq!(still_open, 3, "dry-run 后冻结行仍为 open");

    // apply：归档全部冻结基线
    let (matched2, archived2) = archive_legacy_frozen_responsibilities(&pool, cutoff, false).await.expect("apply");
    assert_eq!(matched2, baseline_frozen, "apply 命中数 = 基线");
    assert_eq!(archived2, baseline_frozen, "apply 归档数 = 基线");
    let resolved: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_responsibility_records WHERE responsibility_id = ANY($1) AND status = 'resolved'")
        .bind(&[f1, f2, f3][..]).fetch_one(&pool).await.expect("count resolved");
    assert_eq!(resolved, 3, "归档 = status='resolved'");

    // 幂等：二次 apply 零命中
    let (matched3, archived3) = archive_legacy_frozen_responsibilities(&pool, cutoff, false).await.expect("apply again");
    assert_eq!((matched3, archived3), (0, 0), "二次 apply 必须幂等零命中");

    // 不误伤：候选行/切点后行/observed 行原样
    for id in [fresh, observed] {
        let status: String = sqlx::query_scalar(
            "SELECT status FROM workflow_responsibility_records WHERE responsibility_id = $1")
            .bind(id).fetch_one(&pool).await.expect("status");
        assert_eq!(status, "open", "非冻结基线行不得被归档");
    }
    let live_open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_responsibility_records WHERE workflow_instance_id = $1 AND status = 'open'")
        .bind(instance).fetch_one(&pool).await.expect("count live open");
    assert_eq!(live_open, 3, "live candidate + fresh + observed 三条保持 open");
    let remaining_frozen: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM workflow_responsibility_records
           WHERE status = 'open' AND effect_evidence = 'effect_unknown'
             AND lease_expires_at IS NULL AND claimed_by IS NULL AND created_at < $1"#,
    ).bind(cutoff).fetch_one(&pool).await.expect("remaining frozen");
    assert_eq!(remaining_frozen, 0, "切点前冻结行必须归零");
}
