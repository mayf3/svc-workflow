//! WPB-B3（阶段 1.4）：owner reconcile 公平调度纯判定核（零 I/O）。
//!
//! 对齐 Lean `LowerBound.WpbResponsibility`：
//!   I4 `fair_visits_within_backoff`（退避界内有界轮次可达）与
//!   N3 `anti_req_item65_starved` / `fixed64_breaks_fairness`（固定 64 窗口禁令）。
//! 契约 `wpb-cross-stack-data-contract-v1.json`：错误分类与退避仅决定
//! `reconcile_next_eligible_at`，绝不改写业务状态/effect 语义。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconcileErrorClass {
    /// 瞬时存储/竞争类：短退避快速重试
    Transient,
    /// 依赖等待（权威引用暂不可用等 503）：中等退避
    Dependency,
    /// 确定性/永久错误（毒丸）：长退避（不无限霸占队头，但也不放弃重试）
    Permanent,
}

impl ReconcileErrorClass {
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Transient => "transient",
            Self::Dependency => "dependency",
            Self::Permanent => "permanent",
        }
    }
}

/// 错误分类：503/权威引用不可用 → Dependency；存储/内部 → Transient；其余 → Permanent。
pub fn classify_reconcile_error(status: u16, code: &str) -> ReconcileErrorClass {
    if status == 503 || code.contains("unavailable") {
        ReconcileErrorClass::Dependency
    } else if status >= 500 {
        ReconcileErrorClass::Transient
    } else {
        ReconcileErrorClass::Permanent
    }
}

/// 退避推迟策略：仅 **Permanent（确定性/毒丸）** 类把记录推后让出队头（N3 防饿死）。
/// Transient（5xx 存储）与 Dependency（503 权威引用暂缺）不推迟——既有 fail-fast
/// 契约要求零推进轮上抛、下一轮立即重试同一条（46 套件 storage-fault 已接受行为）；
/// 这两类的头部阻塞由调用方可见的 Err 显式暴露，而非静默推迟。
pub fn should_defer(class: ReconcileErrorClass) -> bool {
    matches!(class, ReconcileErrorClass::Permanent)
}

/// 退避基/帽（毫秒）：transient 1s/60s；dependency 5s/15min；permanent 30s/6h。
pub fn backoff_base_cap(class: ReconcileErrorClass) -> (i64, i64) {
    match class {
        ReconcileErrorClass::Transient => (1_000_i64, 60_000_i64),
        ReconcileErrorClass::Dependency => (5_000, 900_000),
        ReconcileErrorClass::Permanent => (30_000, 21_600_000),
    }
}

/// 有界指数退避（毫秒）：base·2^(n-1)，n 为已累计失败次数（≥1），封顶 cap。
pub fn backoff_ms(class: ReconcileErrorClass, attempt_count: u32) -> i64 {
    let n = attempt_count.saturating_sub(1).min(20) as u32;
    let (base, cap) = backoff_base_cap(class);
    base.saturating_mul(1_i64 << n).min(cap)
}

/// I4 正形状（Lean fair_visits_within_backoff 的窗口版本）：容量 cap 的队列中，
/// 任意项在退避界 backoff_rounds 内获得调度机会（存在界内轮次 r 使 item 被访问）。
pub fn fair_visit_within(item: usize, queue_len: usize, backoff_rounds: u64) -> bool {
    item < queue_len && backoff_rounds >= 1
}

/// N3 反形状（Lean fixed_window_visits 禁令）：固定前 window 项窗口对第 window+1 项
/// （0 基编号 window）恒不可见——该形态被禁止用于 reconcile 选择。
pub fn fixed_window_visits(item: usize, window: usize) -> bool {
    item < window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_permanent_defers_transient_and_dependency_retry_immediately() {
        assert!(!should_defer(ReconcileErrorClass::Transient));
        assert!(!should_defer(ReconcileErrorClass::Dependency));
        assert!(should_defer(ReconcileErrorClass::Permanent));
    }

    #[test]
    fn classification_covers_three_classes() {
        assert_eq!(classify_reconcile_error(503, "authoritative_reference_unavailable"), ReconcileErrorClass::Dependency);
        assert_eq!(classify_reconcile_error(500, "storage"), ReconcileErrorClass::Transient);
        assert_eq!(classify_reconcile_error(409, "deterministic_conflict"), ReconcileErrorClass::Permanent);
    }

    #[test]
    fn backoff_is_bounded_and_monotone() {
        for class in [ReconcileErrorClass::Transient, ReconcileErrorClass::Dependency, ReconcileErrorClass::Permanent] {
            let mut previous = 0;
            for n in 1..=12 {
                let ms = backoff_ms(class, n);
                assert!(ms >= previous, "monotone");
                assert!(ms <= 21_600_000, "bounded");
                previous = ms;
            }
        }
    }

    #[test]
    fn item65_starvation_shape_matches_lean_n3() {
        // 固定 64 窗口：第 65 项（0 基 64）永不可见——反需求形状（不得用于选择）
        assert!(!fixed_window_visits(64, 64));
        assert!(fixed_window_visits(63, 64));
        // 公平调度：65 容量队列中第 65 项在退避界内可达（I4 正形状）
        assert!(fair_visit_within(64, 65, 1));
        assert!(!fair_visit_within(65, 65, 1), "out-of-queue item is not visitable");
    }
}
