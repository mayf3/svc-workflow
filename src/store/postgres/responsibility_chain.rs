//! WPB-B2（阶段 1.3）：失败责任链持久层——四连接点的真实 PG 实现。
//!
//! 契约锚定（lower-bound-v1/contracts/wpb-cross-stack-data-contract-v1.json）：
//!   - effect_evidence 四值封闭集（DB CHECK 纵深防御 + 本模块类型封闭）；
//!   - claim_epoch 五规则：认领/接管单调 +1；ACK 仅当前 epoch 生效；旧 epoch
//!     迟到 ACK 硬拒绝并落 `late_ack_rejected` 审计；超时接管仅责任转移；
//!     崩溃 = 租约到期重新发现（无第三条重发路径）；
//!   - wake_condition / original_op_key / wake_event_id / next_eligible_at 映射；
//!   - CP4 原 AC 闭环：仅当原 visit 的激活已闭包（transition 提交）才允许
//!     resolved；58 已取消/归档实例的资格回卷与关闭被硬围栏拒绝。
//!
//! 全部函数面向真实表（migrations/0033）；不存在任何内存/Mock 旁路。

use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// 契约 effect_evidence 四值（单一真源 enum；serde 名称 = 契约 JSON 字面量）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectEvidence {
    TrustedNotExecuted,
    EffectObserved,
    EffectUnknown,
    MissingPreconditionOrAuth,
}

