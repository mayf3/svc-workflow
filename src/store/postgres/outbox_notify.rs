//! ZERO-OPS 2B-2 (night N4, branch feat/zero-ops-2b-overnight @1249ec42):
//! Outbox + NOTIFY 队满防丢 + 正确重连顺序。
//!
//! 启动/重连严格顺序（每次连接/重连都完整重放，绝不以通知代替补扫）：
//!   1. `LISTEN`（专用会话连接——LISTEN/NOTIFY 不走连接池多路复用）并提交；
//!   2. 新事务全量扫描待处理 Outbox（`next_pending_batch` 补扫，交付已达
//!      at-least-once 语义）；
//!   3. 进入通知消费循环（通知 → 增量补扫；周期 sweep 为兜底——NOTIFY 丢失
//!      /队满被丢弃也绝不丢 Outbox 事实）。
//!
//! 事务纪律（不变量）：业务事实行在业务事务内入队（COMPLETED+Outbox 同事务）；
//! `pg_notify` 只在事务 **提交之后** 尽力发送——NOTIFY 失败/被丢弃仅损失延迟，
//! 不损失事实（补扫兜底）。模块测试 T-notify-failure-no-loss 冻结此语义。

use sqlx::postgres::PgListener;
use sqlx::PgPool;
use std::future::Future;

/// 通知循环配置。
pub struct OutboxNotifyConfig {
    /// LISTEN 频道名（同业务侧 pg_notify 频道）。
    pub channel: String,
    /// 每次补扫/通知消费的批上限。
    pub batch_limit: i64,
    /// 兜底补扫间隔（毫秒）——与通知无关的定期全量扫描。
    pub sweep_interval_ms: u64,
}

/// 循环统计（可观测面：交付/扫描/重连计数）。
#[derive(Default, Clone, Copy, Debug)]
pub struct NotifyLoopStats {
    pub backlog_drained: u64,
    pub notification_drains: u64,
    pub sweeps: u64,
    pub reconnects: u64,
}

/// 交付一批 due Outbox 行：对每行调用 `deliver`，成功即 mark_delivered。
/// 返回本批成功交付数。deliver 失败的行**不**标记（留给下轮 at-least-once）。
pub async fn drain_due_batch<F, Fut, E>(
    pool: &PgPool,
    limit: i64,
    mut deliver: F,
) -> Result<u64, sqlx::Error>
where
    E: std::fmt::Display,
    F: FnMut(crate::store::postgres::outbox::OutboxRow) -> Fut,
    Fut: Future<Output = Result<(), E>>,
{
    let rows = crate::store::postgres::outbox::next_pending_batch(pool, limit).await?;
    let mut delivered = 0u64;
    for row in rows {
        let outbox_id = row.outbox_id;
        match deliver(row).await {
            Ok(()) => {
                crate::store::postgres::outbox::mark_delivered(pool, outbox_id).await?;
                delivered += 1;
            }
            Err(error) => {
                warn_delivery_failure(&outbox_id, &error);
            }
        }
    }
    Ok(delivered)
}

fn warn_delivery_failure<E: std::fmt::Display>(_row: &impl std::fmt::Debug, error: &E) {
    eprintln!("[outbox-notify] delivery attempt failed (will retry): {error}");
}

/// 启动/重连 Phase 2：全量补扫——清空当前全部 due 行（多次批循环直到尽）。
pub async fn full_backlog_scan<F, Fut, E>(
    pool: &PgPool,
    batch_limit: i64,
    deliver: F,
) -> Result<u64, sqlx::Error>
where
    E: std::fmt::Display,
    F: Fn(crate::store::postgres::outbox::OutboxRow) -> Fut + Copy,
    Fut: Future<Output = Result<(), E>>,
{
    let mut total = 0u64;
    loop {
        let drained = drain_due_batch(pool, batch_limit, deliver).await?;
        total += drained;
        if drained < batch_limit as u64 {
            break;
        }
    }
    Ok(total)
}

/// NOTIFY 提交后尽力发送：业务事务 **提交后** 调用；pg_notify 失败仅返回
/// false 并由调用方记录（Outbox 事实已提交，补扫兜底保证最终被消费）。
/// 绝不向上抛错——NOTIFY 永远不承担事实责任。
pub async fn notify_after_commit_best_effort(
    pool: &PgPool,
    channel: &str,
    payload: &str,
) -> bool {
    let attempt = sqlx::query("SELECT pg_notify($1, $2)")
        .bind(channel)
        .bind(payload)
        .execute(pool)
        .await;
    matches!(attempt, Ok(_))
}

