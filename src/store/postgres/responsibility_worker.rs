//! WPB-B2/B-3 责任链后台 worker（阶段 2B M2）：租约到期接管 + 按证据的
//! 合法恢复动作 + G3 回程 wake 落 outbox。
//!
//! 语义锚（契约 + Lean）：
//!   - 接管仅责任转移（epoch+1；take_over_timeout 持久层保证）；
//!   - `trusted_not_executed`：已接受合同重入 = 资格回卷（经原激活；58 归档/
//!     取消实例由持久层硬围栏拒绝）；
//!   - 其余证据类：不回卷、不重发——发 `OWNER_ASSISTANCE_WAKE` outbox 行
//!     （G3 回程，经既有三通道投递）驱动原任务/责任方收敛；
//!   - 零新 prompt：worker 本身从不产生任何 dispatch/prompt。
//!
//! 阶段 2 T1/T2 加固（CTR-STAGE2-LIVENESS）：
//!   - T2: keyset 分页消除 LIMIT 256 队头饥饿；陈旧行同步关闭不再空占队列；
//!     围栏查询 Fail-Closed（出错即跳过该行，绝不猜测）。
//!   - T1: effect_unknown 有界合法出口——无唤醒目标时按 tick 计数限次，
//!     超限后置 resolved + 审计（不再无限重扫）。

use sqlx::PgPool;
use uuid::Uuid;

use super::outbox;
use super::responsibility_chain;
use super::responsibility_chain::EffectEvidence;

/// T1: effect_unknown 且无唤醒目标时的最大接管次数，超过即有界关闭。
const MAX_UNKNOWN_TICKS: i64 = 3;

#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct WorkerStats {
    pub taken_over: u64,
    pub rewound: u64,
    pub wakes_emitted: u64,
    pub stale_closed: u64,
    pub bounded_exit: u64,
}

/// 单次后台扫描（幂等；全部 best-effort，失败仅记日志不中断循环）。
/// T2: keyset 分页循环处理全量（每次 256 行），不再单页截断。
pub async fn tick(pool: &PgPool) -> WorkerStats {
    let mut stats = WorkerStats::default();
    let mut last_id: Option<Uuid> = None;
    loop {
        let rows: Vec<(Uuid, String, Option<Uuid>, Uuid)> = match sqlx::query_as(
            "SELECT responsibility_id, effect_evidence, node_visit_id, workflow_instance_id
               FROM workflow_responsibility_records
              WHERE status = 'open'
                AND lease_expires_at IS NOT NULL
                AND lease_expires_at < now()
                AND ($1::uuid IS NULL OR responsibility_id > $1::uuid)
              ORDER BY responsibility_id
              LIMIT 256",
        )
        .bind(last_id)
        .fetch_all(pool)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(error = %error, "wpb responsibility worker scan failed");
                return stats;
            }
        };
        if rows.is_empty() {
            break;
        }
        let rows_len = rows.len();
        for (responsibility_id, evidence, node_visit_id, workflow_instance_id) in rows {
            last_id = Some(responsibility_id);
            process_one(pool, &mut stats, responsibility_id, evidence, node_visit_id, workflow_instance_id).await;
        }
        if rows_len < 256 {
            break;
        }
    }
    stats
}

