//! WPB-B2（阶段 1.3）：失败责任链纯决策核（Rust 侧）——与
//! `LowerBound.WpbResponsibility`（Lean）签名与语义 1:1 对齐、零 I/O。
//!
//! 对齐锚点：`Rec{state, claimEpoch, acSatisfied, responsible}` + `Evidence` →
//! `Action`；租约仲裁 `claimOn / ack / takeOverOnTimeout`。
//! 契约：阶段 0B `wpb-cross-stack-data-contract-v1.json`（动作名字面量一致）。
//!
//! 已证不变量（Lean 定理 ↔ 本模块单测）：
//!   I2 ack_unique_epoch / takeover_bumps_epoch / claim_mutual_exclusion；
//!   I3 redispatch_only_proven / unknown_only_reconcile 等；
//!   I4 公平性由 keyset 层承担（B-3 范围，本核不含）。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RState {
    Pending,
    Claimed,
    Acked,
    WaitingExternal,
    Reconciling,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    TrustedNotExecuted,
    EffectObserved,
    EffectUnknown,
    MissingPreconditionOrAuth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    RedispatchOriginalKey,
    FetchOriginalResultZeroNewPrompt,
    OpenDurableReconciliationNoRedispatch,
    SaveWaitResponsibility,
    CloseOriginalAc,
    None,
}

impl Action {
    /// 契约 JSON 字面量（与 Lean actName / 16 行真值表逐字节一致）。
    pub fn as_contract(self) -> &'static str {
        match self {
            Self::RedispatchOriginalKey => "redispatch_original_key",
            Self::FetchOriginalResultZeroNewPrompt => "fetch_original_result_zero_new_prompt",
            Self::OpenDurableReconciliationNoRedispatch => "open_durable_reconciliation_no_redispatch",
            Self::SaveWaitResponsibility => "save_wait_responsibility",
            Self::CloseOriginalAc => "close_original_ac",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rec {
    pub state: RState,
    pub claim_epoch: u64,
    pub ac_satisfied: bool,
    pub responsible: bool,
}

/// 证据分级动作选择（1:1 decide：proven→redispatch；observed→close/fetch；
/// unknown→reconcile；missing→wait）。
pub fn decide(rec: Rec, evidence: Evidence) -> Action {
    match evidence {
        Evidence::TrustedNotExecuted => Action::RedispatchOriginalKey,
        Evidence::EffectObserved => {
            if rec.ac_satisfied {
                Action::CloseOriginalAc
            } else {
                Action::FetchOriginalResultZeroNewPrompt
            }
        }
        Evidence::EffectUnknown => Action::OpenDurableReconciliationNoRedispatch,
        Evidence::MissingPreconditionOrAuth => Action::SaveWaitResponsibility,
    }
}

/// 认领前提化（1:1 claimOn）：仅可发现面（Pending）可认领 → epoch +1。
/// 双消费者竞争 = 第二次认领因状态已 Claimed 被拒（`claim_mutual_exclusion`）。
pub fn claim_on(rec: Rec) -> Option<Rec> {
    match rec.state {
        RState::Pending => Some(Rec { state: RState::Claimed, claim_epoch: rec.claim_epoch + 1, ..rec }),
        _ => None,
    }
}

/// ACK 版本仲裁（1:1 ack）：仅当前 epoch 生效；旧 epoch 返回 None（迟到拒绝）。
pub fn ack(rec: Rec, ack_epoch: u64) -> Option<Rec> {
    if ack_epoch == rec.claim_epoch {
        Some(Rec { state: RState::Acked, ..rec })
    } else {
        None
    }
}

/// 租约超时（1:1 takeOverOnTimeout）：仅 Claimed 可接管，epoch +1、状态不变
/// （仅责任转移；绝不推导未执行、绝不重发）。
pub fn take_over_on_timeout(rec: Rec) -> Option<Rec> {
    match rec.state {
        RState::Claimed => Some(Rec { claim_epoch: rec.claim_epoch + 1, ..rec }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(state: RState, epoch: u64, ac: bool, resp: bool) -> Rec {
        Rec { state, claim_epoch: epoch, ac_satisfied: ac, responsible: resp }
    }

    #[test]
    fn redispatch_only_on_proven_not_executed() {
        for evidence in [Evidence::EffectObserved, Evidence::EffectUnknown, Evidence::MissingPreconditionOrAuth] {
            for ac in [false, true] {
                let action = decide(rec(RState::Claimed, 1, ac, false), evidence);
                assert_ne!(action, Action::RedispatchOriginalKey);
            }
        }
        assert_eq!(decide(rec(RState::Claimed, 1, false, false), Evidence::TrustedNotExecuted), Action::RedispatchOriginalKey);
    }

    #[test]
    fn unknown_forces_reconcile_and_missing_forces_wait() {
        assert_eq!(decide(rec(RState::Acked, 2, false, false), Evidence::EffectUnknown),
                   Action::OpenDurableReconciliationNoRedispatch);
        assert_eq!(decide(rec(RState::Reconciling, 2, false, true), Evidence::MissingPreconditionOrAuth),
                   Action::SaveWaitResponsibility);
    }

    #[test]
    fn observed_fetches_or_closes_zero_new_prompt() {
        assert_eq!(decide(rec(RState::Acked, 1, false, false), Evidence::EffectObserved),
                   Action::FetchOriginalResultZeroNewPrompt);
        assert_eq!(decide(rec(RState::Acked, 1, true, false), Evidence::EffectObserved), Action::CloseOriginalAc);
    }

    #[test]
    fn claim_mutual_exclusion() {
        let first = claim_on(rec(RState::Pending, 0, false, false)).expect("first claim wins");
        assert_eq!(first.claim_epoch, 1);
        assert_eq!(claim_on(first), None, "second claim on claimed record rejected");
        assert_eq!(claim_on(rec(RState::Acked, 1, false, false)), None);
    }

    #[test]
    fn ack_unique_epoch_and_late_rejection() {
        let claimed = rec(RState::Claimed, 5, false, false);
        assert!(ack(claimed, 5).is_some());
        assert!(ack(claimed, 4).is_none());
        assert!(ack(claimed, 6).is_none());
    }

    #[test]
    fn takeover_bumps_epoch_state_unchanged() {
        let claimed = rec(RState::Claimed, 5, false, false);
        let taken = take_over_on_timeout(claimed).expect("timeout takeover");
        assert_eq!(taken.claim_epoch, 6);
        assert_eq!(taken.state, RState::Claimed);
        assert!(take_over_on_timeout(rec(RState::Acked, 5, false, false)).is_none());
        assert!(take_over_on_timeout(rec(RState::Pending, 5, false, false)).is_none());
    }
}
