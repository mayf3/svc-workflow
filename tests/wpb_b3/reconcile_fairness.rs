//! WPB-B3（阶段 1.4）公平调度 GREEN 验证（挂 46 套件复用真实播种）：
//!   - Lean 轨迹 #5（第 65 项调度）steps 驱动对拍（SHA 钉扎，篡改即红）；
//!   - 真实 PG：错误分类 + 有界退避落库；keyset 选择使第 65 项在有界轮次内被调度；
//!   - 退避只改调度时机（reconcile_* 列），绝不改写业务状态（state 恒 PENDING）。

use super::*;

use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use svc_workflow::application::workflow_instance::reconcile_fairness::{
    backoff_ms, classify_reconcile_error, fair_visit_within, fixed_window_visits, ReconcileErrorClass,
};
use svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::OwnerError;
use svc_workflow::store::postgres::workflow_instance_repository::owner_obligation::reconcile::{
    load_scan_cursor, notice_reconcile_failure, save_scan_cursor, select_pending_ids_page,
};
use uuid::Uuid;

const TRACES_SHA16: &str = "0e53579ec2cde9fb";

fn traces() -> serde_json::Value {
    let path = format!("{}/tests/fixtures/wpb-traces-v1.json", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&path).expect("fixtures readable");
    let digest = Sha256::digest(&bytes);
    let sha: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    assert_eq!(sha, TRACES_SHA16, "traces fixture drifted (stage-0B baseline)");
    serde_json::from_slice(&bytes).expect("fixtures parse")
}

// ── 轨迹 #5：第 65 项调度（steps 驱动，篡改 steps 即红） ────────────────
#[test]
fn wpb_b3_trace5_item65_scheduling_from_steps() {
    let traces = traces();
    let trace = traces["adversarialTraces"].as_array().unwrap().iter()
        .find(|s| s["scenario"] == "item65_scheduling")
        .expect("trace #5 present in stage-0B baseline");
    let steps = trace["steps"].as_array().unwrap();
    let enqueue = steps.iter().find(|s| s["op"] == "enqueue").expect("enqueue step");
    let count = enqueue["count"].as_u64().unwrap() as usize;
    assert_eq!(count, 65);
    let fixed = steps.iter().find(|s| s["op"] == "scan" && s["shape"] == "fixed64").expect("fixed64 step");
    let visible = fixed["item65Visible"].as_bool().unwrap();
    // 反需求形状（N3）：固定前 64 窗口对第 65 项不可见——形状函数必须复现该判定
    assert_eq!(fixed_window_visits(count - 1, 64), visible, "fixed-window shape driven by trace step");
    assert!(!visible, "trace asserts item 65 invisible under fixed64");
    // 公平 keyset（I4）：第 65 项在退避界内可达
    let fair = steps.iter().find(|s| s["op"] == "scan" && s["shape"] == "fairKeyset").expect("fairKeyset step");
    assert!(fair["bound"].as_str().unwrap().contains("fair_visits_within_backoff"));
    assert!(fair_visit_within(count - 1, count, 1), "fair keyset reaches item 65 within backoff bound");
}

// ── 真实 PG 夹具：65 条 PENDING 真实意图（每 case 一条，确定性创建序） ────
async fn seed_65_pending(p: &PgPool) -> (Uuid, Vec<Uuid>) {
    let (owner, domain, pm, source, _, _) = policy_fixture(p).await;
    publish(p, owner, source, Some(pm), "source").await.unwrap();
    let mut ids = Vec::new();
    for _ in 0..65 {
        let s = create(p, owner, domain, source, json!({"ownerIntakeContext": {}, "ownerReviewContext": {}}))
            .await
            .unwrap();
        let c = request(p, owner, s.workflow_instance_id, s.current_node_visit_id).await;
        let id: Uuid = sqlx::query_scalar(
            "SELECT intent_id FROM workflow_owner_obligation_intents WHERE case_id=$1 AND kind='INTAKE' AND state='PENDING'",
        )
        .bind(c.assistance_case_id)
        .fetch_one(p)
        .await
        .unwrap();
        ids.push(id);
    }
    // 第 65 项 = 基线排序（created_at,intent_id）下窗口外的第一项（对并列稳健）
    let _last: Uuid = sqlx::query_scalar(
        "SELECT intent_id FROM workflow_owner_obligation_intents
          WHERE kind IN ('INTAKE','REVIEW') AND state='PENDING'
          ORDER BY created_at,intent_id OFFSET 64 LIMIT 1",
    )
    .fetch_one(p)
    .await
    .unwrap();
    (owner, ids)
}

