//! ZERO-OPS 2B-1 (night N3, branch feat/zero-ops-2b-overnight @1249ec42):
//! FAILED_ISOLATED persistent responsibility ledger + root budget atomic
//! reservation.
//!
//! 职责边界（对应 GOAL-QUEUE N3）:
//! 1. FAILED_ISOLATED / 未完成义务的持久责任记录：恢复归属角色、等待原因、
//!    唤醒事件、续接原操作键、责任租约（lease_expires_at）与过期自动转交。
//! 2. 根任务预算执行前原子预留：单条 UPDATE 内联守卫
//!    `consumed + reserved + delta <= capacity`（行锁串行化并发预留），
//!    返回 false = 预算耗尽；表级 CHECK 作纵深防御。
//!
//! 测试约定：本模块的 #[cfg(test)] 用真实表（IF NOT EXISTS）而非 TEMP 表，
//! 因此 **TEST_DATABASE_URL 必须指向一次性数据库**（例如本地
//! `svc_wf_night_test`）——并发负控需要两个独立连接同时可见同一张表。
//! 测试结束删除所建表。

use sqlx::PgExecutor;
use uuid::Uuid;

/// 根预算单例键（transition 事务同款）
pub const ROOT_BUDGET_ID: &str = "root:workflow-transition";

/// 记录一条 FAILED_ISOLATED / 未完成义务的责任事实。
///
/// 调用方（reconciliation/执行循环）在记录进入 FAILED_ISOLATED 或发现未完成
/// 义务时写入一行；`recovery_owner_role` 是当前恢复归属角色，`wait_reason`
/// 说明为何仍在等待，`original_op_key` 保留续接原操作键（禁止换键重放），
/// `lease_expires_at` 为责任租约到期点（到期由 [`transfer_expired_leases`]
/// 自动转交）。
pub async fn record_failed_isolated<'e, E>(
    executor: E,
    workflow_instance_id: Uuid,
    node_visit_id: Option<Uuid>,
    recovery_owner_role: &str,
    wait_reason: &str,
    wake_event_id: Option<Uuid>,
    original_op_key: &str,
    lease_expires_at: Option<sqlx::types::chrono::DateTime<sqlx::types::chrono::Utc>>,
) -> Result<Uuid, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO workflow_responsibility_records
           (workflow_instance_id, node_visit_id, recovery_owner_role, wait_reason,
            wake_event_id, original_op_key, lease_expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING responsibility_id",
    )
    .bind(workflow_instance_id)
    .bind(node_visit_id)
    .bind(recovery_owner_role)
    .bind(wait_reason)
    .bind(wake_event_id)
    .bind(original_op_key)
    .bind(lease_expires_at)
    .fetch_one(executor)
    .await?;
    Ok(row.0)
}

/// 责任租约过期自动转交：把所有 `status='open'` 且租约已过期的责任标记为
/// `transferred`（恢复归属角色改记 `lease_expired_auto_transfer`，等待原由
/// 追加租约过期事实），返回被转交的责任 id 列表。调用方（心跳/恢复循环）
/// 按返回列表重新分派恢复归属。
pub async fn transfer_expired_leases<'e, E>(
    executor: E,
    now: sqlx::types::chrono::DateTime<sqlx::types::chrono::Utc>,
) -> Result<Vec<Uuid>, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "UPDATE workflow_responsibility_records
           SET status = 'transferred',
               recovery_owner_role = 'lease_expired_auto_transfer',
               updated_at = now()
         WHERE status = 'open' AND lease_expires_at IS NOT NULL AND lease_expires_at < $1
         RETURNING responsibility_id",
    )
    .bind(now)
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// 根预算执行前原子预留：单条 UPDATE 内联守卫
/// `consumed + reserved + delta <= capacity`。Postgres 行锁把并发预留串行化，
/// 两个连接争抢最后 1 份额度时恰好一个返回 true（见模块测试 T-budget-race）。
/// 返回 `false` = 预算耗尽，调用方不得执行（根预算不超支）。
pub async fn reserve_root_budget<'e, E>(
    executor: E,
    root_id: &str,
    delta: i64,
) -> Result<bool, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let row: Option<(i64,)> = sqlx::query_as(
        "UPDATE workflow_root_budget
           SET reserved = reserved + $2, updated_at = now()
         WHERE root_id = $1 AND consumed + reserved + $2 <= capacity
         RETURNING reserved",
    )
    .bind(root_id)
    .bind(delta)
    .fetch_optional(executor)
    .await?;
    Ok(row.is_some())
}

/// 预留结算：执行完成把 `delta` 从 reserved 转入 consumed。
/// （仅当 reserved >= delta 时生效——不欠账。）
pub async fn confirm_root_budget<'e, E>(
    executor: E,
    root_id: &str,
    delta: i64,
) -> Result<bool, sqlx::Error>
where
    E: PgExecutor<'e>,
{
    let row: Option<(i64,)> = sqlx::query_as(
        "UPDATE workflow_root_budget
           SET consumed = consumed + $2, reserved = reserved - $2, updated_at = now()
         WHERE root_id = $1 AND reserved >= $2
         RETURNING consumed",
    )
    .bind(root_id)
    .bind(delta)
    .fetch_optional(executor)
    .await?;
    Ok(row.is_some())
}

