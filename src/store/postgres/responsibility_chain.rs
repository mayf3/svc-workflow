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
    Applied {
        claim_epoch: i64,
    },
    /// 契约：旧 epoch 迟到 ACK 硬拒绝 + `late_ack_rejected` 审计已落盘
    LateRejected {
        ack_epoch: i64,
        current_epoch: i64,
    },
}

/// CP1 失败登记：持久记录原任务身份、执行身份、效果知识、下一责任与唤醒条件。
/// 同一实例的登记串行化，锁后以新快照重新检查开放键。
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

type Tx<'a> = Transaction<'a, Postgres>;

// READ COMMITTED matters here. A waiter must not reuse the statement snapshot
// from before the prior registrant (or command producer) committed.
pub(super) async fn begin_work(pool: &PgPool) -> Result<Tx<'_>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

// Publication scope -> instance -> responsibility -> side effect. The second
// read sees the visit that actually won a concurrent workflow transition.
pub(super) async fn lock_live_instance(
    tx: &mut Tx<'_>,
    instance: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    super::publication::instance(tx, instance).await?;
    let (visit, inactive): (Option<Uuid>, bool) = sqlx::query_as(
        "SELECT current_node_visit_id, cancelled OR archived_at IS NOT NULL
         FROM workflow_instances WHERE workflow_instance_id=$1 FOR UPDATE",
    )
    .bind(instance)
    .fetch_one(&mut **tx)
    .await?;
    if inactive {
        return Ok(None);
    }
    let visit = visit.ok_or(sqlx::Error::RowNotFound)?;
    let terminal: bool = sqlx::query_scalar(
        "SELECT n.node_type='TERMINAL' FROM workflow_node_visits v
         JOIN workflow_node_definitions n ON n.node_id=v.node_id
         WHERE v.workflow_instance_id=$1 AND v.node_visit_id=$2",
    )
    .bind(instance)
    .bind(visit)
    .fetch_one(&mut **tx)
    .await?;
    Ok((!terminal).then_some(visit))
}