// ── GREEN：分类退避落库 + keyset 选择使第 65 项有界可达 ────────────────
#[tokio::test]
async fn wpb_b3_fair_selection_reaches_item_65_with_bounded_rounds() {
    let p = pool().await;
    let (_owner, ids) = seed_65_pending(&p).await;
    let last: Uuid = sqlx::query_scalar(
        "SELECT intent_id FROM workflow_owner_obligation_intents
          WHERE kind IN ('INTAKE','REVIEW') AND state='PENDING'
          ORDER BY created_at,intent_id OFFSET 64 LIMIT 1",
    )
    .fetch_one(&p)
    .await
    .unwrap();

    // 初始：keyset 首页 = 前 64（第 65 项尚未进入窗口）
    let page0 = select_pending_ids_page(&p, None).await.expect("page0");
    assert_eq!(page0.len(), 64);
    assert!(!page0.iter().any(|(_, id)| *id == last), "item 65 not in first window");

    // 头部 64 项持续失败（确定性毒丸类 409）→ 真实分类退避落库
    for (_, id) in &page0 {
        notice_reconcile_failure(&p, *id, &OwnerError::new(409, "deterministic_conflict")).await.expect("backoff");
    }
    // 落库准确性：error_class = permanent，attempt_count ≥ 1，next_eligible_at > now()
    let (class, attempts, eligible): (String, i32, bool) = sqlx::query_as(
        "SELECT reconcile_error_class, reconcile_attempt_count, COALESCE(reconcile_next_eligible_at > now(), false)
           FROM workflow_owner_obligation_intents WHERE intent_id = $1",
    )
    .bind(page0[0].1)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(class, "permanent");
    assert!(attempts >= 1);
    assert!(eligible, "poison-class backoff pushed next_eligible_at into the future");
    // 退避不改变业务状态（证据/claim 语义零触碰）
    let state: String = sqlx::query_scalar("SELECT state FROM workflow_owner_obligation_intents WHERE intent_id=$1")
        .bind(page0[0].1).fetch_one(&p).await.unwrap();
    assert_eq!(state, "PENDING", "backoff never rewrites business state");

    // 下一轮选择：头部 64 让出窗口 → 第 65 项在 1 轮内有界获得调度机会
    let page1 = select_pending_ids_page(&p, None).await.expect("page1");
    assert!(page1.iter().any(|(_, id)| *id == last), "item 65 scheduled within round 1 after backoff");
}

// ── GREEN：三类错误分类与退避时长单调（真实 PG 行） ─────────────────────
#[tokio::test]
async fn wpb_b3_error_classes_and_backoff_land_on_real_rows() {
    let p = pool().await;
    let (_owner, ids) = seed_65_pending(&p).await;
    for (error, expected_class, expected_deferred) in [
        (OwnerError::new(500, "storage"), "transient", false),
        (OwnerError::new(503, "authoritative_reference_unavailable"), "dependency", false),
        (OwnerError::new(409, "deterministic_conflict"), "permanent", true),
    ] {
        notice_reconcile_failure(&p, ids[0], &error).await.expect("notice");
        let (class, deferred): (String, bool) = sqlx::query_as(
            "SELECT reconcile_error_class, COALESCE(reconcile_next_eligible_at > now(), false) FROM workflow_owner_obligation_intents WHERE intent_id=$1",
        )
        .bind(ids[0]).fetch_one(&p).await.unwrap();
        assert_eq!(class, expected_class);
        // Transient 不推迟（既有 fail-fast 立即重试契约）；毒丸类推迟让出队头
        assert_eq!(deferred, expected_deferred, "deferral policy for {expected_class}");
    }
    // 纯核退避全部有界（I4：毒丸不无限霸占，但也不放弃）
    for class in [ReconcileErrorClass::Transient, ReconcileErrorClass::Dependency, ReconcileErrorClass::Permanent] {
        assert!(backoff_ms(class, 1) >= 1_000);
        assert!(backoff_ms(class, 30) <= 21_600_000);
    }
    assert_eq!(classify_reconcile_error(503, "x"), ReconcileErrorClass::Dependency);
}