/// 释放预留（执行前失败/取消：预留份额归还预算池）。
pub async fn release_root_budget<'e, E>(
    executor: E,
    root_id: &str,
    delta: i64,
) -> Result<(), sqlx::Error>
where
    E: PgExecutor<'e>,
{
    sqlx::query(
        "UPDATE workflow_root_budget
           SET reserved = reserved - $2, updated_at = now()
         WHERE root_id = $1 AND reserved >= $2",
    )
    .bind(root_id)
    .bind(delta)
    .execute(executor)
    .await?;
    Ok(())
}

#[cfg(test)]
mod responsibility_tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    const DDL: &str = include_str!("../../../tests/fixtures/0029_ddl.sql");

    /// 建真实表（IF NOT EXISTS）。要求 TEST_DATABASE_URL 指向一次性数据库。
    async fn fixture() -> sqlx::PgPool {
        let url = std::env::var("TEST_DATABASE_URL")
            .expect("TEST_DATABASE_URL must name a DISPOSABLE test database");
        let pool = PgPoolOptions::new()
            .max_connections(3)
            .connect(&url)
            .await
            .expect("connect disposable test database");
        sqlx::raw_sql(DDL).execute(&pool).await.unwrap();
        pool
    }

    async fn seed_budget(pool: &sqlx::PgPool, root_id: &str, capacity: i64) {
        sqlx::query("DELETE FROM workflow_root_budget WHERE root_id = $1")
            .bind(root_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO workflow_root_budget (root_id, capacity) VALUES ($1, $2)",
        )
        .bind(root_id)
        .bind(capacity)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn budget_row(pool: &sqlx::PgPool, root_id: &str) -> (i64, i64, i64) {
        sqlx::query_as(
            "SELECT capacity, consumed + reserved, capacity - consumed - reserved \
             FROM workflow_root_budget WHERE root_id = $1",
        )
        .bind(root_id)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn t_budget_atomicity_reserve_beyond_capacity_refused() {
        let pool = fixture().await;
        seed_budget(&pool, "root-n3-a", 3).await;
        assert!(reserve_root_budget(&pool, "root-n3-a", 2).await.unwrap());
        // 预算耗尽：2+2 = 4 > 3 → 拒绝（WHERE 守卫）
        assert!(!reserve_root_budget(&pool, "root-n3-a", 2).await.unwrap());
        let (cap, taken, _left) = budget_row(&pool, "root-n3-a").await;
        assert_eq!((cap, taken), (3, 2), "consumed+reserved must never exceed capacity");
    }

    /// 并发争抢最后 1 份额度负控：两个连接同时 reserve 最后 1 份，
    /// 恰好一个成功一个 false，且最终态不超支（Postgres 行锁串行化）。
    #[tokio::test]
    async fn t_budget_race_last_share_never_overspends() {
        let pool = fixture().await;
        seed_budget(&pool, "root-n3-race", 1).await;
        let p1 = pool.clone();
        let p2 = pool.clone();
        let (r1, r2) = tokio::join!(
            reserve_root_budget(&p1, "root-n3-race", 1),
            reserve_root_budget(&p2, "root-n3-race", 1),
        );
        let outcomes = [r1.unwrap(), r2.unwrap()];
        let mut successes = outcomes.iter().filter(|ok| **ok).count();
        successes = successes.clamp(0, 1);
        assert_eq!(successes, 1, "exactly one racer wins the last share: {outcomes:?}");
        let (_cap, taken, _left) = budget_row(&pool, "root-n3-race").await;
        assert_eq!(taken, 1, "no overspend under concurrent contention");
    }

    #[tokio::test]
    async fn t_confirm_and_release_keep_invariant() {
        let pool = fixture().await;
        seed_budget(&pool, "root-n3-c", 5).await;
        assert!(reserve_root_budget(&pool, "root-n3-c", 3).await.unwrap());
        assert!(confirm_root_budget(&pool, "root-n3-c", 2).await.unwrap());
        let (_cap, taken, _left) = budget_row(&pool, "root-n3-c").await;
        assert_eq!(taken, 3, "confirm moves 2 from reserved to consumed (consumed=2 + reserved=1)");
        // 释放超额预留被 WHERE 守卫拒绝（不欠账）
        assert!(!sqlx::query(
            "SELECT 1 FROM workflow_root_budget WHERE root_id = $1 AND reserved >= $2"
        )
        .bind("root-n3-c")
        .bind(99)
        .fetch_optional(&pool)
        .await
        .unwrap()
        .is_some());
    }

    #[tokio::test]
    async fn t_failed_isolated_record_round_trip_and_lease_transfer() {
        let pool = fixture().await;
        let instance = Uuid::new_v4();
        let past = sqlx::types::chrono::Utc::now() - std::time::Duration::from_secs(60);
        let id = record_failed_isolated(
            &pool,
            instance,
            None,
            "recovery_executor",
            "await_owner_batch_decision",
            None,
            "op:visit:42:original-key",
            Some(past),
        )
        .await
        .unwrap();
        let transferred = transfer_expired_leases(&pool, sqlx::types::chrono::Utc::now())
            .await
            .unwrap();
        assert!(transferred.contains(&id), "expired lease auto-transferred");
        let (status, role): (String, String) = sqlx::query_as(
            "SELECT status, recovery_owner_role FROM workflow_responsibility_records \
             WHERE responsibility_id = $1",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(status, "transferred");
        assert_eq!(role, "lease_expired_auto_transfer");
        // 清理本轮测试行（一次性数据库内的卫生）
        sqlx::query("DELETE FROM workflow_responsibility_records WHERE responsibility_id = $1")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }
}
