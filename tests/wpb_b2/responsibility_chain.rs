//! WPB-B2（阶段 1.3）Rust 侧：Lean 基准全量对拍 + 真实 PG 责任链闭环。
//!
//! 差分基准：tests/fixtures/wpb-decision-table-v1.json（16 决策行 + 7 租约仲裁行）
//! 与 wpb-traces-v1.json（4 条 B-2 对抗轨迹），逐字节固化自阶段 0B 导出，
//! SHA256 前 16 钉扎（073aeac1e29981bb / 0e53579ec2cde9fb），1 条不符即红。
//!
//! 真实 PG：全部断言落在真实表（migrations 全链，含 0033_wpb_responsibility_chain）；
//! 无任何 Mock Schema 旁路。本模块挂在 28_visit_activation_v1 套件下以复用其
//! 真实播种助手（与 wake_receipts 同型）。

use super::*;

use serde_json::Value;
use svc_workflow::application::workflow_instance::responsibility_decision::{
    ack, claim_on, decide, take_over_on_timeout, Action, Evidence, RState, Rec,
};
use svc_workflow::store::postgres::responsibility_chain::{
    self, AckOutcome, ClaimOutcome, EffectEvidence, ResponsibilityRegistration,
};

const TABLE_SHA16: &str = "073aeac1e29981bb";
const TRACES_SHA16: &str = "0e53579ec2cde9fb";

fn fixture_json(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&path).expect("fixture readable");
    // SHA 钉扎：固化副本必须与阶段 0B 导出源同源。
    let sha = sha256_16(&bytes);
    match name {
        "wpb-decision-table-v1.json" => assert_eq!(sha, TABLE_SHA16, "decision table fixture drifted"),
        "wpb-traces-v1.json" => assert_eq!(sha, TRACES_SHA16, "traces fixture drifted"),
        _ => unreachable!(),
    }
    serde_json::from_slice(&bytes).expect("fixture parses")
}

fn sha256_16(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn evidence_from(name: &str) -> Evidence {
    match name {
        "trusted_not_executed" => Evidence::TrustedNotExecuted,
        "effect_observed" => Evidence::EffectObserved,
        "effect_unknown" => Evidence::EffectUnknown,
        "missing_precondition_or_auth" => Evidence::MissingPreconditionOrAuth,
        other => panic!("unknown evidence {other}"),
    }
}

fn state_from(name: &str) -> RState {
    match name {
        "pending" => RState::Pending,
        "claimed" => RState::Claimed,
        "acked" => RState::Acked,
        "waitingExternal" => RState::WaitingExternal,
        "reconciling" => RState::Reconciling,
        "closed" => RState::Closed,
        other => panic!("unknown state {other}"),
    }
}

// ── 16 行决策真值表差分（1 条不符即红灯） ─────────────────────────────
#[test]
fn wpb_b2_decision_table_16_rows_match_lean_baseline() {
    let table = fixture_json("wpb-decision-table-v1.json");
    let rows = table["decisionTable"].as_array().expect("decisionTable array");
    assert_eq!(rows.len(), 16, "16-row full coverage");
    for row in rows {
        let rec = Rec {
            state: RState::Claimed,
            claim_epoch: 7,
            ac_satisfied: row["acSatisfied"].as_bool().unwrap(),
            responsible: row["responsible"].as_bool().unwrap(),
        };
        let action = decide(rec, evidence_from(row["evidence"].as_str().unwrap()));
        assert_eq!(action.as_contract(), row["action"].as_str().unwrap(),
            "row mismatch: {row}");
    }
    // I3a 形状禁令：仅 trusted_not_executed 可出现 redispatch 行
    let redispatch_rows = rows.iter().filter(|r| r["action"] == "redispatch_original_key");
    for row in redispatch_rows {
        assert_eq!(row["evidence"], "trusted_not_executed");
    }
}

// ── 7 行租约仲裁表差分（1 条不符即红灯） ─────────────────────────────
#[test]
fn wpb_b2_lease_arbitration_7_rows_match_lean_baseline() {
    let table = fixture_json("wpb-decision-table-v1.json");
    let rows = table["leaseArbitration"].as_array().expect("leaseArbitration array");
    assert_eq!(rows.len(), 7);
    for row in rows {
        let record_epoch = row["recordEpoch"].as_u64().expect("recordEpoch");
        match row["op"].as_str().unwrap() {
            "ack" => {
                let base = Rec { state: RState::Claimed, claim_epoch: record_epoch, ac_satisfied: false, responsible: false };
                let accepted = ack(base, row["ackEpoch"].as_u64().unwrap()).is_some();
                assert_eq!(accepted, row["accepted"].as_bool().unwrap(), "ack row mismatch: {row}");
            }
            "takeOverOnTimeout" => {
                let base = Rec { state: state_from(row["state"].as_str().unwrap()), claim_epoch: record_epoch, ac_satisfied: false, responsible: false };
                let taken = take_over_on_timeout(base);
                assert_eq!(taken.is_some(), row["accepted"].as_bool().unwrap(), "takeover row mismatch: {row}");
                if let Some(rec) = taken {
                    assert_eq!(serde_json::json!(rec.claim_epoch), row["newEpoch"], "newEpoch mismatch: {row}");
                }
            }
            other => panic!("unknown lease op {other}"),
        }
    }
}

// ── 4 条 B-2 对抗轨迹差分（epoch/verdict 全部取自 steps，篡改即红） ─────
fn scenario<'a>(traces: &'a Value, name: &str) -> &'a Value {
    traces["adversarialTraces"].as_array().expect("traces array").iter()
        .find(|s| s["scenario"] == name)
        .unwrap_or_else(|| panic!("trace {name} present in baseline"))
}