// ── BLK-2 回归：跨调用持久游标环转让非推迟类（503）也可让位 ─────────────
// 机制在 65 项规模验证（等价外推至 512+：每轮从持久游标继续、页短复位环转，
// 任意队列项在 ⌈N/64⌉ 轮内被考察——I4 的全队列形状，而非把窗口从 64 移到 512）。
#[tokio::test]
async fn wpb_b3_cross_invocation_rotation_advances_past_non_deferred_failures() {
    let p = pool().await;
    let (_owner, _ids) = seed_65_pending(&p).await;
    let last: Uuid = sqlx::query_scalar(
        "SELECT intent_id FROM workflow_owner_obligation_intents
          WHERE kind IN ('INTAKE','REVIEW') AND state='PENDING'
          ORDER BY created_at,intent_id OFFSET 64 LIMIT 1",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    // 调用 1：首轮从队头开始 → 头部 64 全部 503（Dependency，不推迟）→ 环转保存尾游标
    let (ts0, id0) = load_scan_cursor(&p, "owner_intents_pending").await.unwrap();
    assert!(ts0.is_none() && id0.is_none(), "fresh queue starts at head");
    let page0 = select_pending_ids_page(&p, None).await.unwrap();
    assert_eq!(page0.len(), 64);
    for (_, id) in &page0 {
        notice_reconcile_failure(&p, *id, &OwnerError::new(503, "authoritative_reference_unavailable"))
            .await
            .expect("classify");
    }
    let cursor0 = *page0.last().unwrap();
    save_scan_cursor(&p, "owner_intents_pending", Some(cursor0.0), Some(cursor0.1)).await.unwrap();
    // 调用 2：从持久游标继续（而非重新死扫队头）→ 第 65 项在第 2 轮即进入选择面
    let (ts1, id1) = load_scan_cursor(&p, "owner_intents_pending").await.unwrap();
    assert_eq!(id1, Some(cursor0.1), "cursor persisted across invocations");
    let page1 = select_pending_ids_page(&p, Some((ts1.unwrap(), id1.unwrap()))).await.unwrap();
    assert!(page1.iter().any(|(_, id)| *id == last), "item 65 reached in round 2 despite non-deferred 503 head");
}


// ── BLK-1 回归：RETIRED 行的 reconcile_* 元数据可写（stopped-restart 规则豁免）──
#[tokio::test]
async fn wpb_b3_retired_rows_accept_reconcile_metadata_only() {
    let p = pool().await;
    let (_owner, ids) = seed_65_pending(&p).await;
    let id = ids[0];
    // 真实状态转移：PENDING → RETIRED（允许的既有转变）
    sqlx::query("UPDATE workflow_owner_obligation_intents SET state='RETIRED' WHERE intent_id=$1")
        .bind(id).execute(&p).await.expect("retire transition");
    // 分类退避落库必须成功（旧触发器会在 RETIRED 上以 23514 拒绝任何更新）
    notice_reconcile_failure(&p, id, &OwnerError::new(409, "deterministic_conflict"))
        .await.expect("retired row accepts reconcile metadata");
    let (class, deferred): (String, bool) = sqlx::query_as(
        "SELECT reconcile_error_class, COALESCE(reconcile_next_eligible_at > now(), false)
           FROM workflow_owner_obligation_intents WHERE intent_id=$1",
    )
    .bind(id).fetch_one(&p).await.unwrap();
    assert_eq!(class, "permanent");
    assert!(deferred);
    // 业务/身份列仍不可变：尝试改 state 必须仍被拒绝（豁免仅限三列）
    let reset = sqlx::query("UPDATE workflow_owner_obligation_intents SET state='PENDING' WHERE intent_id=$1")
        .bind(id).execute(&p).await;
    assert!(reset.is_err(), "business state remains immutable on RETIRED rows");
}
