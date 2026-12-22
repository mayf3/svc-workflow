//! OWNER_PENDING fault-class & TTL decision primitive (Formal Module 12).
//!
//! Runtime mirror of `formal/OwnerPendingTerminationAndTTL.lean` and
//! `tools/governance/owner_pending_reconciler.py` (governance repo, main).
//! Pure, deterministic, storage-free: the reconciler sweep classifies each
//! open assistance case, then applies the bounded-exit decision table.
//!
//! Theorems mirrored here:
//! - `internal_fault_never_routes_to_human`: internal fault classes NEVER
//!   produce `HUMAN_REQUIRED` / human-inbox notification;
//! - `bounded_owner_pending_exit`: every `OWNER_PENDING` case exits by
//!   `t_max` (24h) through a deterministic exit state;
//! - tiered reassignment at `t_reassign` (4h) wakes the arbiter tier.

/// Internal fault: the node's upstream never delivered required materials.
pub const FAULT_MISSING_UPSTREAM_INPUT: &str = "missing_upstream_input";
/// Internal fault: the instance is bound to a superseded/stale definition.
pub const FAULT_STALE_OR_SUPERSEDED: &str = "stale_definition_or_superseded";
/// Internal fault: resolvable by the domain arbiter tier without a human.
pub const FAULT_DOMAIN_ARBITER_RESOLVABLE: &str = "domain_arbiter_resolvable";
/// Human-only fault (login/policy/auth): the ONLY class allowed to reach
/// HUMAN_REQUIRED; DEFERRED past t_max.
pub const FAULT_HUMAN_ONLY: &str = "human_only_policy_or_auth";

/// Tier-1 reassignment threshold in hours (Lean `tReassign`).
pub const T_REASSIGN_HOURS: f64 = 4.0;
/// Bounded exit threshold in hours (Lean `tMax`).
pub const T_MAX_HOURS: f64 = 24.0;
/// Canonical thresholds in seconds for storage and deadline calculations.
pub const T_REASSIGN_SECONDS: i64 = 4 * 60 * 60;
pub const T_MAX_SECONDS: i64 = 24 * 60 * 60;

// Stable action vocabulary shared by the decision primitive and reports.
pub const ACTION_NOOP: &str = "noop";
pub const ACTION_WAKE_DOMAIN_OWNER: &str = "wake_domain_owner";
pub const ACTION_REASSIGN_AND_WAKE_ARBITER: &str = "reassign_and_wake_domain_arbiter";
pub const ACTION_ESCALATE_TO_HUMAN_INBOX: &str = "escalate_to_human_inbox";
pub const ACTION_AUTO_EXIT: &str = "auto_exit";

pub fn is_supported_fault_class(fault_class: &str) -> bool {
    matches!(
        fault_class,
        FAULT_MISSING_UPSTREAM_INPUT
            | FAULT_STALE_OR_SUPERSEDED
            | FAULT_DOMAIN_ARBITER_RESOLVABLE
            | FAULT_HUMAN_ONLY
    )
}

/// Deterministic exit states (reconciler vocabulary, surfaced in reports and
/// wake payloads — the assistance table has no such statuses by design).
pub const EXIT_RETURNED_TO_UPSTREAM: &str = "RETURNED_TO_UPSTREAM";
pub const EXIT_SUPERSEDED: &str = "SUPERSEDED";
pub const EXIT_DEFERRED: &str = "DEFERRED";

/// Classify an assistance case into one of the four formal fault buckets.
/// Mirrors `classify_fault` in `owner_pending_reconciler.py` keyword-for-keyword
/// (lowercase substring matching), so the unit tests pin both to the same table.
pub fn classify_fault(reason: &str, is_superseded: bool, is_stale_definition: bool) -> &'static str {
    if is_superseded || is_stale_definition {
        return FAULT_STALE_OR_SUPERSEDED;
    }
    let low = reason.to_lowercase();
    if ["cookie", "login_required", "re-auth", "reauth", "human_policy", "approval_required"]
        .iter()
        .any(|k| low.contains(k))
    {
        return FAULT_HUMAN_ONLY;
    }
    if ["incomplete", "missing", "outline", "upstream", "缺大纲", "缺材料"]
        .iter()
        .any(|k| low.contains(k))
    {
        return FAULT_MISSING_UPSTREAM_INPUT;
    }
    if ["422", "submission_validation_failed", "definition_not_found", "superseded", "stale"]
        .iter()
        .any(|k| low.contains(k))
    {
        return FAULT_STALE_OR_SUPERSEDED;
    }
    FAULT_DOMAIN_ARBITER_RESOLVABLE
}