fn num(step: &Value, key: &str) -> u64 {
    step[key].as_u64().unwrap_or_else(|| panic!("step field {key} numeric: {step}"))
}

#[test]
fn wpb_b2_four_adversarial_traces_drive_the_kernel_from_steps() {
    let traces = fixture_json("wpb-traces-v1.json");

    // ① ACK 后崩溃重入：epoch 直接取自 steps
    let t1 = scenario(&traces, "ack_then_consumer_crash_reentry");
    let steps1 = t1["steps"].as_array().unwrap();
    let claim_step = steps1.iter().find(|s| s["op"] == "claim").expect("claim step");
    let take_step = steps1.iter().find(|s| s["op"] == "takeOverOnTimeout").expect("takeover step");
    let c1 = claim_on(Rec { state: RState::Pending, claim_epoch: num(claim_step, "epochBefore"), ac_satisfied: false, responsible: false }).expect("claim");
    assert_eq!(c1.claim_epoch, num(claim_step, "epochAfter"), "claim epoch driven by trace step");
    let taken = take_over_on_timeout(Rec { claim_epoch: num(take_step, "epochBefore"), ..c1 }).expect("timeout takeover");
    assert_eq!(taken.claim_epoch, num(take_step, "epochAfter"), "takeover epoch driven by trace step");
    assert_eq!(taken.state, RState::Claimed, "takeover = responsibility transfer only");

    // ② 双消费者 claimOn：won/rejected 步骤驱动
    let t2 = scenario(&traces, "double_consumer_race");
    let steps2 = t2["steps"].as_array().unwrap();
    let won = steps2.iter().find(|s| s["op"] == "claimOn" && s["result"] == "won").expect("won step");
    let rejected = steps2.iter().find(|s| s["op"] == "claimOn" && s["result"] == "rejected").expect("rejected step");
    let won_rec = claim_on(Rec { state: RState::Pending, claim_epoch: num(won, "claimEpochAfter") - 1, ac_satisfied: false, responsible: false }).expect("winner");
    assert_eq!(won_rec.claim_epoch, num(won, "claimEpochAfter"));
    assert_eq!(claim_on(won_rec), None, "second consumer rejected per trace step: {rejected}");

    // ③ 旧 epoch 迟到 ACK：ackEpoch/recordEpoch/result 取自 steps
    let t3 = scenario(&traces, "late_ack_stale_epoch");
    let ack_step = t3["steps"].as_array().unwrap().iter().find(|s| s["op"] == "ack").expect("ack step");
    let applied = ack(Rec { state: RState::Claimed, claim_epoch: num(ack_step, "recordEpoch"), ac_satisfied: false, responsible: false }, num(ack_step, "ackEpoch"));
    assert_eq!(applied.is_none(), ack_step["result"] == "rejected", "stale ack verdict driven by trace step");

    // ④ UNKNOWN 换键重发被阻断：evidence/action 取自 steps
    let t4 = scenario(&traces, "unknown_attempt_redispatch");
    let decide_step = t4["steps"].as_array().unwrap().iter().find(|s| s["op"] == "decide").expect("decide step");
    let action = decide(Rec { state: RState::Acked, claim_epoch: 3, ac_satisfied: false, responsible: false },
        evidence_from(decide_step["evidence"].as_str().unwrap()));
    assert_eq!(action.as_contract(), decide_step["action"].as_str().unwrap(), "kernel action driven by trace step");
    assert_ne!(action, Action::RedispatchOriginalKey);
}