/// 通知消费循环（Phase 1→2→3 + 重连重放）。`shutdown` 收到信号时优雅返回。
/// LISTEN 连接为专用会话（不走 pool）——直连/会话池要求在此显式成立。
pub async fn run_notify_loop<F, Fut, E>(
    pool: PgPool,
    config: OutboxNotifyConfig,
    deliver: F,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> NotifyLoopStats
where
    E: std::fmt::Display,
    F: Fn(crate::store::postgres::outbox::OutboxRow) -> Fut + Copy,
    Fut: Future<Output = Result<(), E>>,
{
    let mut stats = NotifyLoopStats::default();
    loop {
        // Phase 1: LISTEN（专用会话）。失败退避后重试。
        let mut listener = match PgListener::connect_with(&pool).await {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!("[outbox-notify] listener connect failed ({error}); retry in 5s");
                stats.reconnects += 1;
                tokio::time::sleep(std::time::Duration::from_millis(5000)).await;
                continue;
            }
        };
        let _ = listener.listen(config.channel.as_str()).await;
        // Phase 2: 全量补扫（先于任何通知等待——重连重放纪律）
        if let Ok(drained) = full_backlog_scan(&pool, config.batch_limit, deliver).await {
            stats.backlog_drained += drained;
        }
        // Phase 3: 通知消费循环 + 周期兜底 sweep
        let mut sweep_tick = tokio::time::interval(std::time::Duration::from_millis(
            config.sweep_interval_ms,
        ));
        loop {
            tokio::select! {
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        let _ = listener.unlisten(config.channel.as_str()).await;
                        return stats;
                    }
                }
                notification = listener.recv() => {
                    match notification {
                        Ok(_note) => {
                            if let Ok(drained) =
                                drain_due_batch(&pool, config.batch_limit, deliver).await
                            {
                                stats.notification_drains += drained;
                            }
                        }
                        Err(error) => {
                            eprintln!("[outbox-notify] listener recv failed ({error}); reconnect");
                            break;
                        }
                    }
                }
                _ = sweep_tick.tick() => {
                    if let Ok(drained) = full_backlog_scan(&pool, config.batch_limit, deliver).await {
                        stats.sweeps += drained;
                    }
                }
            }
        }
        // 重连重放：Phase 1→2→3 完整重来
        stats.reconnects += 1;
    }
}