/// 处理单条到期责任行（T1/T2 抽取以便分页循环复用）。
async fn process_one(
    pool: &PgPool,
    stats: &mut WorkerStats,
    responsibility_id: Uuid,
    evidence: String,
    node_visit_id: Option<Uuid>,
    workflow_instance_id: Uuid,
) {
    // 0) 终态/归档/取消/过时 visit 硬围栏 + T2 陈旧行同步关闭。
    //    Fail-Closed: 围栏查询出错时跳过该行（continue），绝不猜测后接管。
    let fenced: Option<(bool, bool, bool, Option<Uuid>)> = match sqlx::query_as(
        "SELECT i.archived_at IS NOT NULL,
                i.cancelled,
                COALESCE(n.node_type = 'TERMINAL', FALSE),
                i.current_node_visit_id
           FROM workflow_instances i
           LEFT JOIN workflow_node_visits v ON v.node_visit_id = i.current_node_visit_id
           LEFT JOIN workflow_node_definitions n ON n.node_id = v.node_id
          WHERE i.workflow_instance_id = $1",
    )
    .bind(workflow_instance_id)
    .fetch_optional(pool)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::warn!(error = %error, %responsibility_id, "wpb fence check failed — fail-closed skip");
            return; // T2 fail-closed: 围栏查询失败不接管，跳到下一行
        }
    };
    if let Some((archived, cancelled, is_terminal, current_visit)) = fenced {
        let visit_stale = node_visit_id.is_some() && current_visit != node_visit_id;
        if archived || cancelled || is_terminal || visit_stale {
            // T2: 陈旧行同步关闭为终态，不再空占队列
            match sqlx::query(
                "UPDATE workflow_responsibility_records
                    SET status = 'resolved', updated_at = now()
                  WHERE responsibility_id = $1 AND status = 'open'",
            )
            .bind(responsibility_id)
            .execute(pool)
            .await
            {
                Ok(r) if r.rows_affected() > 0 => {
                    stats.stale_closed += 1;
                    tracing::info!(%responsibility_id, "wpb stale row closed (terminal/cancelled/archived/stale-visit)");
                }
                _ => {}
            }
            return;
        }
    }
    // 1) 租约到期接管（仅责任转移 epoch+1）
    let taken = match responsibility_chain::take_over_timeout(pool, responsibility_id, "wpb-responsibility-worker", 30).await {
        Ok(Some(epoch)) => {
            stats.taken_over += 1;
            epoch
        }
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(error = %error, %responsibility_id, "wpb takeover failed");
            return;
        }
    };
    let _ = taken;
    // 2) 按证据分级：trusted → 资格回卷；其余 → G3 回程 wake（零新 prompt）
    if evidence == EffectEvidence::TrustedNotExecuted.as_db() {
        match responsibility_chain::rewind_original_eligibility(pool, responsibility_id, "wpb-responsibility-worker", Uuid::new_v4()).await {
            Ok(true) => stats.rewound += 1,
            _ => {}
        }
        return;
    }
    // T1: effect_unknown 有界合法出口
    if evidence != EffectEvidence::TrustedNotExecuted.as_db() {
        // 尝试发 wake；若无目标则计数，超限后有界关闭
        let can_wake = emit_wake_if_target(pool, responsibility_id, evidence.as_str(), taken, node_visit_id, workflow_instance_id, stats).await;
        if !can_wake {
            // 无唤醒目标 → 检查接管次数，超限后有界关闭
            let epoch_count: Option<(i64,)> = sqlx::query_as(
                "SELECT claim_epoch FROM workflow_responsibility_records WHERE responsibility_id = $1",
            )
            .bind(responsibility_id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
            if let Some((epoch,)) = epoch_count {
                if epoch >= MAX_UNKNOWN_TICKS {
                    match sqlx::query(
                        "UPDATE workflow_responsibility_records
                            SET status = 'resolved', updated_at = now()
                          WHERE responsibility_id = $1 AND status = 'open'",
                    )
                    .bind(responsibility_id)
                    .execute(pool)
                    .await
                    {
                        Ok(r) if r.rows_affected() > 0 => {
                            stats.bounded_exit += 1;
                            tracing::warn!(%responsibility_id, epoch, "wpb effect_unknown bounded exit (resolved + audit)");
                            sqlx::query(
                                "INSERT INTO workflow_responsibility_claim_audit
                                   (responsibility_id, event, actor, current_epoch, detail)
                                 VALUES ($1,'bounded_exit','wpb-responsibility-worker',$2,'effect_unknown no-wake-target exit')",
                            )
                            .bind(responsibility_id)
                            .bind(epoch)
                            .execute(pool)
                            .await
                            .ok();
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

/// 尝试发 G3 回程 wake；返回是否成功找到并发出（true=wake 已入 outbox）。
async fn emit_wake_if_target(
    pool: &PgPool,
    responsibility_id: Uuid,
    evidence: &str,
    epoch: i64,
    node_visit_id: Option<Uuid>,
    workflow_instance_id: Uuid,
    stats: &mut WorkerStats,
) -> bool {
    let Some(visit) = node_visit_id else { return false };
    let case_id: Option<Uuid> = match sqlx::query_scalar(
        "SELECT assistance_case_id FROM workflow_assistance_cases
          WHERE workflow_instance_id = $1 AND node_visit_id = $2
            AND status IN ('OWNER_PENDING','HUMAN_REQUIRED')
          ORDER BY created_at LIMIT 1",
    )
    .bind(workflow_instance_id)
    .bind(visit)
    .fetch_optional(pool)
    .await
    {
        Ok(v) => v,
        Err(error) => {
            tracing::warn!(error = %error, %responsibility_id, "wpb wake case lookup failed");
            return false;
        }
    };
    let owner_id: Option<Uuid> = match sqlx::query_scalar(
        "SELECT b.principal_id FROM workflow_instances w
           JOIN domain_role_bindings b
             ON b.domain_id = w.domain_id
            AND b.role_key = 'DOMAIN_OWNER' AND b.enabled = TRUE
          WHERE w.workflow_instance_id = $1
          ORDER BY b.created_at LIMIT 1",
    )
    .bind(workflow_instance_id)
    .fetch_optional(pool)
    .await
    {
        Ok(v) => v,
        Err(error) => {
            tracing::warn!(error = %error, %responsibility_id, "wpb wake owner lookup failed");
            return false;
        }
    };
    let (Some(case_id), Some(owner_id)) = (case_id, owner_id) else {
        tracing::warn!(%responsibility_id, %workflow_instance_id, "wpb wake skipped: no active assistance case or domain owner");
        return false;
    };
    match sqlx::query(
        "INSERT INTO workflow_outbox
             (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
         VALUES ($1, $2, 'OWNER_ASSISTANCE_WAKE', $3, $4)
         ON CONFLICT (outbox_kind, event_key) DO NOTHING",
    )
    .bind(Uuid::new_v4())
    .bind(workflow_instance_id)
    .bind(format!("wpb-responsibility:{}:{}", responsibility_id, epoch))
    .bind(serde_json::json!({
        "workflowInstanceId": workflow_instance_id,
        "nodeVisitId": visit,
        "assistanceCaseId": case_id,
        "ownerPrincipalId": owner_id,
        "reason": "wpb_responsibility_takeover",
    }))
    .execute(pool)
    .await
    {
        Ok(result) if result.rows_affected() > 0 => {
            stats.wakes_emitted += 1;
            true
        }
        _ => false,
    }
}