// ── 真实 PG：责任链闭环（隔离 scratch 库，迁移全链） ───────────────────
async fn chain_fixture() -> (sqlx::PgPool, uuid::Uuid) {
    let pool = common::create_pool().await;
    let (_owner, domain) = common::seed_principal_domain_with_owner(&pool).await;
    // 与 wake_receipts 同型：复用 28 父模块的真实播种助手
    let creator = seed_agent(&pool).await;
    seed_domain_member(&pool, domain, creator).await;
    let definition = seed_v1_definition(&pool, domain, creator).await;
    let (instance, _visit, _version) = create_v1_instance(&pool, creator, domain, definition.0).await;
    (pool, instance)
}

fn registration(instance: uuid::Uuid, visit: uuid::Uuid, evidence: EffectEvidence) -> ResponsibilityRegistration {
    ResponsibilityRegistration {
        workflow_instance_id: instance,
        node_visit_id: Some(visit),
        dispatch_intent_id: None,
        attempt_id: Some("wfeat-b2-0000000000000001".into()),
        generation: Some(1),
        recovery_owner_role: "domain_owner".into(),
        wait_reason: "WPB_B2_TEST".into(),
        effect_evidence: evidence,
        wake_event_id: None,
        wake_condition: Some("external_condition".into()).filter(|_| evidence == EffectEvidence::MissingPreconditionOrAuth),
        original_op_key: "op:wpb-b2:original".into(),
        next_eligible_at: None,
    }
}

#[tokio::test]
async fn wpb_b2_pg_concurrent_claim_exactly_one_wins() {
    let (pool, instance) = chain_fixture().await;
    // visit 不参与 claim，注册时以 None 简化（claim 只依赖 epoch/status）
    let mut reg = registration(instance, uuid::Uuid::nil(), EffectEvidence::EffectUnknown);
    reg.node_visit_id = None;
    let record = match responsibility_chain::register_failure(&pool, &reg).await.expect("registered") {
        responsibility_chain::RegisterOutcome::Inserted(r) => r,
        other => panic!("expected Inserted, got {other:?}"),
    };
    let pool2 = pool.clone();
    let id = record.responsibility_id;
    let (a, b) = tokio::join!(
        responsibility_chain::claim(&pool, id, 0, "consumer-A", 30),
        responsibility_chain::claim(&pool2, id, 0, "consumer-B", 30),
    );
    let a = a.expect("claim A");
    let b = b.expect("claim B");
    let wins = [a.clone(), b.clone()].iter().filter(|o| matches!(o, ClaimOutcome::Won { claim_epoch: 1 })).count();
    assert_eq!(wins, 1, "exactly one winner (got {a:?} / {b:?})");
}

#[tokio::test]
async fn wpb_b2_pg_late_ack_rejected_with_audit_and_takeover() {
    let (pool, instance) = chain_fixture().await;
    let mut reg = registration(instance, uuid::Uuid::nil(), EffectEvidence::EffectUnknown);
    reg.node_visit_id = None;
    let record = match responsibility_chain::register_failure(&pool, &reg).await.expect("registered") {
        responsibility_chain::RegisterOutcome::Inserted(r) => r,
        other => panic!("expected Inserted, got {other:?}"),
    };
    let id = record.responsibility_id;
    responsibility_chain::claim(&pool, id, 0, "consumer-A", 30).await.expect("claim");
    // 模拟租约到期后接管（epoch 1→2，仅责任转移）
    sqlx::query("UPDATE workflow_responsibility_records SET lease_expires_at = now() - interval '1 second' WHERE responsibility_id=$1")
        .bind(id).execute(&pool).await.expect("expire lease");
    let epoch = responsibility_chain::take_over_timeout(&pool, id, "consumer-B", 30).await.expect("takeover");
    assert_eq!(epoch, Some(2));
    // 旧 epoch(1) 迟到 ACK → 硬拒绝 + 审计
    let late = responsibility_chain::acknowledge(&pool, id, 1, "consumer-A").await.expect("late ack");
    assert_eq!(late, AckOutcome::LateRejected { ack_epoch: 1, current_epoch: 2 });
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_responsibility_claim_audit WHERE responsibility_id=$1 AND event='late_ack_rejected'",
    ).bind(id).fetch_one(&pool).await.unwrap();
    assert_eq!(audit_count, 1, "late_ack_rejected audited");
    // 当前 epoch ACK 生效
    let applied = responsibility_chain::acknowledge(&pool, id, 2, "consumer-B").await.expect("ack");
    assert_eq!(applied, AckOutcome::Applied { claim_epoch: 2 });
    let status: String = sqlx::query_scalar("SELECT status FROM workflow_responsibility_records WHERE responsibility_id=$1")
        .bind(id).fetch_one(&pool).await.unwrap();
    assert_eq!(status, "resolved");
}