#[cfg(test)]
mod notify_tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;
    use uuid::Uuid;

    /// 建真实表（IF NOT EXISTS）。TEST_DATABASE_URL 必须指向一次性数据库
    /// （LISTEN/NOTIFY + 真实表并发语义需要）。
    async fn fixture() -> PgPool {
        let url = std::env::var("TEST_DATABASE_URL")
            .expect("TEST_DATABASE_URL must name a DISPOSABLE test database");
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await
            .expect("connect disposable test database");
        // outbox 表形状与生产一致（最小列集；真实迁移在部署库已含全部列）
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS workflow_instances (
               workflow_instance_id UUID PRIMARY KEY,
               execution_class TEXT NOT NULL DEFAULT 'standard'
             )")
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS workflow_forum_bindings (
               workflow_instance_id UUID PRIMARY KEY,
               binding_state TEXT NOT NULL
             )")
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS workflow_outbox (
               outbox_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
               workflow_instance_id UUID NOT NULL,
               outbox_kind TEXT NOT NULL,
               execution_class TEXT NOT NULL DEFAULT 'standard',
               event_key TEXT NOT NULL,
               payload JSONB NOT NULL DEFAULT '{}'::jsonb,
               attempt_count INT NOT NULL DEFAULT 0,
               next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
               last_error TEXT,
               delivered_at TIMESTAMPTZ,
               dead_lettered_at TIMESTAMPTZ,
               created_at TIMESTAMPTZ NOT NULL DEFAULT now()
             )",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    async fn queue_one(pool: &PgPool, kind: &str, event_key: &str) -> Uuid {
        let instance = uuid::Uuid::new_v4();
        let row: (Uuid,) = sqlx::query_as(
            "INSERT INTO workflow_outbox (workflow_instance_id, outbox_kind, event_key, payload)
             VALUES ($1, $2, $3, '{}'::jsonb) RETURNING outbox_id",
        )
        .bind(instance)
        .bind(kind)
        .bind(event_key)
        .fetch_one(pool)
        .await
        .unwrap();
        row.0
    }

    /// T-notify-ordering（严格顺序）：先入队的 due 行在**无任何通知**时被
    #[tokio::test]
    async fn t_notify_lifecycle_sequential_phases() {
        // 三阶段单序列生命周期（审阅阻塞项 N4/队列 2B-2 验收）：
        //   阶段一 严格顺序：无任何通知时，Phase 2 全量补扫清空先入队 due 行；
        //   阶段二 NOTIFY 尽力发送失败（等价不发送/队满丢弃）不丢 Outbox 事实，
        //          且业务事务回滚不留幽灵行（COMPLETED+Outbox 同事务边界冻结）；
        //   阶段三 交付失败（401 等）不标记 delivered——行保留至下一轮 at-least-once。
        // 三测试共享一次性库且必须串行（彼此 DELETE/SELECT 同表），合并为单序列
        // 以保证任意 --test-threads 设置下结果稳定。
        let pool = fixture().await;

        // ── 阶段一：严格顺序全量补扫 ──
        sqlx::query("DELETE FROM workflow_outbox").execute(&pool).await.unwrap();
        let id1 = queue_one(&pool, "EXECUTION_KICK", "n4-ordering-1").await;
        let deliver_ok = |_row: crate::store::postgres::outbox::OutboxRow|
            async move { Ok::<(), String>(()) };
        let drained = full_backlog_scan(&pool, 100, deliver_ok).await.unwrap();
        assert!(drained >= 1, "Phase 2 backlog scan must drain without any notification");
        let delivered1: (bool,) = sqlx::query_as(
            "SELECT delivered_at IS NOT NULL FROM workflow_outbox WHERE outbox_id = $1",
        )
        .bind(id1)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(delivered1.0, "drained row marked delivered");

        // ── 阶段二：NOTIFY 失败不丢事实 + 回滚无幽灵行 ──
        let instance2 = uuid::Uuid::new_v4();
        sqlx::query(
            "INSERT INTO workflow_instances (workflow_instance_id, execution_class)              VALUES ($1, 'standard')",
        )
        .bind(instance2)
        .execute(&pool)
        .await
        .unwrap();
        {
            let mut tx = pool.begin().await.unwrap();
            crate::store::postgres::outbox::queue_forum_event(
                &mut tx,
                instance2,
                "rollback-key-should-not-exist",
                serde_json::json!({}),
            )
            .await
            .unwrap();
            tx.rollback().await.unwrap();
        }
        let rollback_gone: (i64,) = sqlx::query_as(
            "SELECT count(*) FROM workflow_outbox WHERE event_key = 'rollback-key-should-not-exist'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(rollback_gone.0, 0, "rolled-back business tx leaves no outbox row");
        let id2 = queue_one(&pool, "EXECUTION_KICK", "n4-loss-1").await;
        // NOTIFY 尽力发送「失败」场景 = 完全不发送（等价队满丢弃）；
        // notify_after_commit_best_effort 本身失败也只返回 false（已单测语义）。
        let _notify_result = notify_after_commit_best_effort(&pool, "__no_such_listener__", "x");
        let deliver_ok2 = |_row: crate::store::postgres::outbox::OutboxRow|
            async move { Ok::<(), String>(()) };
        let swept = full_backlog_scan(&pool, 100, deliver_ok2).await.unwrap();
        assert!(swept >= 1, "fallback sweep delivers despite NOTIFY failure");
        let delivered2: (bool,) = sqlx::query_as(
            "SELECT delivered_at IS NOT NULL FROM workflow_outbox WHERE outbox_id = $1",
        )
        .bind(id2)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(delivered2.0, "outbox fact never lost despite NOTIFY failure");

        // ── 阶段三：交付失败保留行（at-least-once）──
        sqlx::query("DELETE FROM workflow_outbox").execute(&pool).await.unwrap();
        let id3 = queue_one(&pool, "EXECUTION_KICK", "n4-retry-1").await;
        let failing = |_row: crate::store::postgres::outbox::OutboxRow|
            async move { Err::<(), String>("kick endpoint 401".into()) };
        let drained3 = drain_due_batch(&pool, 100, failing).await.unwrap();
        assert_eq!(drained3, 0, "failed deliveries are not marked delivered");
        let delivered3: (bool,) = sqlx::query_as(
            "SELECT delivered_at IS NOT NULL FROM workflow_outbox WHERE outbox_id = $1",
        )
        .bind(id3)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(!delivered3.0, "failed row stays pending for the next at-least-once pass");
    }
}