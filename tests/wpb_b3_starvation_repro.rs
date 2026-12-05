//! WPB-B3 先红复现（Lean N3）：固定前 64 窗口 + 头部 64 持续未推进 → 第 65 项永久饿死。
//!
//! 本文件只依赖基线既有 API + 真实 PG 表，可在修复前基线与修复后候选上同时编译；
//! 它复刻的是 N3 缺陷**机制**（ORDER BY … LIMIT 64 严格序 + 头部不推进），
//! 作为永久回归文档说明该形态被禁止（修复后生产代码已改走 keyset+退避）。

#[allow(unused_imports)]
#[path = "common/mod.rs"]
mod common;

#[path = "owner_obligations/support.rs"]
mod support;

use serde_json::{json, Value};
use sqlx::PgPool;
use support::*;
use uuid::Uuid;

#[tokio::test]
async fn baseline_fixed_window_starves_item_65() {
    let p: PgPool = pool().await;
    let (owner, domain, pm, source, _, _) = policy_fixture(&p).await;
    publish(&p, owner, source, Some(pm), "source").await.unwrap();

    // 65 条真实 INTAKE 意图（每条一个真实 case；唯一索引约束满足）
    let mut ids: Vec<Uuid> = Vec::new();
    for _ in 0..65 {
        let s = create(
            &p,
            owner,
            domain,
            source,
            json!({"ownerIntakeContext": {}, "ownerReviewContext": {}}),
        )
        .await
        .unwrap();
        let c = request(&p, owner, s.workflow_instance_id, s.current_node_visit_id).await;
        let id: Uuid = sqlx::query_scalar(
            "SELECT intent_id FROM workflow_owner_obligation_intents WHERE case_id=$1 AND kind='INTAKE' AND state='PENDING'",
        )
        .bind(c.assistance_case_id)
        .fetch_one(&p)
        .await
        .unwrap();
        ids.push(id);
    }
    assert_eq!(ids.len(), 65);

    // 第 65 项 = 基线排序（created_at,intent_id）下窗口外的第一项；对并发/并列稳健。
    let last: Uuid = sqlx::query_scalar(
        "SELECT intent_id FROM workflow_owner_obligation_intents
          WHERE kind IN ('INTAKE','REVIEW') AND state='PENDING'
          ORDER BY created_at,intent_id OFFSET 64 LIMIT 1",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(ids.len(), 65);

    // N3 形态复刻：基线选择 SQL（ORDER BY created_at,intent_id LIMIT 64）
    // 每轮头部 64 项未推进（持续失败/受阻）→ 窗口恒为同一批 → 第 65 项 0 次入选。
    let mut first_round: Vec<Uuid> = Vec::new();
    for round in 1..=10 {
        let page: Vec<Uuid> = sqlx::query_scalar(
            "SELECT intent_id FROM workflow_owner_obligation_intents
              WHERE kind IN ('INTAKE','REVIEW') AND state='PENDING'
              ORDER BY created_at,intent_id LIMIT 64",
        )
        .fetch_all(&p)
        .await
        .unwrap();
        assert_eq!(page.len(), 64, "round {round}: 窗口恒满");
        assert!(!page.contains(&last), "round {round}: 第 65 项 0 次被选中（N3 饥饿实证）");
        assert!(page.contains(&ids[0]), "round {round}: 头部第一项恒在窗口");
        if round == 1 {
            first_round = page;
        } else {
            assert_eq!(page, first_round, "round {round}: 窗口逐轮恒等（头部不推进即永久霸占）");
        }
    }
}