#[tokio::test]
async fn wpb_b2_pg_crash_takeover_zero_duplicate_effect_and_original_ac_close() {
    let (pool, instance) = chain_fixture().await;
    // 真实 visit 用于 CP4 闭环
    let visit: uuid::Uuid = sqlx::query_scalar(
        "SELECT node_visit_id FROM workflow_activations WHERE workflow_instance_id=$1 AND activation_kind='DISPATCH_INTENT'",
    ).bind(instance).fetch_one(&pool).await.expect("dispatch activation");
    let reg = registration(instance, visit, EffectEvidence::EffectUnknown);
    let record = match responsibility_chain::register_failure(&pool, &reg).await.expect("registered") {
        responsibility_chain::RegisterOutcome::Inserted(r) => r,
        other => panic!("expected Inserted, got {other:?}"),
    };
    let id = record.responsibility_id;
    let eligibility_before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_dispatch_eligibility_events e JOIN workflow_activations a USING (activation_id) WHERE a.workflow_instance_id=$1",
    ).bind(instance).fetch_one(&pool).await.unwrap();
    // 认领 → 消费者“崩溃”（不 ACK）→ 租约到期 → 接管（仅责任转移）
    responsibility_chain::claim(&pool, id, 0, "consumer-A", 30).await.expect("claim");
    sqlx::query("UPDATE workflow_responsibility_records SET lease_expires_at = now() - interval '1 second' WHERE responsibility_id=$1")
        .bind(id).execute(&pool).await.expect("expire lease");
    assert_eq!(responsibility_chain::take_over_timeout(&pool, id, "consumer-B", 30).await.unwrap(), Some(2));
    // effect_unknown：严禁资格回卷（零重发路径）——回卷请求必须被拒且不产生 eligibility 事件
    let rewound = responsibility_chain::rewind_original_eligibility(&pool, id, "consumer-B", uuid::Uuid::new_v4()).await.expect("rewind probe");
    assert!(!rewound, "effect_unknown must not rewind eligibility (no key-change resend)");
    let eligibility_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM workflow_dispatch_eligibility_events e JOIN workflow_activations a USING (activation_id) WHERE a.workflow_instance_id=$1",
    ).bind(instance).fetch_one(&pool).await.unwrap();
    assert_eq!(eligibility_after, eligibility_before, "zero duplicate dispatch evidence");
    // 原 AC 满足前：关闭必须被拒
    assert!(!responsibility_chain::close_on_ac_satisfied(&pool, id, 2, "consumer-B").await.unwrap());
    // 原 AC 满足（activation closure 落库，真实表）→ 允许关闭原义务
    sqlx::query(
        "INSERT INTO workflow_activation_closures (activation_id, closed_at, closure_reason, command_id)
         SELECT activation_id, now(), 'TRANSITIONED', $2 FROM workflow_activations WHERE node_visit_id=$1",
    ).bind(visit).bind(uuid::Uuid::new_v4()).execute(&pool).await.expect("closure fixture");
    assert!(responsibility_chain::close_on_ac_satisfied(&pool, id, 2, "consumer-B").await.unwrap(), "original AC satisfied closes responsibility");
    let status: String = sqlx::query_scalar("SELECT status FROM workflow_responsibility_records WHERE responsibility_id=$1")
        .bind(id).fetch_one(&pool).await.unwrap();
    assert_eq!(status, "resolved");
}