pub async fn register_failure(
    pool: &PgPool,
    reg: &ResponsibilityRegistration,
) -> Result<RegisterOutcome, sqlx::Error> {
    if reg.generation.is_some_and(|g| g <= 0) {
        return Err(sqlx::Error::Protocol("generation must be positive".into()));
    }
    if reg.effect_evidence == EffectEvidence::MissingPreconditionOrAuth
        && reg
            .wake_condition
            .as_deref()
            .unwrap_or_default()
            .trim()
            .is_empty()
    {
        return Err(sqlx::Error::Protocol(
            "missing_precondition_or_auth requires wake_condition".into(),
        ));
    }
    if reg.effect_evidence == EffectEvidence::EffectUnknown && reg.wait_reason.trim().is_empty() {
        return Err(sqlx::Error::Protocol(
            "effect_unknown requires wait_reason".into(),
        ));
    }
    let mut tx = begin_work(pool).await?;
    if lock_live_instance(&mut tx, reg.workflow_instance_id)
        .await?
        .is_none()
    {
        tx.rollback().await?;
        return Ok(RegisterOutcome::TerminalNoop);
    }
    // ② 幂等去重：同 (instance, visit, original_op_key, effect_evidence) 且
    //    仍 `open` 的既有记录 —— 幂等返回原记录（同一 attempt 的周期性重登记
    //    不再重复插行）。
    let existing: Option<(
        Uuid,
        String,
        i64,
        Option<String>,
        String,
        String,
        Option<chrono::DateTime<chrono::Utc>>,
    )> = sqlx::query_as(
        r#"SELECT responsibility_id, status, claim_epoch, claimed_by, effect_evidence,
                  original_op_key, lease_expires_at
             FROM workflow_responsibility_records
            WHERE workflow_instance_id = $1
              AND node_visit_id IS NOT DISTINCT FROM $2
              AND original_op_key = $3
              AND effect_evidence = $4
              AND status = 'open'
            ORDER BY created_at DESC, responsibility_id
            LIMIT 1 FOR UPDATE"#,
    )
    .bind(reg.workflow_instance_id)
    .bind(reg.node_visit_id)
    .bind(&reg.original_op_key)
    .bind(reg.effect_evidence.as_db())
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(row) = existing {
        tx.commit().await?;
        return Ok(RegisterOutcome::Existing(map_record(row)));
    }
    let row: (
        Uuid,
        String,
        i64,
        Option<String>,
        String,
        String,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as(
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
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(RegisterOutcome::Inserted(map_record(row)))
}

fn map_record(
    row: (
        Uuid,
        String,
        i64,
        Option<String>,
        String,
        String,
        Option<chrono::DateTime<chrono::Utc>>,
    ),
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

// A registration deadline is not a grant to a holder. The first CAS may
// claim epoch zero immediately. A takeover always requires a dated expiry.
#[derive(Clone, Copy)]
enum Grant {
    Claim(i64),
    Timeout,
}

// Preserve exact whole seconds through SQLx. A grant must have a positive
// finite interval and its deadline must still fit the record's DateTime.
pub(crate) fn lease_interval(seconds: i64) -> Option<sqlx::postgres::types::PgInterval> {
    if seconds <= 0 {
        return None;
    }
    let microseconds = seconds.checked_mul(1_000_000)?;
    chrono::Utc::now().checked_add_signed(chrono::Duration::microseconds(microseconds))?;
    Some(sqlx::postgres::types::PgInterval {
        months: 0,
        days: 0,
        microseconds,
    })
}

async fn grant(
    tx: &mut Tx<'_>,
    id: Uuid,
    actor: &str,
    seconds: i64,
    request: Grant,
    locked_scope: Option<(Uuid, Uuid)>,
) -> Result<Option<i64>, sqlx::Error> {
    let ttl = lease_interval(seconds)
        .ok_or_else(|| sqlx::Error::Protocol("invalid lease_secs".into()))?;
    // Workers already hold the instance and responsibility in that order.
    // Direct grants discover the instance without a row lock, acquire the
    // same fence and recheck the entire binding in the CAS below.
    let (instance, visit) = if let Some(scope) = locked_scope {
        scope
    } else {
        let Some(instance) = sqlx::query_scalar::<_, Uuid>(
            "SELECT workflow_instance_id FROM workflow_responsibility_records WHERE responsibility_id=$1"
        ).bind(id).fetch_optional(&mut **tx).await? else {
            return Ok(None);
        };
        let Some(visit) = lock_live_instance(tx, instance).await? else {
            return Ok(None);
        };
        (instance, visit)
    };
    let (expected, event) = match request {
        Grant::Claim(e) => (Some(e), "claim"),
        Grant::Timeout => (None, "takeover_timeout"),
    };
    let epoch: Option<i64> = sqlx::query_scalar(
        "UPDATE workflow_responsibility_records
            SET claim_epoch = claim_epoch + 1, claimed_by = $3,
                lease_expires_at = clock_timestamp() + $4::interval,
                updated_at = clock_timestamp()
          WHERE responsibility_id = $1 AND status='open'
            AND workflow_instance_id = $5 AND (node_visit_id IS NULL OR node_visit_id = $6)
            AND ($2::bigint IS NULL OR claim_epoch = $2)
            AND (($2::bigint IS NOT NULL AND
                  ((claim_epoch=0 AND claimed_by IS NULL) OR lease_expires_at IS NULL))
                 OR lease_expires_at < now())
        RETURNING claim_epoch",
    )
    .bind(id)
    .bind(expected)
    .bind(actor)
    .bind(ttl)
    .bind(instance)
    .bind(visit)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(e) = epoch {
        audit(tx, id, event, actor, Some(e - 1), e, None).await?;
    }
    Ok(epoch)
}

pub async fn claim(
    pool: &PgPool,
    responsibility_id: Uuid,
    expected_epoch: i64,
    actor: &str,
    lease_secs: i64,
) -> Result<ClaimOutcome, sqlx::Error> {
    let mut tx = begin_work(pool).await?;
    let result = match grant(
        &mut tx,
        responsibility_id,
        actor,
        lease_secs,
        Grant::Claim(expected_epoch),
        None,
    )
    .await?
    {
        Some(claim_epoch) => ClaimOutcome::Won { claim_epoch },
        None => {
            let current_epoch=sqlx::query_scalar("SELECT claim_epoch FROM workflow_responsibility_records WHERE responsibility_id=$1")
                .bind(responsibility_id).fetch_optional(&mut *tx).await?.unwrap_or(-1);
            ClaimOutcome::Lost { current_epoch }
        }
    };
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn takeover_in(
    tx: &mut Tx<'_>,
    scope: (Uuid, Uuid),
    id: Uuid,
    actor: &str,
    seconds: i64,
) -> Result<Option<i64>, sqlx::Error> {
    grant(tx, id, actor, seconds, Grant::Timeout, Some(scope)).await
}

pub async fn take_over_timeout(
    pool: &PgPool,
    responsibility_id: Uuid,
    actor: &str,
    lease_secs: i64,
) -> Result<Option<i64>, sqlx::Error> {
    let mut tx = begin_work(pool).await?;
    let epoch = grant(
        &mut tx,
        responsibility_id,
        actor,
        lease_secs,
        Grant::Timeout,
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(epoch)
}

// A stale epoch has precedence over actor mismatch. Both are refusals and
// use the existing closed audit vocabulary, with distinct diagnostic detail.
pub async fn acknowledge(
    pool: &PgPool,
    responsibility_id: Uuid,
    ack_epoch: i64,
    actor: &str,
) -> Result<AckOutcome, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let (current_epoch, status, holder): (i64, String, Option<String>) = sqlx::query_as(
        "SELECT claim_epoch,status,claimed_by FROM workflow_responsibility_records
          WHERE responsibility_id=$1 FOR UPDATE",
    )
    .bind(responsibility_id)
    .fetch_one(&mut *tx)
    .await?;
    let rejection = if ack_epoch != current_epoch || status != "open" {
        Some("stale epoch or non-open status")
    } else if holder.as_deref() != Some(actor) {
        Some("claimed_by != actor")
    } else {
        None
    };
    let (event, outcome) = if rejection.is_some() {
        (
            "late_ack_rejected",
            AckOutcome::LateRejected {
                ack_epoch,
                current_epoch,
            },
        )
    } else {
        sqlx::query("UPDATE workflow_responsibility_records SET status='resolved',updated_at=clock_timestamp() WHERE responsibility_id=$1")
            .bind(responsibility_id).execute(&mut *tx).await?;
        (
            "ack",
            AckOutcome::Applied {
                claim_epoch: current_epoch,
            },
        )
    };
    audit(
        &mut tx,
        responsibility_id,
        event,
        actor,
        Some(ack_epoch),
        current_epoch,
        rejection,
    )
    .await?;
    tx.commit().await?;
    Ok(outcome)
}

// RFC 9562 UUIDv5 for FRC-006 command identity only. Reuse the sha1 crate
// already in the lockfile. uuid::Builder sets the standard variant/version.
fn uuid_v5(namespace: Uuid, name: &[u8]) -> Uuid {
    use sha1::{Digest, Sha1};
    let hash = Sha1::new()
        .chain_update(namespace.as_bytes())
        .chain_update(name)
        .finalize();
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&hash[..16]);
    uuid::Builder::from_sha1_bytes(bytes).into_uuid()
}

fn rewind_command(id: Uuid, epoch: i64) -> Uuid {
    const NAMESPACE: Uuid = Uuid::from_u128(0x1f1cb8fe_45b3_4ae5_bb0c_54af816168d8);
    uuid_v5(NAMESPACE, format!("{id}:{epoch}").as_bytes())
}

pub async fn rewind_original_eligibility(
    pool: &PgPool,
    responsibility_id: Uuid,
    actor: &str,
    command_id: Uuid,
) -> Result<bool, sqlx::Error> {
    rewind_with_command(pool, responsibility_id, actor, Some(command_id)).await
}

pub(crate) async fn rewind_with_command(
    pool: &PgPool,
    id: Uuid,
    actor: &str,
    command: Option<Uuid>,
) -> Result<bool, sqlx::Error> {
    let mut tx = begin_work(pool).await?;
    let instance:Uuid=sqlx::query_scalar("SELECT workflow_instance_id FROM workflow_responsibility_records WHERE responsibility_id=$1")
        .bind(id).fetch_one(&mut *tx).await?;
    let Some(visit) = lock_live_instance(&mut tx, instance).await? else {
        tx.rollback().await?;
        return Ok(false);
    };
    let outcome = rewind_locked(&mut tx, instance, visit, id, actor, command).await?;
    tx.commit().await?;
    Ok(!matches!(outcome, Rewind::Denied))
}

pub(super) enum Rewind {
    Applied,
    Replayed,
    Denied,
}

// When the worker calls this, grant, rewind and both audits share one commit.
// The HTTP fallback also derives its epoch only after locking the same record.
pub(super) async fn rewind_locked(
    tx: &mut Tx<'_>,
    instance: Uuid,
    visit: Uuid,
    id: Uuid,
    actor: &str,
    command: Option<Uuid>,
) -> Result<Rewind, sqlx::Error> {
    let binding:Option<(Uuid,i64)>=sqlx::query_as(
        "SELECT a.activation_id,r.claim_epoch
           FROM workflow_responsibility_records r
           JOIN workflow_activations a USING (workflow_instance_id,node_visit_id)
          WHERE r.responsibility_id=$1 AND r.workflow_instance_id=$2 AND r.node_visit_id=$3
            AND r.status='open' AND r.effect_evidence='trusted_not_executed'
            AND a.activation_kind='DISPATCH_INTENT'
            AND (r.dispatch_intent_id IS NULL OR r.dispatch_intent_id=a.activation_id)
            AND NOT EXISTS (SELECT FROM workflow_activation_closures c WHERE c.activation_id=a.activation_id)
          FOR UPDATE OF r")
        .bind(id).bind(instance).bind(visit).fetch_optional(&mut **tx).await?;
    let Some((activation, epoch)) = binding else {
        return Ok(Rewind::Denied);
    };
    let cmd = command.unwrap_or_else(|| rewind_command(id, epoch));
    let prior: Option<bool> = sqlx::query_scalar(
        "SELECT bool_and(cause_class='WPB_B2_ELIGIBILITY_REWIND')
           FROM workflow_dispatch_eligibility_events WHERE activation_id=$1 AND command_id=$2",
    )
    .bind(activation)
    .bind(cmd)
    .fetch_one(&mut **tx)
    .await?;
    if let Some(same) = prior {
        return Ok(if same {
            Rewind::Replayed
        } else {
            Rewind::Denied
        });
    }
    if !super::custody::spend(
        tx,
        instance,
        visit,
        super::custody::Recovery::Rewind { activation },
    )
    .await?
    {
        return Ok(Rewind::Denied);
    }
    // ACC-FRC-006 records one command fact even for an already-due intent.
    // CTR-DKC-004 keeps its feed key unchanged. Only a later deadline can
    // move earlier. Sample the event time once, separately from that key.
    sqlx::query(
        "WITH effective AS (
           SELECT a.activation_id, clock_timestamp() AS recorded_at,
                  COALESCE((SELECT e.new_next_eligible_at
                              FROM workflow_dispatch_eligibility_events e
                             WHERE e.activation_id=a.activation_id
                             ORDER BY e.created_at DESC,e.eligibility_event_id DESC LIMIT 1),
                           a.initial_next_eligible_at) AS previous_due
             FROM workflow_activations a WHERE a.activation_id=$1
         )
         INSERT INTO workflow_dispatch_eligibility_events
           (eligibility_event_id,activation_id,previous_next_eligible_at,
            new_next_eligible_at,cause_class,command_id,created_at)
         SELECT gen_random_uuid(),activation_id,previous_due,
                LEAST(previous_due,recorded_at),'WPB_B2_ELIGIBILITY_REWIND',$2,recorded_at
           FROM effective",
    )
    .bind(activation)
    .bind(cmd)
    .execute(&mut **tx)
    .await?;
    audit(
        tx,
        id,
        "eligibility_rewind",
        actor,
        None,
        epoch,
        Some("rewound via original dispatch activation"),
    )
    .await?;
    Ok(Rewind::Applied)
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
               WHERE a.workflow_instance_id = r.workflow_instance_id
                 AND a.node_visit_id = r.node_visit_id
                 AND (r.dispatch_intent_id IS NULL OR a.activation_id = r.dispatch_intent_id)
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
    audit(
        &mut tx,
        responsibility_id,
        "ac_closed",
        actor,
        None,
        expected_epoch,
        Some("original AC satisfied (activation closed)"),
    )
    .await?;
    tx.commit().await?;
    Ok(true)
}

async fn audit(
    tx: &mut Tx<'_>,
    responsibility_id: Uuid,
    event: &str,
    actor: &str,
    ack_epoch: Option<i64>,
    current_epoch: i64,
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
    .execute(&mut **tx)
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
    fn uuid_v5_dns_and_frc_vectors() {
        assert_eq!(
            uuid_v5(Uuid::NAMESPACE_DNS, b"www.widgets.com").to_string(),
            "21f7f8de-8051-5b89-8680-0195ef798b6a"
        );
        assert_eq!(
            rewind_command(Uuid::nil(), 42).to_string(),
            "f423ac6e-1287-58b3-b4e6-33d81345ed08"
        );
    }

    #[test]
    fn effect_evidence_serde_names_match_contract() {
        for (value, name) in [
            (EffectEvidence::TrustedNotExecuted, "trusted_not_executed"),
            (EffectEvidence::EffectObserved, "effect_observed"),
            (EffectEvidence::EffectUnknown, "effect_unknown"),
            (
                EffectEvidence::MissingPreconditionOrAuth,
                "missing_precondition_or_auth",
            ),
        ] {
            assert_eq!(value.as_db(), name);
            assert_eq!(
                serde_json::to_string(&value).unwrap(),
                format!("\"{name}\"")
            );
        }
    }
}