/// Deterministic exit state for a fault class past `t_max`
/// (mirrors `deterministic_exit_state`).
pub fn deterministic_exit_state(fault_class: &str) -> Option<&'static str> {
    match fault_class {
        FAULT_MISSING_UPSTREAM_INPUT | FAULT_DOMAIN_ARBITER_RESOLVABLE => {
            Some(EXIT_RETURNED_TO_UPSTREAM)
        }
        FAULT_STALE_OR_SUPERSEDED => Some(EXIT_SUPERSEDED),
        FAULT_HUMAN_ONLY => Some(EXIT_DEFERRED),
        _ => None,
    }
}

/// What the reconciler should do with one case right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerPendingDecision {
    /// Conceptual state after the step (reconciler vocabulary; only
    /// `OWNER_PENDING` and `HUMAN_REQUIRED` map to stored statuses).
    pub next_state: String,
    pub action: &'static str,
    pub notify_target: NotifyTarget,
    pub must_wake_principal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyTarget {
    None,
    DomainArbiter,
    HumanInbox,
}

impl NotifyTarget {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::DomainArbiter => "domain_arbiter",
            Self::HumanInbox => "human_inbox",
        }
    }
}

/// Pure decision function mirroring `decide_owner_pending_action` and the Lean
/// `governedStep`/`routeNotification` pair. Invalid fault classes are rejected
/// by the caller (store layer maps them to a skipped outcome).
pub fn decide_owner_pending_action(
    state: &str,
    fault_class: &str,
    age_hours: f64,
) -> Option<OwnerPendingDecision> {
    if state != "OWNER_PENDING" && state != "REASSIGNED_TO_ARBITER" {
        return Some(OwnerPendingDecision {
            next_state: state.to_string(),
            action: ACTION_NOOP,
            notify_target: NotifyTarget::None,
            must_wake_principal: false,
        });
    }
    if !is_supported_fault_class(fault_class) {
        return None;
    }

    // Bounded TTL exit: no case remains in OWNER_PENDING past t_max.
    if age_hours > T_MAX_HOURS {
        let exit = deterministic_exit_state(fault_class)?;
        return Some(OwnerPendingDecision {
            next_state: exit.to_string(),
            action: ACTION_AUTO_EXIT,
            notify_target: if fault_class == FAULT_HUMAN_ONLY {
                NotifyTarget::HumanInbox
            } else {
                NotifyTarget::DomainArbiter
            },
            must_wake_principal: fault_class != FAULT_HUMAN_ONLY,
        });
    }
    // Tier-1 escalation past t_reassign.
    if age_hours > T_REASSIGN_HOURS {
        if fault_class == FAULT_HUMAN_ONLY {
            return Some(OwnerPendingDecision {
                next_state: "HUMAN_REQUIRED".to_string(),
                action: ACTION_ESCALATE_TO_HUMAN_INBOX,
                notify_target: NotifyTarget::HumanInbox,
                must_wake_principal: false,
            });
        }
        return Some(OwnerPendingDecision {
            next_state: "REASSIGNED_TO_ARBITER".to_string(),
            action: ACTION_REASSIGN_AND_WAKE_ARBITER,
            notify_target: NotifyTarget::DomainArbiter,
            must_wake_principal: true,
        });
    }
    // Within initial SLA: actively wake the assigned Domain Owner Agent once.
    Some(OwnerPendingDecision {
        next_state: state.to_string(),
        action: ACTION_WAKE_DOMAIN_OWNER,
        notify_target: NotifyTarget::None,
        must_wake_principal: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lean `internal_fault_never_routes_to_human`: internal faults never
    /// reach HUMAN_REQUIRED at ANY age.
    #[test]
    fn internal_faults_never_route_to_human() {
        for fc in [
            FAULT_MISSING_UPSTREAM_INPUT,
            FAULT_STALE_OR_SUPERSEDED,
            FAULT_DOMAIN_ARBITER_RESOLVABLE,
        ] {
            for age in [0.5, 4.0, 5.0, 23.0, 24.0, 100.0] {
                let d = decide_owner_pending_action("OWNER_PENDING", fc, age).unwrap();
                assert_ne!(d.next_state, "HUMAN_REQUIRED", "fc={fc} age={age}");
                assert_ne!(d.notify_target, NotifyTarget::HumanInbox);
            }
        }
    }

    /// Lean `bounded_owner_pending_exit`: every case exits by t_max.
    #[test]
    fn bounded_exit_past_ttl() {
        for fc in [
            FAULT_MISSING_UPSTREAM_INPUT,
            FAULT_STALE_OR_SUPERSEDED,
            FAULT_DOMAIN_ARBITER_RESOLVABLE,
            FAULT_HUMAN_ONLY,
        ] {
            let d = decide_owner_pending_action("OWNER_PENDING", fc, 25.0).unwrap();
            assert_ne!(d.next_state, "OWNER_PENDING");
            assert_eq!(d.next_state, deterministic_exit_state(fc).unwrap());
            assert_eq!(d.action, "auto_exit");
        }
    }

    /// Lean `escalation_only_is_absorbing` counterpart: without the tiered
    /// step (noop), OWNER_PENDING would absorb forever — the reconciler MUST
    /// act inside SLA instead of noop-ing on open cases.
    #[test]
    fn within_sla_wakes_owner_not_noop() {
        let d = decide_owner_pending_action("OWNER_PENDING", FAULT_MISSING_UPSTREAM_INPUT, 1.0)
            .unwrap();
        assert_eq!(d.action, "wake_domain_owner");
        assert!(d.must_wake_principal);
    }

    #[test]
    fn tier1_reassigns_internal_faults_to_arbiter() {
        let d =
            decide_owner_pending_action("OWNER_PENDING", FAULT_MISSING_UPSTREAM_INPUT, 8.0).unwrap();
        assert_eq!(d.next_state, "REASSIGNED_TO_ARBITER");
        assert_eq!(d.notify_target, NotifyTarget::DomainArbiter);
        assert!(d.must_wake_principal);
    }

    #[test]
    fn human_only_escalates_at_tier1_and_holds_past_ttl() {
        let d = decide_owner_pending_action("OWNER_PENDING", FAULT_HUMAN_ONLY, 8.0).unwrap();
        assert_eq!(d.next_state, "HUMAN_REQUIRED");
        assert_eq!(d.notify_target, NotifyTarget::HumanInbox);
        assert!(!d.must_wake_principal);
        // Mirrors the Python reconciler exactly: HUMAN_REQUIRED is the human
        // inbox's queue — the decision table noop-s (no further runtime paging),
        // while the OWNER_PENDING human-only case exits to DEFERRED at t_max
        // (covered by bounded_exit_past_ttl).
        let d = decide_owner_pending_action("HUMAN_REQUIRED", FAULT_HUMAN_ONLY, 25.0).unwrap();
        assert_eq!(d.action, "noop");
    }

    #[test]
    fn boundary_hours_match_python_reconciler() {
        // age == t_reassign / t_max are NOT strictly greater → earlier branch.
        assert_eq!(
            decide_owner_pending_action("OWNER_PENDING", FAULT_DOMAIN_ARBITER_RESOLVABLE, 4.0)
                .unwrap()
                .action,
            "wake_domain_owner"
        );
        assert_eq!(
            decide_owner_pending_action("OWNER_PENDING", FAULT_DOMAIN_ARBITER_RESOLVABLE, 24.0)
                .unwrap()
                .action,
            "reassign_and_wake_domain_arbiter"
        );
    }

    #[test]
    fn classify_matches_python_keyword_table() {
        assert_eq!(classify_fault("missing outline from upstream", false, false), FAULT_MISSING_UPSTREAM_INPUT);
        assert_eq!(classify_fault("缺大纲", false, false), FAULT_MISSING_UPSTREAM_INPUT);
        assert_eq!(classify_fault("login_required cookie expired", false, false), FAULT_HUMAN_ONLY);
        assert_eq!(classify_fault("anything", true, false), FAULT_STALE_OR_SUPERSEDED);
        assert_eq!(classify_fault("422 submission_validation_failed", false, false), FAULT_STALE_OR_SUPERSEDED);
        assert_eq!(classify_fault("unclear blocker", false, false), FAULT_DOMAIN_ARBITER_RESOLVABLE);
    }

    #[test]
    fn rejects_unknown_fault_class() {
        assert!(!is_supported_fault_class("bogus"));
        assert!(decide_owner_pending_action("OWNER_PENDING", "bogus", 1.0).is_none());
    }

    #[test]
    fn thresholds_and_action_vocabulary_are_canonical() {
        assert_eq!(T_REASSIGN_SECONDS, 14_400);
        assert_eq!(T_MAX_SECONDS, 86_400);
        assert_eq!(ACTION_WAKE_DOMAIN_OWNER, "wake_domain_owner");
        assert_eq!(ACTION_REASSIGN_AND_WAKE_ARBITER, "reassign_and_wake_domain_arbiter");
        assert_eq!(ACTION_AUTO_EXIT, "auto_exit");
    }
}
