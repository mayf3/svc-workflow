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

use sqlx::PgPool;
use uuid::Uuid;

use super::outbox;
use super::responsibility_chain;
use super::responsibility_chain::EffectEvidence;

#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
pub struct WorkerStats {
    pub taken_over: u64,
    pub rewound: u64,
    pub wakes_emitted: u64,
}

/// 单次后台扫描（幂等；全部 best-effort，失败仅记日志不中断循环）。
pub async fn tick(pool: &PgPool) -> WorkerStats {
    let mut stats = WorkerStats::default();
    let rows: Vec<(Uuid, String, Option<Uuid>, Uuid)> = match sqlx::query_as(
        "SELECT responsibility_id, effect_evidence, node_visit_id, workflow_instance_id
           FROM workflow_responsibility_records
          WHERE status = 'open'
            AND lease_expires_at IS NOT NULL
            AND lease_expires_at < now()
          ORDER BY responsibility_id
          LIMIT 256",
    )
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(error = %error, "wpb responsibility worker scan failed");
            return stats;
        }
    };
    for (responsibility_id, evidence, node_visit_id, workflow_instance_id) in rows {
        // 0) 58 归档/取消硬围栏：先于接管/审计，归档实例不得被接管或唤醒。
        let fenced: Option<(bool, bool)> = match sqlx::query_as(
            "SELECT archived_at IS NOT NULL, cancelled
               FROM workflow_instances WHERE workflow_instance_id = $1",
        )
        .bind(workflow_instance_id)
        .fetch_optional(pool)
        .await
        {
            Ok(row) => row,
            Err(error) => {
                tracing::warn!(error = %error, %responsibility_id, "wpb fence check failed");
                None
            }
        };
        // None = 实例行缺失（孤儿记录）：接管/回卷照常（不属归档围栏），仅 wake 已 fail-closed。
        if let Some((archived, cancelled)) = fenced {
            if archived || cancelled {
                continue;
            }
        }
        // 1) 租约到期接管（仅责任转移 epoch+1）
        let taken = match responsibility_chain::take_over_timeout(pool, responsibility_id, "wpb-responsibility-worker", 30).await {
            Ok(Some(epoch)) => {
                stats.taken_over += 1;
                epoch
            }
            Ok(None) => continue,
            Err(error) => {
                tracing::warn!(error = %error, %responsibility_id, "wpb takeover failed");
                continue;
            }
        };
        let _ = taken;
        // 2) 按证据分级：trusted → 资格回卷；其余 → G3 回程 wake（零新 prompt）
        if evidence == EffectEvidence::TrustedNotExecuted.as_db() {
            match responsibility_chain::rewind_original_eligibility(pool, responsibility_id, "wpb-responsibility-worker", Uuid::new_v4()).await {
                Ok(true) => stats.rewound += 1,
                _ => {}
            }
        } else if let Some(visit) = node_visit_id {
            // 契约：product-api 的 owner-assistance-wakes 仅接受五键闭包
            // {workflowInstanceId,nodeVisitId,assistanceCaseId,ownerPrincipalId,reason}；
            // case/owner 必须真实存在，否则不发无效唤醒（fail-closed，不猜测）。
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
                Ok(value) => value,
                Err(error) => {
                    tracing::warn!(error = %error, %responsibility_id, "wpb wake case lookup failed");
                    None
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
                Ok(value) => value,
                Err(error) => {
                    tracing::warn!(error = %error, %responsibility_id, "wpb wake owner lookup failed");
                    None
                }
            };
            let (Some(case_id), Some(owner_id)) = (case_id, owner_id) else {
                tracing::warn!(%responsibility_id, %workflow_instance_id, "wpb wake skipped: no active assistance case or domain owner");
                continue;
            };
            match sqlx::query(
                "INSERT INTO workflow_outbox
                     (outbox_id, workflow_instance_id, outbox_kind, event_key, payload)
                 VALUES ($1, $2, 'OWNER_ASSISTANCE_WAKE', $3, $4)
                 ON CONFLICT (outbox_kind, event_key) DO NOTHING",
            )
            .bind(Uuid::new_v4())
            .bind(workflow_instance_id)
            .bind(format!("wpb-responsibility:{}:{}", responsibility_id, taken))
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
                Ok(result) => {
                    if result.rows_affected() > 0 {
                        stats.wakes_emitted += 1;
                    }
                }
                Err(error) => {
                    tracing::warn!(error = %error, %responsibility_id, "wpb wake outbox insert failed");
                }
            }
        }
    }
    stats
}