#[tokio::test]
async fn wpb_b2_pg_trusted_rewind_allowed_unknown_and_observed_denied() {
    let (pool, instance) = chain_fixture().await;
    let visit: uuid::Uuid = sqlx::query_scalar(
        "SELECT node_visit_id FROM workflow_activations WHERE workflow_instance_id=$1 AND activation_kind='DISPATCH_INTENT'",
    ).bind(instance).fetch_one(&pool).await.expect("dispatch activation");
    // Prove the positive case without silently overriding contradictory
    // evidence for the very same operation below.
    let (clean, other) = chain_fixture().await;
    let active = sqlx::query_scalar(
        "SELECT node_visit_id FROM workflow_activations WHERE workflow_instance_id=$1",
    ).bind(other).fetch_one(&clean).await.unwrap();
    let reg = registration(other, active, EffectEvidence::TrustedNotExecuted);
    let responsibility_chain::RegisterOutcome::Inserted(trusted) =
        responsibility_chain::register_failure(&clean, &reg).await.unwrap() else { panic!() };
    assert!(responsibility_chain::rewind_original_eligibility(
        &clean, trusted.responsibility_id, "test", uuid::Uuid::new_v4()
    ).await.unwrap());

    for (evidence, expected) in [
        (EffectEvidence::EffectObserved, false),
        (EffectEvidence::EffectUnknown, false),
        (EffectEvidence::MissingPreconditionOrAuth, false),
        // CTR-CD-002: this same Visit and logical operation is already
        // observed, unknown and blocked. The later claim cannot erase that.
        (EffectEvidence::TrustedNotExecuted, false),
    ] {
        let reg = registration(instance, visit, evidence);
        let record = match responsibility_chain::register_failure(&pool, &reg).await.expect("registered") {
        responsibility_chain::RegisterOutcome::Inserted(r) => r,
        other => panic!("expected Inserted, got {other:?}"),
    };
        let rewound = responsibility_chain::rewind_original_eligibility(&pool, record.responsibility_id, "test", uuid::Uuid::new_v4()).await.expect("rewind");
        assert_eq!(rewound, expected, "evidence {evidence:?} rewind expectation");
    }
    // missing_precondition_or_auth 缺 wake_condition → 应用层拒绝（契约）
    let mut bad = registration(instance, visit, EffectEvidence::MissingPreconditionOrAuth);
    bad.wake_condition = None;
    assert!(responsibility_chain::register_failure(&pool, &bad).await.is_err());
}

#[tokio::test]
async fn wpb_b2_pg_archived_and_cancelled_instances_are_hard_fenced() {
    let (pool, instance) = chain_fixture().await;
    let visit: uuid::Uuid = sqlx::query_scalar(
        "SELECT node_visit_id FROM workflow_activations WHERE workflow_instance_id=$1 AND activation_kind='DISPATCH_INTENT'",
    ).bind(instance).fetch_one(&pool).await.expect("dispatch activation");
    // 58 归档同态样本：实例已归档 → trusted 回卷必须被硬围栏拒绝
    let reg = registration(instance, visit, EffectEvidence::TrustedNotExecuted);
    let record = match responsibility_chain::register_failure(&pool, &reg).await.expect("registered") {
        responsibility_chain::RegisterOutcome::Inserted(r) => r,
        other => panic!("expected Inserted, got {other:?}"),
    };
    sqlx::query("UPDATE workflow_instances SET archived_at = now() WHERE workflow_instance_id=$1")
        .bind(instance).execute(&pool).await.expect("archive fixture");
    assert!(!responsibility_chain::rewind_original_eligibility(&pool, record.responsibility_id, "test", uuid::Uuid::new_v4()).await.expect("fenced rewind"),
        "archived instance never wakes");
    // cancelled 同态
    sqlx::query("UPDATE workflow_instances SET archived_at = NULL, cancelled = TRUE WHERE workflow_instance_id=$1")
        .bind(instance).execute(&pool).await.expect("cancel fixture");
    assert!(!responsibility_chain::rewind_original_eligibility(&pool, record.responsibility_id, "test", uuid::Uuid::new_v4()).await.expect("fenced rewind2"),
        "cancelled instance never wakes");
}

#[path = "recovery_postgres.rs"]
mod recovery_postgres;