impl EffectEvidence {
    pub fn as_db(self) -> &'static str {
        match self {
            Self::TrustedNotExecuted => "trusted_not_executed",
            Self::EffectObserved => "effect_observed",
            Self::EffectUnknown => "effect_unknown",
            Self::MissingPreconditionOrAuth => "missing_precondition_or_auth",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponsibilityRegistration {
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Option<Uuid>,
    pub dispatch_intent_id: Option<Uuid>,
    pub attempt_id: Option<String>,
    pub generation: Option<i32>,
    pub recovery_owner_role: String,
    pub wait_reason: String,
    pub effect_evidence: EffectEvidence,
    pub wake_event_id: Option<Uuid>,
    pub wake_condition: Option<String>,
    pub original_op_key: String,
    pub next_eligible_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResponsibilityRecord {
    pub responsibility_id: Uuid,
    pub status: String,
    pub claim_epoch: i64,
    pub claimed_by: Option<String>,
    pub effect_evidence: String,
    pub original_op_key: String,
    pub lease_expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// CAS 胜出：返回新 epoch（= expected + 1）
    Won { claim_epoch: i64 },
    /// CAS 失败（epoch 已前移 / 非 open）
    Lost { current_epoch: i64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AckOutcome {
    Applied { claim_epoch: i64 },
    /// 契约：旧 epoch 迟到 ACK 硬拒绝 + `late_ack_rejected` 审计已落盘
    LateRejected { ack_epoch: i64, current_epoch: i64 },
}

/// CP1 失败登记：持久记录原任务身份、执行身份、效果知识、下一责任与唤醒条件。
/// 严格复用契约列（DDL CHECK 兜底）；insert-only（重复登记由调用方以
/// (node_visit_id, original_op_key) 幂等键查重——本函数不做去重猜测）。
/// 登记结果（WPBC-LEAK-V1，2026-12-03）：
/// - `Inserted`：常规新登记；
/// - `Existing`：同 (instance, visit, original_op_key, effect_evidence) 的
///   `open` 记录已存在 —— 幂等返回原记录，零重复插行；
/// - `TerminalNoop`：实例已 `cancelled` / `archived` 或当前节点 TERMINAL ——
///   终态守卫零行写入（与 worker 的归档/取消硬围栏对称）。
#[derive(Debug, Clone)]
pub enum RegisterOutcome {
    Inserted(ResponsibilityRecord),
    Existing(ResponsibilityRecord),
    TerminalNoop,
}

pub async fn register_failure(
    pool: &PgPool,
    reg: &ResponsibilityRegistration,
) -> Result<RegisterOutcome, sqlx::Error> {
    if reg.effect_evidence == EffectEvidence::MissingPreconditionOrAuth
        && reg.wake_condition.as_deref().unwrap_or_default().is_empty()
    {
        return Err(sqlx::Error::Protocol(
            "missing_precondition_or_auth requires wake_condition".into(),
        ));
    }
    // ① 终态守卫：cancelled / archived / 当前节点 TERMINAL 的实例不登记。
    //    （与 responsibility_worker 的归档/取消硬围栏消除不对称。）
    let terminal: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
             SELECT 1 FROM workflow_instances i
             LEFT JOIN workflow_node_visits v ON v.node_visit_id = i.current_node_visit_id
             LEFT JOIN workflow_node_definitions n ON n.node_id = v.node_id
             WHERE i.workflow_instance_id = $1
               AND (i.cancelled OR i.archived_at IS NOT NULL OR n.node_type = 'TERMINAL'))"#,
    )
    .bind(reg.workflow_instance_id)
    .fetch_one(pool)
    .await?;
    if terminal {
        return Ok(RegisterOutcome::TerminalNoop);
    }
    // ② 幂等去重：同 (instance, visit, original_op_key, effect_evidence) 且
    //    仍 `open` 的既有记录 —— 幂等返回原记录（同一 attempt 的周期性重登记
    //    不再重复插行）。
    let existing: Option<(Uuid, String, i64, Option<String>, String, String, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        r#"SELECT responsibility_id, status, claim_epoch, claimed_by, effect_evidence,
                  original_op_key, lease_expires_at
             FROM workflow_responsibility_records
            WHERE workflow_instance_id = $1
              AND node_visit_id IS NOT DISTINCT FROM $2
              AND original_op_key = $3
              AND effect_evidence = $4
              AND status = 'open'
            ORDER BY created_at DESC
            LIMIT 1"#,
    )
    .bind(reg.workflow_instance_id)
    .bind(reg.node_visit_id)
    .bind(&reg.original_op_key)
    .bind(reg.effect_evidence.as_db())
    .fetch_optional(pool)
    .await?;
    if let Some(row) = existing {
        return Ok(RegisterOutcome::Existing(map_record(row)));
    }
    let row: (Uuid, String, i64, Option<String>, String, String, Option<chrono::DateTime<chrono::Utc>>) = sqlx::query_as(
        r#"
        INSERT INTO workflow_responsibility_records
           (workflow_instance_id, node_visit_id, dispatch_intent_id, attempt_id, generation,
            recovery_owner_role, wait_reason, effect_evidence, wake_event_id, wake_condition,
            original_op_key, next_eligible_at,
            lease_expires_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,
            now() + interval '300 seconds')
         RETURNING responsibility_id, status, claim_epoch, claimed_by, effect_evidence,
                   original_op_key, lease_expires_at"#,
    )
    .bind(reg.workflow_instance_id)
    .bind(reg.node_visit_id)
    .bind(reg.dispatch_intent_id)
    .bind(&reg.attempt_id)
    .bind(reg.generation)
    .bind(&reg.recovery_owner_role)
    .bind(&reg.wait_reason)
    .bind(reg.effect_evidence.as_db())
    .bind(reg.wake_event_id)
    .bind(&reg.wake_condition)
    .bind(&reg.original_op_key)
    .bind(reg.next_eligible_at)
    .fetch_one(pool)
    .await?;
    Ok(RegisterOutcome::Inserted(map_record(row)))
}

fn map_record(
    row: (Uuid, String, i64, Option<String>, String, String, Option<chrono::DateTime<chrono::Utc>>),
) -> ResponsibilityRecord {
    ResponsibilityRecord {
        responsibility_id: row.0,
        status: row.1,
        claim_epoch: row.2,
        claimed_by: row.3,
        effect_evidence: row.4,
        original_op_key: row.5,
        lease_expires_at: row.6,
    }
}

/// CP2 版本化认领：`claim_epoch` CAS（expected → expected+1）。
/// 双连接并发从同一 expected 认领时恰一胜（行级原子 UPDATE）。
pub async fn claim(
    pool: &PgPool,
    responsibility_id: Uuid,
    expected_epoch: i64,
    actor: &str,
    lease_secs: i64,
) -> Result<ClaimOutcome, sqlx::Error> {
    let won: Option<(i64,)> = sqlx::query_as(
        "UPDATE workflow_responsibility_records
            SET claim_epoch = claim_epoch + 1,
                claimed_by = $3,
                lease_expires_at = now() + make_interval(secs => $4),
                updated_at = now()
          WHERE responsibility_id = $1
            AND claim_epoch = $2
            AND status = 'open'
            AND (lease_expires_at IS NULL OR lease_expires_at < now())
        RETURNING claim_epoch",
    )
    .bind(responsibility_id)
    .bind(expected_epoch)
    .bind(actor)
    .bind(lease_secs)
    .fetch_optional(pool)
    .await?;
    if let Some((epoch,)) = won {
        audit(pool, responsibility_id, "claim", Some(actor), Some(epoch - 1), Some(epoch), None).await?;
        return Ok(ClaimOutcome::Won { claim_epoch: epoch });
    }
    let current: Option<(i64,)> = sqlx::query_as(
        "SELECT claim_epoch FROM workflow_responsibility_records WHERE responsibility_id = $1",
    )
    .bind(responsibility_id)
    .fetch_optional(pool)
    .await?;
    Ok(ClaimOutcome::Lost { current_epoch: current.map(|r| r.0).unwrap_or(-1) })
}

/// CP2 ACK：仅当前 epoch 生效；旧 epoch 迟到 ACK 硬拒绝并落 `late_ack_rejected` 审计。
pub async fn acknowledge(
    pool: &PgPool,
    responsibility_id: Uuid,
    ack_epoch: i64,
    actor: &str,
) -> Result<AckOutcome, sqlx::Error> {
    let mut tx: Transaction<'_, Postgres> = pool.begin().await?;
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT claim_epoch, status FROM workflow_responsibility_records
          WHERE responsibility_id = $1 FOR UPDATE",
    )
    .bind(responsibility_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((current_epoch, status)) = row else {
        return Err(sqlx::Error::RowNotFound);
    };
    let claimed_by: Option<String> = sqlx::query_scalar(
        "SELECT claimed_by FROM workflow_responsibility_records WHERE responsibility_id = $1")
        .bind(responsibility_id)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
    if claimed_by.as_deref() != Some(actor) {
        sqlx::query(
            "INSERT INTO workflow_responsibility_claim_audit (responsibility_id, event, actor, ack_epoch, current_epoch, detail) VALUES ($1,'ack_identity_mismatch',$2,$3,$4,'claimed_by != actor')")
            .bind(responsibility_id).bind(actor).bind(ack_epoch).bind(current_epoch).execute(&mut *tx).await?;
        tx.commit().await?;
        return Ok(AckOutcome::LateRejected { ack_epoch, current_epoch });
    }
    if ack_epoch != current_epoch || status != "open" {
        sqlx::query(
            "INSERT INTO workflow_responsibility_claim_audit
               (responsibility_id, event, actor, ack_epoch, current_epoch, detail)
             VALUES ($1,'late_ack_rejected',$2,$3,$4,'stale epoch or non-open status')",
        )
        .bind(responsibility_id)
        .bind(actor)
        .bind(ack_epoch)
        .bind(current_epoch)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(AckOutcome::LateRejected { ack_epoch, current_epoch });
    }
    sqlx::query(
        "UPDATE workflow_responsibility_records
            SET status = 'resolved', updated_at = now()
          WHERE responsibility_id = $1",
    )
    .bind(responsibility_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO workflow_responsibility_claim_audit
           (responsibility_id, event, actor, ack_epoch, current_epoch)
         VALUES ($1,'ack',$2,$3,$4)",
    )
    .bind(responsibility_id)
    .bind(actor)
    .bind(ack_epoch)
    .bind(current_epoch)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(AckOutcome::Applied { claim_epoch: current_epoch })
}

/// CP2 租约超时接管：仅责任转移（epoch +1），绝不改写 effect 语义、绝不触发重发。
pub async fn take_over_timeout(
    pool: &PgPool,
    responsibility_id: Uuid,
    actor: &str,
    lease_secs: i64,
) -> Result<Option<i64>, sqlx::Error> {
    let won: Option<(i64,)> = sqlx::query_as(
        "UPDATE workflow_responsibility_records
            SET claim_epoch = claim_epoch + 1,
                claimed_by = $2,
                lease_expires_at = now() + make_interval(secs => $3),
                updated_at = now()
          WHERE responsibility_id = $1
            AND status = 'open'
            AND lease_expires_at IS NOT NULL
            AND lease_expires_at < now()
        RETURNING claim_epoch",
    )
    .bind(responsibility_id)
    .bind(actor)
    .bind(lease_secs)
    .fetch_optional(pool)
    .await?;
    if let Some((epoch,)) = won {
        audit(pool, responsibility_id, "takeover_timeout", Some(actor), Some(epoch - 1), Some(epoch), None).await?;
        Ok(Some(epoch))
    } else {
        Ok(None)
    }
}

/// CP4 资格回卷（仅 `trusted_not_executed` 的已接受合同重入路径）：
/// 为原 visit 的激活插入新的 eligibility 事件（next_eligible_at = now），
/// 经**原** dispatch intent/激活；实例子 cancelled/archived 时硬围栏拒绝。
/// 返回是否回卷。effect_evidence 非 trusted_not_executed 一律拒绝（含 unknown）。
pub async fn rewind_original_eligibility(
    pool: &PgPool,
    responsibility_id: Uuid,
    actor: &str,
    command_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT workflow_m5_writer(w.domain_id) FROM workflow_responsibility_records r
                 JOIN workflow_instances w USING(workflow_instance_id) WHERE r.responsibility_id=$1")
        .bind(responsibility_id).execute(&mut *tx).await?;
    let row: Option<(String, Option<Uuid>, Uuid, String)> = sqlx::query_as(
        "SELECT effect_evidence, node_visit_id, workflow_instance_id, status
           FROM workflow_responsibility_records
          WHERE responsibility_id = $1 FOR UPDATE",
    )
    .bind(responsibility_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((evidence, node_visit_id, instance_id, status)) = row else {
        return Err(sqlx::Error::RowNotFound);
    };
    if status != "open" {
        tx.rollback().await?;
        return Ok(false);
    }
    if evidence != "trusted_not_executed" {
        tx.rollback().await?;
        return Ok(false);
    }
    let Some(visit) = node_visit_id else {
        tx.rollback().await?;
        return Ok(false);
    };
    // 58 归档/取消硬围栏：实例 terminal → 拒绝回卷（与 C-Wake archived/cancelled 守卫同语义）
    let fenced: Option<(bool,)> = sqlx::query_as(
        "SELECT TRUE FROM workflow_instances
          WHERE workflow_instance_id = $1 AND NOT cancelled AND archived_at IS NULL",
    )
    .bind(instance_id)
    .fetch_optional(&mut *tx)
    .await?;
    if fenced.is_none() {
        tx.rollback().await?;
        return Ok(false);
    }
    let inserted: Option<(Uuid,)> = sqlx::query_as(
        "WITH act AS (
           SELECT activation_id FROM workflow_activations
            WHERE node_visit_id = $1
              AND activation_kind = 'DISPATCH_INTENT'
              AND NOT EXISTS (SELECT 1 FROM workflow_activation_closures c
                               WHERE c.activation_id = workflow_activations.activation_id)
         ), prev AS (
           SELECT e.new_next_eligible_at FROM workflow_dispatch_eligibility_events e
             JOIN act USING (activation_id)
            ORDER BY e.created_at DESC LIMIT 1
         )
         INSERT INTO workflow_dispatch_eligibility_events
           (eligibility_event_id, activation_id, previous_next_eligible_at,
            new_next_eligible_at, cause_class, command_id)
         SELECT gen_random_uuid(), act.activation_id,
                COALESCE((SELECT new_next_eligible_at FROM prev), now()),
                now(), 'WPB_B2_ELIGIBILITY_REWIND', $2
           FROM act
         RETURNING eligibility_event_id",
    )
    .bind(visit)
    .bind(command_id)
    .fetch_optional(&mut *tx)
    .await?;
    if inserted.is_none() {
        tx.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO workflow_responsibility_claim_audit
           (responsibility_id, event, actor, detail)
         VALUES ($1,'eligibility_rewind',$2,'rewound via original dispatch activation')",
    )
    .bind(responsibility_id)
    .bind(actor)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// CP4 原 AC 闭环：仅当原 visit 的激活已闭包（transition 已提交=原 AC 满足）
/// 才允许将义务置 resolved；已取消/归档实例同样自然落入闭包/围栏，不会误关。
pub async fn close_on_ac_satisfied(
    pool: &PgPool,
    responsibility_id: Uuid,
    expected_epoch: i64,
    actor: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let applied: Option<(Uuid,)> = sqlx::query_as(
        "UPDATE workflow_responsibility_records r
            SET status = 'resolved', updated_at = now()
          WHERE r.responsibility_id = $1
            AND r.claim_epoch = $2
            AND r.status = 'open'
            AND r.node_visit_id IS NOT NULL
            AND EXISTS (
              SELECT 1 FROM workflow_activations a
                JOIN workflow_activation_closures c ON c.activation_id = a.activation_id
               WHERE a.node_visit_id = r.node_visit_id
              AND c.closure_reason = 'TRANSITIONED'
            )
        RETURNING r.responsibility_id",
    )
    .bind(responsibility_id)
    .bind(expected_epoch)
    .fetch_optional(&mut *tx)
    .await?;
    if applied.is_none() {
        tx.rollback().await?;
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO workflow_responsibility_claim_audit
           (responsibility_id, event, actor, current_epoch, detail)
         VALUES ($1,'ac_closed',$2,$3,'original AC satisfied (activation closed)')",
    )
    .bind(responsibility_id)
    .bind(actor)
    .bind(expected_epoch)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

async fn audit(
    pool: &PgPool,
    responsibility_id: Uuid,
    event: &str,
    actor: Option<&str>,
    ack_epoch: Option<i64>,
    current_epoch: Option<i64>,
    detail: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO workflow_responsibility_claim_audit
           (responsibility_id, event, actor, ack_epoch, current_epoch, detail)
         VALUES ($1,$2,$3,$4,$5,$6)",
    )
    .bind(responsibility_id)
    .bind(event)
    .bind(actor)
    .bind(ack_epoch)
    .bind(current_epoch)
    .bind(detail)
    .execute(pool)
    .await?;
    Ok(())
}

/// WPBC-L3A T2：官方历史冻结责任行归档（维护命令/管理接口唯一实现）。
///
/// 仅命中「切点前已停涨的历史冻结基线」：status='open' ∧ effect_evidence='effect_unknown'
/// ∧ lease_expires_at IS NULL（B-2 有限租约上线前的存量）∧ claimed_by IS NULL（无认领者）
/// ∧ created_at < cutoff。合规归档 = 置 status='resolved'（表 CHECK 枚举内的终态），
/// 不删除任何行；幂等（二次执行命中 0 行）；dry_run 时只计数不写入。
///
/// 返回 (matched, archived)：dry_run → archived 恒 0；apply → archived == matched。
pub async fn archive_legacy_frozen_responsibilities(
    pool: &PgPool,
    cutoff: chrono::DateTime<chrono::Utc>,
    dry_run: bool,
) -> Result<(i64, i64), sqlx::Error> {
    let mut tx: Transaction<'_, Postgres> = pool.begin().await?;
    let matched: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM workflow_responsibility_records
           WHERE status = 'open'
             AND effect_evidence = 'effect_unknown'
             AND lease_expires_at IS NULL
             AND claimed_by IS NULL
             AND created_at < $1"#,
    )
    .bind(cutoff)
    .fetch_one(&mut *tx)
    .await?;
    if dry_run {
        tx.rollback().await?;
        return Ok((matched, 0));
    }
    let archived: i64 = sqlx::query_scalar(
        r#"WITH updated AS (
             UPDATE workflow_responsibility_records
                SET status = 'resolved', updated_at = now()
              WHERE status = 'open'
                AND effect_evidence = 'effect_unknown'
                AND lease_expires_at IS NULL
                AND claimed_by IS NULL
                AND created_at < $1
              RETURNING responsibility_id)
           SELECT count(*) FROM updated"#,
    )
    .bind(cutoff)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((matched, archived))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_evidence_serde_names_match_contract() {
        for (value, name) in [
            (EffectEvidence::TrustedNotExecuted, "trusted_not_executed"),
            (EffectEvidence::EffectObserved, "effect_observed"),
            (EffectEvidence::EffectUnknown, "effect_unknown"),
            (EffectEvidence::MissingPreconditionOrAuth, "missing_precondition_or_auth"),
        ] {
            assert_eq!(value.as_db(), name);
            assert_eq!(serde_json::to_string(&value).unwrap(), format!("\"{name}\""));
        }
    }
}
