//! CTR-OF-005: original-Case rediscovery and bounded Owner follow-up
//! responsibility.
//!
//! This module is pure: it never reads SQL, HTTP, clocks or files. It owns the
//! closed states, the fixed 15/60 minute clock, the non-reusable round budget,
//! the Owner/`eligibility_epoch` fence and the independent per-round delivery
//! state machine. The store supplies locked facts and database time; the later
//! CTR-OF-006 projection and CTR-OF-007 transport consume this vocabulary.

use std::fmt;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// First check happens 15 minutes after the original Case creation.
pub const RECHECK_INTERVAL_MINUTES: i64 = 15;
/// Hard handoff deadline is 60 minutes after the original Case creation.
pub const DEADLINE_MINUTES: i64 = 60;
/// At most three non-reusable follow-up rounds per Case (rounds 1..=3).
pub const MAX_FOLLOWUP_ROUNDS: u8 = 3;
/// Each round may be attempted at most three times.
pub const MAX_DELIVERY_ATTEMPTS: u8 = 3;
/// Delivery lease upper bound; always capped at 30 seconds.
pub const MAX_DELIVERY_LEASE_SECONDS: i64 = 30;
/// Backoff after failed attempts 1 and 2, respectively.
pub const DELIVERY_BACKOFF_SECONDS: [i64; 2] = [15, 60];
/// CTR-OF-007 closed request phase value.
pub const OWNER_FOLLOWUP_PHASE: &str = "OWNER_FOLLOWUP";
/// CTR-OF-007 unique supplementary key prefix.
pub const OWNER_FOLLOWUP_KEY_PREFIX: &str = "wfassist-followup";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FollowupError {
    InvalidInput(String),
    InvalidTransition(String),
    NotFound(String),
    Conflict(String),
    StorageError(String),
}

impl FollowupError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) => "owner_followup_invalid_input",
            Self::InvalidTransition(_) => "owner_followup_invalid_transition",
            Self::NotFound(_) => "owner_followup_not_found",
            Self::Conflict(_) => "owner_followup_conflict",
            Self::StorageError(_) => "owner_followup_storage_error",
        }
    }
}

impl fmt::Display for FollowupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code())?;
        let detail = match self {
            Self::InvalidInput(d)
            | Self::InvalidTransition(d)
            | Self::NotFound(d)
            | Self::Conflict(d)
            | Self::StorageError(d) => d,
        };
        if !detail.is_empty() {
            write!(f, ": {detail}")?;
        }
        Ok(())
    }
}

impl std::error::Error for FollowupError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FollowupState {
    Waiting,
    Pending,
    GovRequired,
}

impl FollowupState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "WAITING",
            Self::Pending => "PENDING",
            Self::GovRequired => "GOV_REQUIRED",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "WAITING" => Some(Self::Waiting),
            "PENDING" => Some(Self::Pending),
            "GOV_REQUIRED" => Some(Self::GovRequired),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FollowupReason {
    Recheck,
    OwnerChanged,
    Deadline,
}

impl FollowupReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recheck => "RECHECK",
            Self::OwnerChanged => "OWNER_CHANGED",
            Self::Deadline => "DEADLINE",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "RECHECK" => Some(Self::Recheck),
            "OWNER_CHANGED" => Some(Self::OwnerChanged),
            "DEADLINE" => Some(Self::Deadline),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RoundDeliveryState {
    Unsent,
    InFlight,
    Acked,
    Exhausted,
}

impl RoundDeliveryState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unsent => "UNSENT",
            Self::InFlight => "IN_FLIGHT",
            Self::Acked => "ACKED",
            Self::Exhausted => "EXHAUSTED",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "UNSENT" => Some(Self::Unsent),
            "IN_FLIGHT" => Some(Self::InFlight),
            "ACKED" => Some(Self::Acked),
            "EXHAUSTED" => Some(Self::Exhausted),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowupCoordinates {
    pub domain_id: Uuid,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub assistance_case_id: Uuid,
}

/// Unique attached responsibility row for one original Case `R`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowupObligation {
    pub coordinates: FollowupCoordinates,
    pub owner_principal_id: Option<Uuid>,
    pub eligibility_epoch: i64,
    pub round: u8,
    pub state: FollowupState,
    pub reason: FollowupReason,
    pub deadline_at: DateTime<Utc>,
    pub next_check_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// One non-reusable round (1..=3) with independent delivery state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowupRound {
    pub coordinates: FollowupCoordinates,
    pub round: u8,
    pub owner_principal_id: Uuid,
    pub eligibility_epoch: i64,
    pub reason: FollowupReason,
    pub delivery_state: RoundDeliveryState,
    pub attempt_count: u8,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub next_delivery_at: Option<DateTime<Utc>>,
    pub lease_expires_at: Option<DateTime<Utc>>,
    pub acked_at: Option<DateTime<Utc>>,
    pub exhausted_at: Option<DateTime<Utc>>,
    pub frozen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl FollowupRound {
    pub fn unsent(
        coordinates: FollowupCoordinates,
        round: u8,
        owner_principal_id: Uuid,
        eligibility_epoch: i64,
        reason: FollowupReason,
        now: DateTime<Utc>,
    ) -> Result<Self, FollowupError> {
        if !(1..=MAX_FOLLOWUP_ROUNDS).contains(&round) {
            return Err(FollowupError::InvalidInput(format!(
                "followup round must be in 1..={MAX_FOLLOWUP_ROUNDS}"
            )));
        }
        if eligibility_epoch <= 0 {
            return Err(FollowupError::InvalidInput(
                "eligibility epoch must be positive".into(),
            ));
        }
        Ok(Self {
            coordinates,
            round,
            owner_principal_id,
            eligibility_epoch,
            reason,
            delivery_state: RoundDeliveryState::Unsent,
            attempt_count: 0,
            last_attempt_at: None,
            next_delivery_at: Some(now),
            lease_expires_at: None,
            acked_at: None,
            exhausted_at: None,
            frozen_at: None,
            created_at: now,
            updated_at: now,
        })
    }
}

/// Exact external responsibility projection shape used by CTR-OF-006.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerFollowupView {
    pub owner_principal_id: Uuid,
    pub round: u8,
    pub reason: FollowupReason,
    pub state: FollowupState,
    pub deadline_at: DateTime<Utc>,
    pub next_check_at: Option<DateTime<Utc>>,
}

/// Closed CTR-OF-006 gap vocabulary. Only Svc-verifiable facts may select one
/// of these categories; none grants authority or implies a takeover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OwnerFollowupGapKind {
    AuthorityMissing,
    DeliveryUnknown,
    SourceUnverified,
    NoDisposition,
}

impl OwnerFollowupGapKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthorityMissing => "AUTHORITY_MISSING",
            Self::DeliveryUnknown => "DELIVERY_UNKNOWN",
            Self::SourceUnverified => "SOURCE_UNVERIFIED",
            Self::NoDisposition => "NO_DISPOSITION",
        }
    }

    pub fn next_action(self) -> OwnerFollowupGapNextAction {
        match self {
            Self::AuthorityMissing => OwnerFollowupGapNextAction::RestoreAuthority,
            Self::DeliveryUnknown | Self::SourceUnverified => {
                OwnerFollowupGapNextAction::Reconcile
            }
            Self::NoDisposition => OwnerFollowupGapNextAction::ReviewOrBind,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OwnerFollowupGapNextAction {
    RestoreAuthority,
    Reconcile,
    ReviewOrBind,
}

impl OwnerFollowupGapNextAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RestoreAuthority => "RESTORE_AUTHORITY",
            Self::Reconcile => "RECONCILE",
            Self::ReviewOrBind => "REVIEW_OR_BIND",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerFollowupGap {
    pub kind: OwnerFollowupGapKind,
    pub next_action: OwnerFollowupGapNextAction,
}

impl OwnerFollowupGap {
    pub fn new(kind: OwnerFollowupGapKind) -> Self {
        Self {
            kind,
            next_action: kind.next_action(),
        }
    }
}

/// Svc-verifiable facts computed on the same snapshot and R as the
/// responsibility projection. The store derives each flag from persisted
/// facts; this domain function only selects the closed priority order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FollowupGapFacts {
    pub delivery_unknown: bool,
    pub source_unverified: bool,
    pub no_disposition: bool,
}

/// Optional top-level CTR-OF-006 projection. Both fields are omitted when
/// absent; an unauthorized caller must never receive either field.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerFollowupProjection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_followup: Option<OwnerFollowupView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_followup_gap: Option<OwnerFollowupGap>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundAllocation {
    pub round: u8,
    pub owner_principal_id: Uuid,
    pub eligibility_epoch: i64,
    pub reason: FollowupReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitialPlan {
    pub obligation: FollowupObligation,
    pub initial_round: Option<RoundAllocation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressInput {
    pub current_owner: Option<Uuid>,
    pub current_epoch: i64,
    pub unresolved_for_current_owner: bool,
    pub now: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProgressPlan {
    /// Existing active round that must lose eligibility and be frozen.
    pub freeze_round: Option<u8>,
    /// New non-reusable round to persist (UNSENT, due immediately).
    pub allocation: Option<RoundAllocation>,
    /// Changed obligation row, or `None` when only a round is frozen.
    pub next_obligation: Option<FollowupObligation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AckOutcome {
    pub state: FollowupState,
    pub reason: FollowupReason,
    pub next_check_at: Option<DateTime<Utc>>,
}

/// The hard deadline is always pinned to the original Case creation time.
pub fn deadline_for(case_created_at: DateTime<Utc>) -> DateTime<Utc> {
    case_created_at + Duration::minutes(DEADLINE_MINUTES)
}

/// Next check is clamped to the fixed hard deadline.
pub fn next_check_after(base: DateTime<Utc>, deadline_at: DateTime<Utc>) -> DateTime<Utc> {
    std::cmp::min(
        base + Duration::minutes(RECHECK_INTERVAL_MINUTES),
        deadline_at,
    )
}

/// Initial obligation for a newly discovered open original Case.
///
/// A Case first discovered at or after its hard deadline enters the handoff
/// immediately as round 1 `DEADLINE` when an Owner exists; without an enabled
/// Owner the internal row records `GOV_REQUIRED` without inventing a sender.
pub fn initial_plan(
    coordinates: FollowupCoordinates,
    owner_principal_id: Option<Uuid>,
    eligibility_epoch: i64,
    case_created_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> InitialPlan {
    let deadline_at = deadline_for(case_created_at);
    if now >= deadline_at {
        let round = if owner_principal_id.is_some() { 1 } else { 0 };
        let obligation = FollowupObligation {
            coordinates,
            owner_principal_id,
            eligibility_epoch,
            round,
            state: FollowupState::GovRequired,
            reason: FollowupReason::Deadline,
            deadline_at,
            next_check_at: None,
            created_at: now,
            updated_at: now,
        };
        let initial_round = owner_principal_id.map(|owner| RoundAllocation {
            round: 1,
            owner_principal_id: owner,
            eligibility_epoch,
            reason: FollowupReason::Deadline,
        });
        InitialPlan {
            obligation,
            initial_round,
        }
    } else {
        InitialPlan {
            obligation: FollowupObligation {
                coordinates,
                owner_principal_id,
                eligibility_epoch,
                round: 0,
                state: FollowupState::Waiting,
                reason: FollowupReason::Recheck,
                deadline_at,
                next_check_at: Some(next_check_after(case_created_at, deadline_at)),
                created_at: now,
                updated_at: now,
            },
            initial_round: None,
        }
    }
}

pub fn initial_obligation(
    coordinates: FollowupCoordinates,
    owner_principal_id: Option<Uuid>,
    eligibility_epoch: i64,
    case_created_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> FollowupObligation {
    initial_plan(
        coordinates,
        owner_principal_id,
        eligibility_epoch,
        case_created_at,
        now,
    )
    .obligation
}

/// Authorization-time derivation: on read, a stored row past its hard deadline
/// already projects as `GOV_REQUIRED/DEADLINE` even before a worker solidifies
/// it. No stored round is invented or mutated here.
pub fn effective_obligation_at(
    obligation: &FollowupObligation,
    now: DateTime<Utc>,
) -> FollowupObligation {
    let mut effective = obligation.clone();
    if obligation.state != FollowupState::GovRequired && now >= obligation.deadline_at {
        effective.state = FollowupState::GovRequired;
        effective.reason = FollowupReason::Deadline;
        effective.next_check_at = None;
        effective.updated_at = now;
    }
    effective
}

/// Current-owner view; an old owner who lost the fence is not visible.
pub fn current_view_at(
    obligation: &FollowupObligation,
    current_owner: Option<Uuid>,
    current_epoch: i64,
    now: DateTime<Utc>,
) -> Option<OwnerFollowupView> {
    let owner = obligation.owner_principal_id?;
    if current_owner != Some(owner) || obligation.eligibility_epoch != current_epoch {
        return None;
    }
    let effective = effective_obligation_at(obligation, now);
    Some(OwnerFollowupView {
        owner_principal_id: owner,
        round: effective.round,
        reason: effective.reason,
        state: effective.state,
        deadline_at: effective.deadline_at,
        next_check_at: effective.next_check_at,
    })
}

/// Read-time CTR-OF-006 projection for an authorized Owner entry.
///
/// The obligation is only used when its coordinates equal this request's `R`;
/// a mismatched row is invisible rather than re-attributed. `ownerFollowup`
/// comes from the existing current-owner fence view, so an old or revoked
/// Owner never sees an old round and a new Owner never inherits it.
///
/// `ownerFollowupGap` appears only during pending reconcile (an authority
/// fence mismatch, unknown delivery result, or unverified attribution/source)
/// or at deadline handoff (`GOV_REQUIRED`), and always follows the closed
/// priority: authority -> delivery -> source -> disposition.
pub fn project_owner_followup_at(
    obligation: Option<&FollowupObligation>,
    coordinates: FollowupCoordinates,
    current_owner: Option<Uuid>,
    current_epoch: i64,
    now: DateTime<Utc>,
    facts: FollowupGapFacts,
) -> OwnerFollowupProjection {
    let scoped = obligation.filter(|row| row.coordinates == coordinates);
    let owner_followup = scoped.and_then(|row| current_view_at(row, current_owner, current_epoch, now));
    let authority_missing = scoped.is_some_and(|row| {
        !owner_fence_matches(
            row.owner_principal_id,
            row.eligibility_epoch,
            current_owner,
            current_epoch,
        )
    });
    let handoff = scoped.is_some_and(|row| {
        effective_obligation_at(row, now).state == FollowupState::GovRequired
    });
    let pending_reconcile =
        authority_missing || facts.delivery_unknown || facts.source_unverified;
    let owner_followup_gap = if !(handoff || pending_reconcile) {
        None
    } else if authority_missing {
        Some(OwnerFollowupGap::new(OwnerFollowupGapKind::AuthorityMissing))
    } else if facts.delivery_unknown {
        Some(OwnerFollowupGap::new(OwnerFollowupGapKind::DeliveryUnknown))
    } else if facts.source_unverified {
        Some(OwnerFollowupGap::new(OwnerFollowupGapKind::SourceUnverified))
    } else if facts.no_disposition {
        Some(OwnerFollowupGap::new(OwnerFollowupGapKind::NoDisposition))
    } else {
        None
    };
    OwnerFollowupProjection {
        owner_followup,
        owner_followup_gap,
    }
}

/// Primary-DB Owner and domain `eligibility_epoch` fence.
pub fn owner_fence_matches(
    owner_in_row: Option<Uuid>,
    epoch_in_row: i64,
    current_owner: Option<Uuid>,
    current_epoch: i64,
) -> bool {
    matches!((owner_in_row, current_owner), (Some(left), Some(right)) if left == right)
        && epoch_in_row == current_epoch
}

/// Full eligibility fence for claiming or checking one specific round.
/// A->B->A cannot revive an old round because its epoch is retained.
pub fn round_fence_matches(
    round: &FollowupRound,
    obligation: &FollowupObligation,
    current_owner: Option<Uuid>,
    current_epoch: i64,
) -> bool {
    obligation.round == round.round
        && obligation.owner_principal_id == Some(round.owner_principal_id)
        && obligation.eligibility_epoch == round.eligibility_epoch
        && round.eligibility_epoch == current_epoch
        && current_owner == Some(round.owner_principal_id)
        && round.frozen_at.is_none()
}

/// A delivery is unresolved when at least one attempt was taken and no ACK has
/// been reconciled. A never-attempted round is known not to have reached the
/// peer. Once unresolved, a new key must not be minted for the same person.
pub fn is_unresolved_delivery(round: &FollowupRound) -> bool {
    round.acked_at.is_none()
        && (round.attempt_count > 0 || round.delivery_state == RoundDeliveryState::InFlight)
}

/// Whether an ACK for this round belongs to the currently effective obligation.
pub fn round_is_current(obligation: &FollowupObligation, round: &FollowupRound) -> bool {
    obligation.round == round.round
        && obligation.owner_principal_id == Some(round.owner_principal_id)
        && obligation.eligibility_epoch == round.eligibility_epoch
        && round.frozen_at.is_none()
}

/// Failure backoff after the given number of attempts; `None` means the third
/// attempt is spent and the round becomes `EXHAUSTED`.
pub fn backoff_after_attempt(attempt_count: u8) -> Option<Duration> {
    match attempt_count {
        0 | 1 => Some(Duration::seconds(DELIVERY_BACKOFF_SECONDS[0])),
        2 => Some(Duration::seconds(DELIVERY_BACKOFF_SECONDS[1])),
        _ => None,
    }
}

/// The next allowed delivery time after a failed attempt, never earlier than
/// the actual failure time.
pub fn next_delivery_after_failure(
    attempt_count: u8,
    last_attempt_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let delay = backoff_after_attempt(attempt_count)?;
    Some(std::cmp::max(now, last_attempt_at + delay))
}

/// Advance one due obligation or Owner/epoch change into a concrete plan.
///
/// Deadline precedes ordinary scheduling. The third scheduled round and the
/// hard deadline both solidify `GOV_REQUIRED/DEADLINE`; once solidified this
/// function never returns a transition back to `PENDING`.
pub fn plan_progress(obligation: &FollowupObligation, input: &ProgressInput) -> ProgressPlan {
    let now = input.now;
    let now_clamped = std::cmp::max(now, obligation.updated_at);
    let owner_matches = owner_fence_matches(
        obligation.owner_principal_id,
        obligation.eligibility_epoch,
        input.current_owner,
        input.current_epoch,
    );
    let mut plan = ProgressPlan::default();

    if obligation.state == FollowupState::GovRequired {
        // Already handed off: no periodic wake. Only freeze a still-active
        // round that lost its Owner/epoch eligibility.
        if !owner_matches && obligation.round > 0 {
            plan.freeze_round = Some(obligation.round);
        }
        return plan;
    }

    // Hard deadline takes precedence over (and overrides) any normal check.
    if now >= obligation.deadline_at {
        if !owner_matches && obligation.round > 0 {
            plan.freeze_round = Some(obligation.round);
        }
        let mut next = obligation.clone();
        next.state = FollowupState::GovRequired;
        next.reason = FollowupReason::Deadline;
        next.next_check_at = None;
        next.updated_at = now_clamped;
        if let Some(owner) = input.current_owner {
            let next_round = obligation.round.checked_add(1).filter(|n| *n <= MAX_FOLLOWUP_ROUNDS);
            if let Some(round) = next_round {
                if !input.unresolved_for_current_owner {
                    next.round = round;
                    next.owner_principal_id = Some(owner);
                    next.eligibility_epoch = input.current_epoch;
                    plan.allocation = Some(RoundAllocation {
                        round,
                        owner_principal_id: owner,
                        eligibility_epoch: input.current_epoch,
                        reason: FollowupReason::Deadline,
                    });
                }
            }
        }
        plan.next_obligation = Some(next);
        return plan;
    }

    if !owner_matches {
        // Original round immediately loses eligibility; history is retained.
        if obligation.round > 0 {
            plan.freeze_round = Some(obligation.round);
        }
        let Some(owner) = input.current_owner else {
            // No unique enabled Owner: freeze, keep the gap internally, wait
            // for recovery without inventing a recipient or resetting time.
            return plan;
        };
        let Some(next_round) = obligation
            .round
            .checked_add(1)
            .filter(|n| *n <= MAX_FOLLOWUP_ROUNDS)
        else {
            return plan;
        };
        let mut next = obligation.clone();
        next.owner_principal_id = Some(owner);
        next.eligibility_epoch = input.current_epoch;
        next.round = next_round;
        next.updated_at = now_clamped;
        if next_round >= MAX_FOLLOWUP_ROUNDS {
            // Scheduling the third round is itself the handoff.
            next.state = FollowupState::GovRequired;
            next.reason = FollowupReason::Deadline;
            next.next_check_at = None;
            if !input.unresolved_for_current_owner {
                plan.allocation = Some(RoundAllocation {
                    round: next_round,
                    owner_principal_id: owner,
                    eligibility_epoch: input.current_epoch,
                    reason: FollowupReason::Deadline,
                });
            } else {
                // Do not attribute an unallocated later round to the new Owner.
                next.round = obligation.round;
                next.owner_principal_id = obligation.owner_principal_id;
                next.eligibility_epoch = obligation.eligibility_epoch;
            }
        } else if input.unresolved_for_current_owner {
            // Same person still has an unconfirmed delivery; only reconcile
            // the old key until it resolves, while preserving owner history.
            return plan;
        } else {
            next.state = FollowupState::Pending;
            next.reason = FollowupReason::OwnerChanged;
            next.next_check_at = Some(next_check_after(now, next.deadline_at));
            plan.allocation = Some(RoundAllocation {
                round: next_round,
                owner_principal_id: owner,
                eligibility_epoch: input.current_epoch,
                reason: FollowupReason::OwnerChanged,
            });
        }
        plan.next_obligation = Some(next);
        return plan;
    }

    let Some(owner) = input.current_owner else {
        return plan;
    };
    if obligation.state != FollowupState::Waiting {
        // PENDING is driven by the independent round delivery state. It never
        // mints another round or flips back through this path.
        return plan;
    }
    let due = obligation
        .next_check_at
        .is_some_and(|next_check| next_check <= now);
    if !due {
        return plan;
    }
    if input.unresolved_for_current_owner {
        return plan;
    }
    let Some(next_round) = obligation
        .round
        .checked_add(1)
        .filter(|n| *n <= MAX_FOLLOWUP_ROUNDS)
    else {
        return plan;
    };
    let mut next = obligation.clone();
    next.round = next_round;
    next.updated_at = now_clamped;
    if next_round >= MAX_FOLLOWUP_ROUNDS {
        next.state = FollowupState::GovRequired;
        next.reason = FollowupReason::Deadline;
        next.next_check_at = None;
        plan.allocation = Some(RoundAllocation {
            round: next_round,
            owner_principal_id: owner,
            eligibility_epoch: input.current_epoch,
            reason: FollowupReason::Deadline,
        });
    } else {
        next.state = FollowupState::Pending;
        next.reason = FollowupReason::Recheck;
        next.next_check_at = Some(next_check_after(now, next.deadline_at));
        plan.allocation = Some(RoundAllocation {
            round: next_round,
            owner_principal_id: owner,
            eligibility_epoch: input.current_epoch,
            reason: FollowupReason::Recheck,
        });
    }
    plan.next_obligation = Some(next);
    plan
}

/// ACK transition for a round that is still the currently effective round.
/// A solidified `GOV_REQUIRED` state never returns to `WAITING`/`PENDING`.
pub fn acknowledge_current_round(
    obligation: &FollowupObligation,
    round: &FollowupRound,
    acked_at: DateTime<Utc>,
) -> AckOutcome {
    if obligation.state == FollowupState::GovRequired {
        return AckOutcome {
            state: FollowupState::GovRequired,
            reason: FollowupReason::Deadline,
            next_check_at: None,
        };
    }
    if acked_at >= obligation.deadline_at {
        return AckOutcome {
            state: FollowupState::GovRequired,
            reason: FollowupReason::Deadline,
            next_check_at: None,
        };
    }
    AckOutcome {
        state: FollowupState::Waiting,
        reason: round.reason,
        next_check_at: Some(next_check_after(acked_at, obligation.deadline_at)),
    }
}

/// Claim one due `UNSENT` round for a single delivery attempt. A finite lease
/// is capped at 30 seconds and the attempt count is retained across restarts.
pub fn claim_delivery(
    round: &mut FollowupRound,
    now: DateTime<Utc>,
    lease_seconds: i64,
) -> Result<(), FollowupError> {
    if lease_seconds <= 0 {
        return Err(FollowupError::InvalidInput(
            "delivery lease must be positive".into(),
        ));
    }
    if round.frozen_at.is_some() {
        return Err(FollowupError::InvalidTransition(
            "frozen followup round cannot be claimed".into(),
        ));
    }
    if round.delivery_state != RoundDeliveryState::Unsent {
        return Err(FollowupError::InvalidTransition(format!(
            "round delivery state {} cannot be claimed",
            round.delivery_state.as_str()
        )));
    }
    if round.attempt_count >= MAX_DELIVERY_ATTEMPTS {
        return Err(FollowupError::InvalidTransition(
            "round delivery attempt budget exhausted".into(),
        ));
    }
    if round
        .next_delivery_at
        .is_none_or(|next_delivery| next_delivery > now)
    {
        return Err(FollowupError::InvalidTransition(
            "round delivery is not due".into(),
        ));
    }
    let lease_seconds = lease_seconds.min(MAX_DELIVERY_LEASE_SECONDS);
    round.attempt_count += 1;
    round.delivery_state = RoundDeliveryState::InFlight;
    round.last_attempt_at = Some(now);
    round.next_delivery_at = None;
    round.lease_expires_at = Some(now + Duration::seconds(lease_seconds));
    round.updated_at = now;
    Ok(())
}

/// Record a successful peer ACK. Any attempted round may be reconciled,
/// including a frozen old round whose result arrived late; only an attempted
/// round can be acknowledged and ACK is terminal.
pub fn acknowledge_delivery(
    round: &mut FollowupRound,
    now: DateTime<Utc>,
) -> Result<bool, FollowupError> {
    if round.delivery_state == RoundDeliveryState::Acked {
        return Ok(false);
    }
    if round.attempt_count == 0 {
        return Err(FollowupError::InvalidTransition(
            "an unattempted round cannot be acknowledged".into(),
        ));
    }
    round.delivery_state = RoundDeliveryState::Acked;
    round.acked_at = Some(now);
    round.next_delivery_at = None;
    round.lease_expires_at = None;
    round.updated_at = now;
    Ok(true)
}

/// Release one failed `IN_FLIGHT` attempt: schedule the 15s/60s backoff or
/// exhaust the round after the third attempt. Delivery state is independent of
/// the external obligation state. Frozen rounds do not reschedule.
pub fn fail_delivery(round: &mut FollowupRound, now: DateTime<Utc>) -> Result<(), FollowupError> {
    if round.delivery_state != RoundDeliveryState::InFlight {
        return Err(FollowupError::InvalidTransition(format!(
            "round delivery state {} cannot fail an attempt",
            round.delivery_state.as_str()
        )));
    }
    round.lease_expires_at = None;
    if round.frozen_at.is_some() || round.attempt_count >= MAX_DELIVERY_ATTEMPTS {
        round.delivery_state = RoundDeliveryState::Exhausted;
        round.exhausted_at = Some(now);
        round.next_delivery_at = None;
        round.updated_at = now;
        return Ok(());
    }
    let last_attempt = round.last_attempt_at.unwrap_or(now);
    let next = next_delivery_after_failure(round.attempt_count, last_attempt, now)
        .unwrap_or(now);
    round.delivery_state = RoundDeliveryState::Unsent;
    round.next_delivery_at = Some(next);
    round.updated_at = now;
    Ok(())
}

/// Expire an `IN_FLIGHT` lease: the attempt is released as a failure and the
/// retained attempt count controls the next backoff/exhaustion.
pub fn release_expired_lease(
    round: &mut FollowupRound,
    now: DateTime<Utc>,
) -> Result<bool, FollowupError> {
    if round.delivery_state != RoundDeliveryState::InFlight {
        return Ok(false);
    }
    let Some(lease_expires_at) = round.lease_expires_at else {
        return Err(FollowupError::InvalidTransition(
            "in-flight round is missing its lease".into(),
        ));
    };
    if lease_expires_at > now {
        return Ok(false);
    }
    fail_delivery(round, now)?;
    Ok(true)
}

/// Freeze a round whose Owner/epoch lost eligibility. History is retained; an
/// unattempted or in-flight delivery becomes `EXHAUSTED` without rescheduling,
/// and a late ACK can still reconcile an attempted old round. Returns whether
/// anything changed.
pub fn freeze_delivery(
    round: &mut FollowupRound,
    now: DateTime<Utc>,
) -> Result<bool, FollowupError> {
    if round.frozen_at.is_some() {
        return Ok(false);
    }
    round.frozen_at = Some(now);
    round.updated_at = now;
    if round.delivery_state != RoundDeliveryState::Acked {
        round.delivery_state = RoundDeliveryState::Exhausted;
        round.exhausted_at = Some(now);
        round.next_delivery_at = None;
        round.lease_expires_at = None;
    }
    Ok(true)
}

/// Stop an in-flight delivery immediately after a deterministic protocol or
/// configuration mismatch. No further attempt is scheduled; the attempt count
/// and the unconfirmed delivery gap remain visible for reconciliation.
pub fn stop_delivery(round: &mut FollowupRound, now: DateTime<Utc>) -> Result<(), FollowupError> {
    if round.delivery_state != RoundDeliveryState::InFlight {
        return Err(FollowupError::InvalidTransition(format!(
            "round delivery state {} cannot be stopped",
            round.delivery_state.as_str()
        )));
    }
    round.delivery_state = RoundDeliveryState::Exhausted;
    round.exhausted_at = Some(now);
    round.next_delivery_at = None;
    round.lease_expires_at = None;
    round.updated_at = now;
    Ok(())
}

/// CTR-OF-007 closed request phase. Only `OWNER_FOLLOWUP` parses/serializes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OwnerFollowupPhase {
    #[serde(rename = "OWNER_FOLLOWUP")]
    OwnerFollowup,
}

impl OwnerFollowupPhase {
    pub fn as_str(self) -> &'static str {
        OWNER_FOLLOWUP_PHASE
    }
}

/// CTR-OF-007 closed JSON request body. Field order matches the wire contract;
/// serialization yields the exact original bytes retried for one round.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnerFollowupRequest {
    pub phase: OwnerFollowupPhase,
    pub workflow_instance_id: Uuid,
    pub node_visit_id: Uuid,
    pub assistance_case_id: Uuid,
    pub owner_principal_id: Uuid,
    pub round: u8,
    pub reason: FollowupReason,
}

impl OwnerFollowupRequest {
    pub fn new(
        coordinates: FollowupCoordinates,
        owner_principal_id: Uuid,
        round: u8,
        reason: FollowupReason,
    ) -> Result<Self, FollowupError> {
        if !(1..=MAX_FOLLOWUP_ROUNDS).contains(&round) {
            return Err(FollowupError::InvalidInput(format!(
                "followup round must be in 1..={MAX_FOLLOWUP_ROUNDS}"
            )));
        }
        Ok(Self {
            phase: OwnerFollowupPhase::OwnerFollowup,
            workflow_instance_id: coordinates.workflow_instance_id,
            node_visit_id: coordinates.node_visit_id,
            assistance_case_id: coordinates.assistance_case_id,
            owner_principal_id,
            round,
            reason,
        })
    }

    pub fn from_round(round: &FollowupRound) -> Result<Self, FollowupError> {
        Self::new(
            round.coordinates,
            round.owner_principal_id,
            round.round,
            round.reason,
        )
    }

    /// Unique supplementary key:
    /// `wfassist-followup-<assistanceCaseId>-<ownerPrincipalId>-<round>`.
    pub fn request_key(&self) -> String {
        format!(
            "{OWNER_FOLLOWUP_KEY_PREFIX}-{}-{}-{}",
            self.assistance_case_id, self.owner_principal_id, self.round
        )
    }

    /// Deterministic original request bytes for all retries of this round.
    pub fn to_json_bytes(&self) -> Result<Vec<u8>, FollowupError> {
        serde_json::to_vec(self)
            .map_err(|error| FollowupError::InvalidInput(format!("followup request serialization failed: {error}")))
    }
}

pub fn followup_request_key(
    assistance_case_id: Uuid,
    owner_principal_id: Uuid,
    round: u8,
) -> Result<String, FollowupError> {
    if !(1..=MAX_FOLLOWUP_ROUNDS).contains(&round) {
        return Err(FollowupError::InvalidInput(format!(
            "followup round must be in 1..={MAX_FOLLOWUP_ROUNDS}"
        )));
    }
    Ok(format!(
        "{OWNER_FOLLOWUP_KEY_PREFIX}-{assistance_case_id}-{owner_principal_id}-{round}"
    ))
}

/// Strict closed request parser. Rejects unknown/missing fields, duplicate
/// keys, non-canonical UUIDs, wrong phase/reason values and rounds outside
/// 1..=3.
pub fn parse_owner_followup_request(body: &[u8]) -> Result<OwnerFollowupRequest, FollowupError> {
    let request: OwnerFollowupRequest = serde_json::from_slice(body)
        .map_err(|error| FollowupError::InvalidInput(format!("invalid followup request: {error}")))?;
    if !(1..=MAX_FOLLOWUP_ROUNDS).contains(&request.round) {
        return Err(FollowupError::InvalidInput(format!(
            "followup round must be in 1..={MAX_FOLLOWUP_ROUNDS}"
        )));
    }
    let raw: serde_json::Value = serde_json::from_slice(body)
        .map_err(|error| FollowupError::InvalidInput(format!("invalid followup request: {error}")))?;
    let canonical = serde_json::to_value(&request)
        .map_err(|error| FollowupError::InvalidInput(format!("invalid followup request: {error}")))?;
    for field in [
        "workflowInstanceId",
        "nodeVisitId",
        "assistanceCaseId",
        "ownerPrincipalId",
    ] {
        if raw.get(field).and_then(|value| value.as_str())
            != canonical.get(field).and_then(|value| value.as_str())
        {
            return Err(FollowupError::InvalidInput(
                "followup request ids must be canonical lowercase UUIDs".into(),
            ));
        }
    }
    Ok(request)
}

/// Closed CTR-OF-007 acknowledgement body:
/// `{"ok":true,"requestId":"<exact-followup-key>"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OwnerFollowupAckBody {
    ok: bool,
    request_id: String,
}

pub fn parse_owner_followup_ack(
    body: &[u8],
    expected_request_key: &str,
) -> Result<(), FollowupError> {
    let ack: OwnerFollowupAckBody = serde_json::from_slice(body)
        .map_err(|error| FollowupError::InvalidInput(format!("invalid followup acknowledgement: {error}")))?;
    if !ack.ok {
        return Err(FollowupError::InvalidInput(
            "followup acknowledgement is not ok".into(),
        ));
    }
    if ack.request_id != expected_request_key {
        return Err(FollowupError::InvalidInput(
            "followup acknowledgement requestId mismatch".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowupResponseClass {
    Accepted,
    Unauthorized,
    Retryable,
    DeterministicMismatch,
}

/// Classify one follow-up HTTP response. Only HTTP 200 with the exact closed
/// JSON acknowledgement is success; 401 invalidates the cached token and is
/// retryable; 408/429/5xx are retryable; every other status (including
/// redirects, 2xx other than 200 and other 4xx) or a malformed/wrong-key 200
/// body is a deterministic protocol/config mismatch that stops further sends.
pub fn classify_followup_response(
    status: u16,
    body: &[u8],
    expected_request_key: &str,
) -> FollowupResponseClass {
    match status {
        200 => match parse_owner_followup_ack(body, expected_request_key) {
            Ok(()) => FollowupResponseClass::Accepted,
            Err(_) => FollowupResponseClass::DeterministicMismatch,
        },
        401 => FollowupResponseClass::Unauthorized,
        408 | 429 => FollowupResponseClass::Retryable,
        500..=599 => FollowupResponseClass::Retryable,
        _ => FollowupResponseClass::DeterministicMismatch,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowupSendEligibility {
    Sendable,
    NotDue,
    Stale,
}

/// Re-verify one round before send: current Case-derived obligation, Owner
/// eligibility and epoch, valid round/reason and the fixed deadline. Ordinary
/// rounds expire at the hard deadline; a `DEADLINE` round may still retry
/// (15s/60s, at most 3 attempts) driven solely by its delivery state, even
/// after the obligation solidified `GOV_REQUIRED`.
pub fn delivery_eligibility(
    obligation: &FollowupObligation,
    round: &FollowupRound,
    current_owner: Option<Uuid>,
    current_epoch: i64,
    now: DateTime<Utc>,
) -> FollowupSendEligibility {
    if !round_fence_matches(round, obligation, current_owner, current_epoch) {
        return FollowupSendEligibility::Stale;
    }
    if round.reason != obligation.reason {
        return FollowupSendEligibility::Stale;
    }
    if round.reason != FollowupReason::Deadline && now >= obligation.deadline_at {
        return FollowupSendEligibility::Stale;
    }
    if round.delivery_state != RoundDeliveryState::Unsent {
        return FollowupSendEligibility::NotDue;
    }
    if round.attempt_count >= MAX_DELIVERY_ATTEMPTS {
        return FollowupSendEligibility::Stale;
    }
    if round
        .next_delivery_at
        .is_some_and(|next_delivery| next_delivery <= now)
    {
        FollowupSendEligibility::Sendable
    } else {
        FollowupSendEligibility::NotDue
    }
}

/// Compute the obligation update after a round ACK. `None` means the ACK only
/// reconciles a non-current/frozen old round or the obligation already
/// solidified `GOV_REQUIRED`, which must never be rewritten.
pub fn obligation_after_ack(
    obligation: &FollowupObligation,
    round: &FollowupRound,
    current_owner: Option<Uuid>,
    current_epoch: i64,
    acked_at: DateTime<Utc>,
) -> Option<FollowupObligation> {
    if !round_fence_matches(round, obligation, current_owner, current_epoch) {
        return None;
    }
    if obligation.state == FollowupState::GovRequired {
        return None;
    }
    let outcome = acknowledge_current_round(obligation, round, acked_at);
    let mut next = obligation.clone();
    next.state = outcome.state;
    next.reason = outcome.reason;
    next.next_check_at = outcome.next_check_at;
    next.updated_at = std::cmp::max(acked_at, obligation.updated_at);
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(minutes: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 17, 10, 0, 0).unwrap()
            + Duration::minutes(minutes)
    }

    fn ids() -> (Uuid, Uuid, Uuid, Uuid) {
        (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4())
    }

    fn coordinates() -> FollowupCoordinates {
        let (domain_id, workflow_instance_id, node_visit_id, assistance_case_id) = ids();
        FollowupCoordinates {
            domain_id,
            workflow_instance_id,
            node_visit_id,
            assistance_case_id,
        }
    }

    fn input(
        owner: Option<Uuid>,
        epoch: i64,
        unresolved: bool,
        now: DateTime<Utc>,
    ) -> ProgressInput {
        ProgressInput {
            current_owner: owner,
            current_epoch: epoch,
            unresolved_for_current_owner: unresolved,
            now,
        }
    }

    #[test]
    fn initial_row_waits_for_first_check_at_fifteen_minutes() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let plan = initial_plan(coords, Some(owner), 7, t(0), t(1));
        assert_eq!(plan.obligation.round, 0);
        assert_eq!(plan.obligation.state, FollowupState::Waiting);
        assert_eq!(plan.obligation.reason, FollowupReason::Recheck);
        assert_eq!(plan.obligation.deadline_at, t(60));
        assert_eq!(plan.obligation.next_check_at, Some(t(15)));
        assert!(plan.initial_round.is_none());
    }

    #[test]
    fn first_discovery_after_deadline_starts_at_round_one_deadline() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let plan = initial_plan(coords, Some(owner), 3, t(0), t(61));
        assert_eq!(plan.obligation.round, 1);
        assert_eq!(plan.obligation.state, FollowupState::GovRequired);
        assert_eq!(plan.obligation.reason, FollowupReason::Deadline);
        assert_eq!(plan.obligation.deadline_at, t(60));
        assert_eq!(plan.obligation.next_check_at, None);
        let allocated = plan.initial_round.expect("deadline round");
        assert_eq!(allocated.round, 1);
        assert_eq!(allocated.reason, FollowupReason::Deadline);
        assert_eq!(allocated.owner_principal_id, owner);
    }

    #[test]
    fn due_waiting_opens_normal_pending_round_and_clamps_next_check() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let obligation = initial_obligation(coords, Some(owner), 2, t(0), t(1));
        let plan = plan_progress(&obligation, &input(Some(owner), 2, false, t(15)));
        let next = plan.next_obligation.expect("round 1");
        assert_eq!(next.round, 1);
        assert_eq!(next.state, FollowupState::Pending);
        assert_eq!(next.reason, FollowupReason::Recheck);
        assert_eq!(next.next_check_at, Some(t(30)));
        let allocated = plan.allocation.expect("round allocation");
        assert_eq!(allocated.round, 1);
        assert_eq!(allocated.reason, FollowupReason::Recheck);
    }

    #[test]
    fn ack_returns_to_waiting_with_same_owner_round_reason_and_15m_cadence() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 4,
            round: 1,
            state: FollowupState::Pending,
            reason: FollowupReason::OwnerChanged,
            deadline_at: t(60),
            next_check_at: Some(t(30)),
            created_at: t(1),
            updated_at: t(15),
        };
        let mut round = FollowupRound::unsent(
            coords,
            1,
            owner,
            4,
            FollowupReason::OwnerChanged,
            t(15),
        )
        .unwrap();
        claim_delivery(&mut round, t(15), 30).unwrap();
        assert!(acknowledge_delivery(&mut round, t(16)).unwrap());
        assert_eq!(round.delivery_state, RoundDeliveryState::Acked);

        let outcome = acknowledge_current_round(&obligation, &round, t(16));
        assert_eq!(outcome.state, FollowupState::Waiting);
        assert_eq!(outcome.reason, FollowupReason::OwnerChanged);
        assert_eq!(outcome.next_check_at, Some(t(31)));
        assert_eq!(outcome.next_check_at, Some(next_check_after(t(16), obligation.deadline_at)));
    }

    #[test]
    fn ack_near_deadline_clamps_to_deadline_not_past_it() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let obligation = initial_obligation(coords, Some(owner), 1, t(0), t(0));
        let round = FollowupRound::unsent(coords, 1, owner, 1, FollowupReason::Recheck, t(50)).unwrap();
        let outcome = acknowledge_current_round(&obligation, &round, t(50));
        assert_eq!(outcome.next_check_at, Some(t(60)));
        let late = acknowledge_current_round(&obligation, &round, t(60));
        assert_eq!(late.state, FollowupState::GovRequired);
        assert_eq!(late.reason, FollowupReason::Deadline);
        assert_eq!(late.next_check_at, None);
    }

    #[test]
    fn third_round_or_deadline_solidifies_gov_required_deadline() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        // Scheduling round 3 from waiting round 2 is itself the handoff.
        let waiting_two = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 1,
            round: 2,
            state: FollowupState::Waiting,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(45)),
            created_at: t(0),
            updated_at: t(30),
        };
        let plan = plan_progress(&waiting_two, &input(Some(owner), 1, false, t(45)));
        let next = plan.next_obligation.expect("handoff");
        assert_eq!(next.round, 3);
        assert_eq!(next.state, FollowupState::GovRequired);
        assert_eq!(next.reason, FollowupReason::Deadline);
        assert_eq!(next.next_check_at, None);
        assert_eq!(plan.allocation.unwrap().reason, FollowupReason::Deadline);

        // Hard deadline with still only round 1 waiting is also immediate handoff.
        let waiting_one = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 1,
            round: 1,
            state: FollowupState::Waiting,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(55)),
            created_at: t(0),
            updated_at: t(40),
        };
        let plan = plan_progress(&waiting_one, &input(Some(owner), 1, false, t(60)));
        let next = plan.next_obligation.expect("deadline");
        assert_eq!(next.round, 2);
        assert_eq!(next.state, FollowupState::GovRequired);
        assert_eq!(next.reason, FollowupReason::Deadline);
        assert_eq!(next.next_check_at, None);
        assert_eq!(plan.allocation.unwrap().round, 2);
    }

    #[test]
    fn gov_required_never_flips_back_to_pending() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 1,
            round: 3,
            state: FollowupState::GovRequired,
            reason: FollowupReason::Deadline,
            deadline_at: t(60),
            next_check_at: None,
            created_at: t(0),
            updated_at: t(45),
        };
        let plan = plan_progress(&obligation, &input(Some(owner), 1, false, t(200)));
        assert_eq!(plan, ProgressPlan::default());
        let stale_round = FollowupRound::unsent(
            coords,
            3,
            owner,
            1,
            FollowupReason::Deadline,
            t(45),
        )
        .unwrap();
        let outcome = acknowledge_current_round(&obligation, &stale_round, t(50));
        assert_eq!(outcome.state, FollowupState::GovRequired);
        assert_eq!(outcome.reason, FollowupReason::Deadline);
        assert_eq!(outcome.next_check_at, None);
    }

    #[test]
    fn owner_change_freezes_old_round_and_allocates_owner_changed_next_round() {
        let coords = coordinates();
        let old_owner = Uuid::new_v4();
        let new_owner = Uuid::new_v4();
        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(old_owner),
            eligibility_epoch: 2,
            round: 1,
            state: FollowupState::Pending,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(30)),
            created_at: t(0),
            updated_at: t(15),
        };
        let plan = plan_progress(&obligation, &input(Some(new_owner), 3, false, t(20)));
        assert_eq!(plan.freeze_round, Some(1));
        let allocated = plan.allocation.expect("round 2");
        assert_eq!(allocated.round, 2);
        assert_eq!(allocated.reason, FollowupReason::OwnerChanged);
        assert_eq!(allocated.owner_principal_id, new_owner);
        assert_eq!(allocated.eligibility_epoch, 3);
        let next = plan.next_obligation.expect("updated obligation");
        assert_eq!(next.owner_principal_id, Some(new_owner));
        assert_eq!(next.eligibility_epoch, 3);
        assert_eq!(next.round, 2);
        assert_eq!(next.state, FollowupState::Pending);
        assert_eq!(next.reason, FollowupReason::OwnerChanged);
        assert_eq!(next.deadline_at, t(60));
    }

    #[test]
    fn unrelated_owner_unchanged_does_not_reset_clock_or_duplicate() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let waiting = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 2,
            round: 1,
            state: FollowupState::Waiting,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(31)),
            created_at: t(0),
            updated_at: t(16),
        };
        // Before the due time there is nothing to schedule.
        assert_eq!(
            plan_progress(&waiting, &input(Some(owner), 2, false, t(30))),
            ProgressPlan::default()
        );
        // PENDING is delivery-driven; no duplicate round is opened.
        let mut pending = waiting.clone();
        pending.state = FollowupState::Pending;
        pending.next_check_at = Some(t(31));
        assert_eq!(
            plan_progress(&pending, &input(Some(owner), 2, false, t(50))),
            ProgressPlan::default()
        );
    }

    #[test]
    fn a_to_b_to_a_epoch_fence_cannot_revive_old_round() {
        let coords = coordinates();
        let owner_a = Uuid::new_v4();
        let owner_b = Uuid::new_v4();
        let mut old_round = FollowupRound::unsent(
            coords,
            1,
            owner_a,
            2,
            FollowupReason::Recheck,
            t(15),
        )
        .unwrap();
        claim_delivery(&mut old_round, t(15), 30).unwrap();
        freeze_delivery(&mut old_round, t(20)).unwrap();
        assert!(old_round.frozen_at.is_some());
        assert_eq!(old_round.delivery_state, RoundDeliveryState::Exhausted);
        assert!(is_unresolved_delivery(&old_round));

        // A returns with a newer eligibility epoch; the old round stays
        // frozen and is not eligible even though the principal is A again.
        assert!(!owner_fence_matches(
            Some(owner_a),
            2,
            Some(owner_a),
            4
        ));
        let legacy_obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner_a),
            eligibility_epoch: 2,
            round: 1,
            state: FollowupState::Waiting,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(30)),
            created_at: t(0),
            updated_at: t(20),
        };
        assert!(!round_fence_matches(
            &old_round,
            &legacy_obligation,
            Some(owner_a),
            4
        ));

        // The old principal has an unresolved old key, so no new key is minted.
        let plan = plan_progress(
            &legacy_obligation,
            &input(Some(owner_a), 4, true, t(30)),
        );
        assert_eq!(plan.freeze_round, Some(1));
        assert!(plan.allocation.is_none());

        // B can receive the next round because B has no unresolved old key.
        let via_b = plan_progress(
            &legacy_obligation,
            &input(Some(owner_b), 4, false, t(30)),
        );
        assert_eq!(via_b.freeze_round, Some(1));
        let allocated = via_b.allocation.expect("owner changed round");
        assert_eq!(allocated.owner_principal_id, owner_b);
        assert_eq!(allocated.reason, FollowupReason::OwnerChanged);
    }

    #[test]
    fn owner_change_on_second_round_goes_directly_to_deadline_handoff() {
        let coords = coordinates();
        let old_owner = Uuid::new_v4();
        let new_owner = Uuid::new_v4();
        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(old_owner),
            eligibility_epoch: 2,
            round: 2,
            state: FollowupState::Waiting,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(45)),
            created_at: t(0),
            updated_at: t(30),
        };
        let plan = plan_progress(&obligation, &input(Some(new_owner), 3, false, t(35)));
        let next = plan.next_obligation.expect("handoff");
        assert_eq!(next.state, FollowupState::GovRequired);
        assert_eq!(next.reason, FollowupReason::Deadline);
        assert_eq!(next.next_check_at, None);
        assert_eq!(next.round, 3);
        assert_eq!(next.owner_principal_id, Some(new_owner));
        assert_eq!(plan.allocation.unwrap().reason, FollowupReason::Deadline);
    }

    #[test]
    fn owner_loss_freezes_delivery_but_deadline_still_solidifies() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 2,
            round: 1,
            state: FollowupState::Pending,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(30)),
            created_at: t(0),
            updated_at: t(15),
        };
        let before_deadline = plan_progress(&obligation, &input(None, 3, false, t(20)));
        assert_eq!(before_deadline.freeze_round, Some(1));
        assert!(before_deadline.allocation.is_none());
        assert!(before_deadline.next_obligation.is_none());

        let at_deadline = plan_progress(&obligation, &input(None, 3, false, t(60)));
        let next = at_deadline.next_obligation.expect("handoff without owner");
        assert_eq!(next.state, FollowupState::GovRequired);
        assert_eq!(next.reason, FollowupReason::Deadline);
        assert_eq!(next.next_check_at, None);
        assert_eq!(next.owner_principal_id, Some(owner));
        assert!(at_deadline.allocation.is_none());
    }

    #[test]
    fn delivery_attempts_backoff_and_exhaust_without_touching_state() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let mut round = FollowupRound::unsent(
            coords,
            1,
            owner,
            1,
            FollowupReason::Recheck,
            t(0),
        )
        .unwrap();
        // Attempt 1 -> fail -> 15s backoff.
        claim_delivery(&mut round, t(0), 60).unwrap();
        assert_eq!(round.attempt_count, 1);
        assert_eq!(round.lease_expires_at, Some(t(0) + Duration::seconds(30)));
        fail_delivery(&mut round, t(0) + Duration::seconds(5)).unwrap();
        assert_eq!(round.delivery_state, RoundDeliveryState::Unsent);
        assert_eq!(round.next_delivery_at, Some(t(0) + Duration::seconds(15)));
        // Before backoff expires the round is not claimable.
        assert!(claim_delivery(&mut round, t(0) + Duration::seconds(10), 30).is_err());

        // Attempt 2 -> fail -> 60s backoff.
        claim_delivery(&mut round, t(0) + Duration::seconds(15), 30).unwrap();
        assert_eq!(round.attempt_count, 2);
        fail_delivery(&mut round, t(0) + Duration::seconds(16)).unwrap();
        assert_eq!(round.next_delivery_at, Some(t(0) + Duration::seconds(75)));
        // Attempt 3 -> fail -> EXHAUSTED.
        claim_delivery(&mut round, t(0) + Duration::seconds(75), 30).unwrap();
        assert_eq!(round.attempt_count, 3);
        fail_delivery(&mut round, t(0) + Duration::seconds(80)).unwrap();
        assert_eq!(round.delivery_state, RoundDeliveryState::Exhausted);
        assert_eq!(round.next_delivery_at, None);
        assert!(claim_delivery(&mut round, t(0) + Duration::seconds(200), 30).is_err());
    }

    #[test]
    fn expired_lease_releases_attempt_for_next_backoff() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let mut round = FollowupRound::unsent(
            coords,
            1,
            owner,
            1,
            FollowupReason::Recheck,
            t(0),
        )
        .unwrap();
        claim_delivery(&mut round, t(0), 30).unwrap();
        // Lease still live: no release.
        assert!(!release_expired_lease(&mut round, t(0) + Duration::seconds(29)).unwrap());
        assert!(release_expired_lease(&mut round, t(0) + Duration::seconds(30)).unwrap());
        assert_eq!(round.attempt_count, 1);
        assert_eq!(round.delivery_state, RoundDeliveryState::Unsent);
        assert_eq!(round.next_delivery_at, Some(t(0) + Duration::seconds(30)));
    }

    #[test]
    fn late_ack_only_reconciles_old_round_and_never_revives_it() {
        let coords = coordinates();
        let old_owner = Uuid::new_v4();
        let mut old_round = FollowupRound::unsent(
            coords,
            1,
            old_owner,
            1,
            FollowupReason::Recheck,
            t(15),
        )
        .unwrap();
        claim_delivery(&mut old_round, t(15), 30).unwrap();
        freeze_delivery(&mut old_round, t(20)).unwrap();

        // New obligation/round already belongs to the replacement Owner.
        let new_round = FollowupRound::unsent(
            coords,
            2,
            Uuid::new_v4(),
            2,
            FollowupReason::OwnerChanged,
            t(20),
        )
        .unwrap();
        assert!(acknowledge_delivery(&mut old_round, t(25)).unwrap());
        assert_eq!(old_round.delivery_state, RoundDeliveryState::Acked);
        assert_eq!(old_round.acked_at, Some(t(25)));
        assert!(old_round.frozen_at.is_some());
        assert_eq!(new_round.delivery_state, RoundDeliveryState::Unsent);
        assert_eq!(new_round.attempt_count, 0);

        let new_obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(new_round.owner_principal_id),
            eligibility_epoch: 2,
            round: 2,
            state: FollowupState::Pending,
            reason: FollowupReason::OwnerChanged,
            deadline_at: t(60),
            next_check_at: Some(t(35)),
            created_at: t(0),
            updated_at: t(20),
        };
        assert!(!round_is_current(&new_obligation, &old_round));
        // Replay is idempotent.
        assert!(!acknowledge_delivery(&mut old_round, t(26)).unwrap());
    }

    #[test]
    fn deadline_round_retries_are_driven_by_delivery_state_under_gov_required() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let mut round = FollowupRound::unsent(
            coords,
            3,
            owner,
            1,
            FollowupReason::Deadline,
            t(45),
        )
        .unwrap();
        // External obligation is already GOV_REQUIRED. Delivery still retries.
        claim_delivery(&mut round, t(45), 30).unwrap();
        fail_delivery(&mut round, t(45) + Duration::seconds(5)).unwrap();
        assert_eq!(round.delivery_state, RoundDeliveryState::Unsent);
        assert_eq!(round.next_delivery_at, Some(t(45) + Duration::seconds(15)));
        claim_delivery(&mut round, t(45) + Duration::seconds(15), 30).unwrap();
        acknowledge_delivery(&mut round, t(45) + Duration::seconds(20)).unwrap();
        assert_eq!(round.delivery_state, RoundDeliveryState::Acked);

        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 1,
            round: 3,
            state: FollowupState::GovRequired,
            reason: FollowupReason::Deadline,
            deadline_at: t(60),
            next_check_at: None,
            created_at: t(0),
            updated_at: t(45),
        };
        let outcome = acknowledge_current_round(&obligation, &round, t(45) + Duration::seconds(20));
        assert_eq!(outcome.state, FollowupState::GovRequired);
    }

    #[test]
    fn effective_read_derives_deadline_and_hides_lost_owner() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let obligation = initial_obligation(coords, Some(owner), 5, t(0), t(1));
        // Stored still WAITING, but an authorized read after deadline derives
        // the handoff without waiting for a worker.
        let effective = effective_obligation_at(&obligation, t(60));
        assert_eq!(effective.state, FollowupState::GovRequired);
        assert_eq!(effective.reason, FollowupReason::Deadline);
        assert_eq!(effective.next_check_at, None);
        assert_eq!(effective.deadline_at, t(60));
        assert_eq!(effective.round, 0);

        let view = current_view_at(&obligation, Some(owner), 5, t(5)).unwrap();
        assert_eq!(view.state, FollowupState::Waiting);
        assert_eq!(view.reason, FollowupReason::Recheck);
        let expired = current_view_at(&obligation, Some(owner), 5, t(60)).unwrap();
        assert_eq!(expired.state, FollowupState::GovRequired);
        assert_eq!(expired.next_check_at, None);
        // Lost role or changed epoch is not visible as current responsibility.
        assert!(current_view_at(&obligation, Some(Uuid::new_v4()), 5, t(5)).is_none());
        assert!(current_view_at(&obligation, Some(owner), 6, t(5)).is_none());
        assert!(current_view_at(&obligation, None, 5, t(5)).is_none());
    }

    #[test]
    fn ctr_of_006_projection_hides_old_owner_and_never_reassigns_old_round() {
        let coords = coordinates();
        let old_owner = Uuid::new_v4();
        let new_owner = Uuid::new_v4();
        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(old_owner),
            eligibility_epoch: 2,
            round: 1,
            state: FollowupState::Pending,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(30)),
            created_at: t(0),
            updated_at: t(15),
        };

        let own = project_owner_followup_at(
            Some(&obligation),
            coords,
            Some(old_owner),
            2,
            t(20),
            FollowupGapFacts::default(),
        );
        let view = own.owner_followup.expect("current owner sees own round");
        assert_eq!(view.owner_principal_id, old_owner);
        assert_eq!(view.round, 1);
        assert!(own.owner_followup_gap.is_none());

        let takeover = project_owner_followup_at(
            Some(&obligation),
            coords,
            Some(new_owner),
            3,
            t(20),
            FollowupGapFacts::default(),
        );
        assert!(
            takeover.owner_followup.is_none(),
            "new owner must not inherit the old round"
        );
        assert_eq!(
            takeover.owner_followup_gap,
            Some(OwnerFollowupGap::new(OwnerFollowupGapKind::AuthorityMissing))
        );

        // A -> B -> A with a newer eligibility epoch still cannot revive it.
        let revived = project_owner_followup_at(
            Some(&obligation),
            coords,
            Some(old_owner),
            4,
            t(20),
            FollowupGapFacts::default(),
        );
        assert!(revived.owner_followup.is_none());
        assert_eq!(
            revived.owner_followup_gap,
            Some(OwnerFollowupGap::new(OwnerFollowupGapKind::AuthorityMissing))
        );

        // A row for another R is never attributed to this Case.
        let mut other = coords;
        other.node_visit_id = Uuid::new_v4();
        assert_eq!(
            project_owner_followup_at(
                Some(&obligation),
                other,
                Some(old_owner),
                2,
                t(20),
                FollowupGapFacts::default(),
            ),
            OwnerFollowupProjection::default()
        );
    }

    #[test]
    fn ctr_of_006_gap_priority_follows_closed_order() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let other_owner = Uuid::new_v4();
        let waiting = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 1,
            round: 0,
            state: FollowupState::Waiting,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(15)),
            created_at: t(0),
            updated_at: t(0),
        };
        let handed_off = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 1,
            round: 3,
            state: FollowupState::GovRequired,
            reason: FollowupReason::Deadline,
            deadline_at: t(60),
            next_check_at: None,
            created_at: t(0),
            updated_at: t(45),
        };
        let all = FollowupGapFacts {
            delivery_unknown: true,
            source_unverified: true,
            no_disposition: true,
        };

        // Authority mismatch outranks every other verifiable fact.
        let gap = project_owner_followup_at(
            Some(&waiting),
            coords,
            Some(other_owner),
            1,
            t(20),
            all,
        )
        .owner_followup_gap
        .expect("authority gap");
        assert_eq!(gap.kind, OwnerFollowupGapKind::AuthorityMissing);
        assert_eq!(gap.next_action, OwnerFollowupGapNextAction::RestoreAuthority);

        // Then delivery, source, and finally no effective disposition.
        let delivery = project_owner_followup_at(
            Some(&handed_off),
            coords,
            Some(owner),
            1,
            t(61),
            all,
        )
        .owner_followup_gap
        .expect("delivery gap");
        assert_eq!(delivery.kind, OwnerFollowupGapKind::DeliveryUnknown);
        assert_eq!(delivery.next_action, OwnerFollowupGapNextAction::Reconcile);

        let source = project_owner_followup_at(
            Some(&handed_off),
            coords,
            Some(owner),
            1,
            t(61),
            FollowupGapFacts {
                delivery_unknown: false,
                source_unverified: true,
                no_disposition: true,
            },
        )
        .owner_followup_gap
        .expect("source gap");
        assert_eq!(source.kind, OwnerFollowupGapKind::SourceUnverified);
        assert_eq!(source.next_action, OwnerFollowupGapNextAction::Reconcile);

        let disposition = project_owner_followup_at(
            Some(&handed_off),
            coords,
            Some(owner),
            1,
            t(61),
            FollowupGapFacts {
                no_disposition: true,
                ..FollowupGapFacts::default()
            },
        )
        .owner_followup_gap
        .expect("disposition gap");
        assert_eq!(disposition.kind, OwnerFollowupGapKind::NoDisposition);
        assert_eq!(disposition.next_action, OwnerFollowupGapNextAction::ReviewOrBind);

        // Pending-reconcile surfaces a source gap even before handoff, while a
        // healthy waiting obligation with no reconcile fact stays quiet.
        let waiting_source = project_owner_followup_at(
            Some(&waiting),
            coords,
            Some(owner),
            1,
            t(20),
            FollowupGapFacts {
                source_unverified: true,
                ..FollowupGapFacts::default()
            },
        );
        assert!(
            waiting_source.owner_followup.is_some(),
            "the current owner still sees the active responsibility"
        );
        assert_eq!(
            waiting_source.owner_followup_gap.unwrap().kind,
            OwnerFollowupGapKind::SourceUnverified
        );
        let healthy = project_owner_followup_at(
            Some(&waiting),
            coords,
            Some(owner),
            1,
            t(20),
            FollowupGapFacts {
                no_disposition: true,
                ..FollowupGapFacts::default()
            },
        );
        assert!(healthy.owner_followup.is_some());
        assert!(healthy.owner_followup_gap.is_none());

        // At handoff the deadline is derived without a worker write, and an
        // already-effective disposition needs no gap.
        let derived = project_owner_followup_at(
            Some(&waiting),
            coords,
            Some(owner),
            1,
            t(60),
            FollowupGapFacts {
                no_disposition: true,
                ..FollowupGapFacts::default()
            },
        );
        let view = derived.owner_followup.expect("derived handoff view");
        assert_eq!(view.state, FollowupState::GovRequired);
        assert_eq!(view.reason, FollowupReason::Deadline);
        assert_eq!(view.next_check_at, None);
        assert_eq!(
            derived.owner_followup_gap.unwrap().kind,
            OwnerFollowupGapKind::NoDisposition
        );
        let disposed = project_owner_followup_at(
            Some(&handed_off),
            coords,
            Some(owner),
            1,
            t(61),
            FollowupGapFacts::default(),
        );
        assert!(disposed.owner_followup.is_some());
        assert!(disposed.owner_followup_gap.is_none());
    }

    #[test]
    fn ctr_of_006_projection_serializes_rfc3339_and_closed_enums() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 7,
            round: 0,
            state: FollowupState::Waiting,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(15)),
            created_at: t(1),
            updated_at: t(1),
        };
        let projection = project_owner_followup_at(
            Some(&obligation),
            coords,
            Some(owner),
            7,
            t(5),
            FollowupGapFacts::default(),
        );
        let value = serde_json::to_value(&projection).unwrap();
        let followup = &value["ownerFollowup"];
        assert_eq!(
            followup["ownerPrincipalId"],
            serde_json::json!(owner.to_string())
        );
        assert_eq!(followup["round"], serde_json::json!(0));
        assert_eq!(followup["reason"], serde_json::json!("RECHECK"));
        assert_eq!(followup["state"], serde_json::json!("WAITING"));
        for key in ["deadlineAt", "nextCheckAt"] {
            let text = followup[key].as_str().unwrap();
            assert!(text.ends_with('Z'), "{key} must be UTC RFC3339: {text}");
            assert_eq!(
                DateTime::parse_from_rfc3339(text)
                    .unwrap()
                    .offset()
                    .local_minus_utc(),
                0
            );
        }
        assert_eq!(
            followup["deadlineAt"],
            serde_json::json!("2026-12-17T11:00:00Z")
        );
        assert_eq!(
            followup["nextCheckAt"],
            serde_json::json!("2026-12-17T10:15:00Z")
        );
        assert!(value.get("ownerFollowupGap").is_none());

        for (kind, next, kind_text, next_text) in [
            (
                OwnerFollowupGapKind::AuthorityMissing,
                OwnerFollowupGapNextAction::RestoreAuthority,
                "AUTHORITY_MISSING",
                "RESTORE_AUTHORITY",
            ),
            (
                OwnerFollowupGapKind::DeliveryUnknown,
                OwnerFollowupGapNextAction::Reconcile,
                "DELIVERY_UNKNOWN",
                "RECONCILE",
            ),
            (
                OwnerFollowupGapKind::SourceUnverified,
                OwnerFollowupGapNextAction::Reconcile,
                "SOURCE_UNVERIFIED",
                "RECONCILE",
            ),
            (
                OwnerFollowupGapKind::NoDisposition,
                OwnerFollowupGapNextAction::ReviewOrBind,
                "NO_DISPOSITION",
                "REVIEW_OR_BIND",
            ),
        ] {
            let gap = OwnerFollowupGap::new(kind);
            assert_eq!(gap.next_action, next);
            assert_eq!(kind.as_str(), kind_text);
            assert_eq!(next.as_str(), next_text);
            assert_eq!(
                serde_json::to_value(&gap).unwrap(),
                serde_json::json!({"kind": kind_text, "nextAction": next_text})
            );
        }

        let handed_off = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 7,
            round: 3,
            state: FollowupState::GovRequired,
            reason: FollowupReason::Deadline,
            deadline_at: t(60),
            next_check_at: None,
            created_at: t(1),
            updated_at: t(45),
        };
        let handoff_projection = project_owner_followup_at(
            Some(&handed_off),
            coords,
            Some(owner),
            7,
            t(61),
            FollowupGapFacts {
                no_disposition: true,
                ..FollowupGapFacts::default()
            },
        );
        let value = serde_json::to_value(&handoff_projection).unwrap();
        assert_eq!(value["ownerFollowup"]["round"], serde_json::json!(3));
        assert_eq!(value["ownerFollowup"]["state"], serde_json::json!("GOV_REQUIRED"));
        assert_eq!(value["ownerFollowup"]["reason"], serde_json::json!("DEADLINE"));
        assert!(value["ownerFollowup"]["nextCheckAt"].is_null());
        assert_eq!(
            value["ownerFollowupGap"],
            serde_json::json!({
                "kind": "NO_DISPOSITION",
                "nextAction": "REVIEW_OR_BIND"
            })
        );
    }

    #[test]
    fn deadline_solidifies_with_unresolved_delivery_without_new_key_for_same_owner() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 1,
            round: 1,
            state: FollowupState::Pending,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(30)),
            created_at: t(0),
            updated_at: t(15),
        };
        let plan = plan_progress(&obligation, &input(Some(owner), 1, true, t(60)));
        let next = plan.next_obligation.expect("solidified");
        assert_eq!(next.state, FollowupState::GovRequired);
        assert_eq!(next.reason, FollowupReason::Deadline);
        assert_eq!(next.next_check_at, None);
        assert_eq!(next.round, 1, "no unattributed new round row");
        assert!(plan.allocation.is_none());
    }

    #[test]
    fn ctr_of_007_request_body_is_closed_and_key_is_exact() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let request =
            OwnerFollowupRequest::new(coords, owner, 1, FollowupReason::Recheck).unwrap();
        let key = format!(
            "wfassist-followup-{}-{}-1",
            coords.assistance_case_id, owner
        );
        assert_eq!(request.request_key(), key);
        assert_eq!(
            followup_request_key(coords.assistance_case_id, owner, 1).unwrap(),
            key
        );
        let bytes = request.to_json_bytes().unwrap();
        let expected = format!(
            r#"{{"phase":"OWNER_FOLLOWUP","workflowInstanceId":"{}","nodeVisitId":"{}","assistanceCaseId":"{}","ownerPrincipalId":"{}","round":1,"reason":"RECHECK"}}"#,
            coords.workflow_instance_id,
            coords.node_visit_id,
            coords.assistance_case_id,
            owner
        );
        assert_eq!(String::from_utf8(bytes.clone()).unwrap(), expected);
        assert_eq!(parse_owner_followup_request(&bytes).unwrap(), request);
        // Retrying the same round re-serializes identical original bytes.
        assert_eq!(request.to_json_bytes().unwrap(), bytes);
        assert_eq!(
            OwnerFollowupRequest::new(coords, owner, 2, FollowupReason::OwnerChanged)
                .unwrap()
                .request_key(),
            format!(
                "wfassist-followup-{}-{}-2",
                coords.assistance_case_id, owner
            )
        );
        assert_eq!(
            OwnerFollowupRequest::new(coords, owner, 3, FollowupReason::Deadline)
                .unwrap()
                .to_json_bytes()
                .unwrap(),
            format!(
                r#"{{"phase":"OWNER_FOLLOWUP","workflowInstanceId":"{}","nodeVisitId":"{}","assistanceCaseId":"{}","ownerPrincipalId":"{}","round":3,"reason":"DEADLINE"}}"#,
                coords.workflow_instance_id,
                coords.node_visit_id,
                coords.assistance_case_id,
                owner
            )
            .into_bytes()
        );

        // Closed set: invalid rounds never construct a key or body.
        assert!(OwnerFollowupRequest::new(coords, owner, 0, FollowupReason::Recheck).is_err());
        assert!(OwnerFollowupRequest::new(coords, owner, 4, FollowupReason::Recheck).is_err());
        assert!(followup_request_key(coords.assistance_case_id, owner, 0).is_err());
        assert!(followup_request_key(coords.assistance_case_id, owner, 4).is_err());

        let text = String::from_utf8(bytes.clone()).unwrap();
        let extra_field = text.replace('}', r#","extra":true}"#);
        assert!(parse_owner_followup_request(extra_field.as_bytes()).is_err());
        let wrong_phase = text.replace("OWNER_FOLLOWUP", "OWNER_ASSISTANCE");
        assert!(parse_owner_followup_request(wrong_phase.as_bytes()).is_err());
        let wrong_reason = text.replace("RECHECK", "OTHER");
        assert!(parse_owner_followup_request(wrong_reason.as_bytes()).is_err());
        let uppercase_id = text.replace(
            &coords.assistance_case_id.to_string(),
            &coords.assistance_case_id.to_string().to_uppercase(),
        );
        assert!(parse_owner_followup_request(uppercase_id.as_bytes()).is_err());
        let out_of_range = text.replace(r#""round":1"#, r#""round":4"#);
        assert!(parse_owner_followup_request(out_of_range.as_bytes()).is_err());
        let zero_round = text.replace(r#""round":1"#, r#""round":0"#);
        assert!(parse_owner_followup_request(zero_round.as_bytes()).is_err());
        let duplicate = text.replace(
            r#""phase":"OWNER_FOLLOWUP","#,
            r#""phase":"OWNER_FOLLOWUP","phase":"OWNER_FOLLOWUP","#,
        );
        assert!(parse_owner_followup_request(duplicate.as_bytes()).is_err());
        let missing = r#"{"phase":"OWNER_FOLLOWUP"}"#;
        assert!(parse_owner_followup_request(missing.as_bytes()).is_err());
    }

    #[test]
    fn ctr_of_007_response_is_closed_and_only_exact_ack_accepts() {
        let key = "wfassist-followup-00000000-0000-0000-0000-000000000001-00000000-0000-0000-0000-000000000002-1";
        let good = format!(r#"{{"ok":true,"requestId":"{key}"}}"#);
        assert!(parse_owner_followup_ack(good.as_bytes(), key).is_ok());
        assert_eq!(
            classify_followup_response(200, good.as_bytes(), key),
            FollowupResponseClass::Accepted
        );

        let cases = [
            format!(r#"{{"ok":false,"requestId":"{key}"}}"#),
            r#"{"ok":true,"requestId":"wfassist-followup-other"}"#.to_string(),
            format!(r#"{{"ok":true,"requestId":"{key}","extra":1}}"#),
            format!(r#"{{"ok":true,"requestId":"{key}","ok":true}}"#),
            format!(r#"{{"ok":"true","requestId":"{key}"}}"#),
            format!(r#"{{"ok":true}}"#),
            r#"{"requestId":"wfassist-followup-other"}"#.to_string(),
            "not-json".to_string(),
            "[]".to_string(),
        ];
        for body in cases {
            assert!(
                parse_owner_followup_ack(body.as_bytes(), key).is_err(),
                "body must be rejected: {body}"
            );
            assert_eq!(
                classify_followup_response(200, body.as_bytes(), key),
                FollowupResponseClass::DeterministicMismatch,
                "bad 200 body must stop delivery: {body}"
            );
        }

        assert_eq!(
            classify_followup_response(401, b"", key),
            FollowupResponseClass::Unauthorized
        );
        for status in [408, 429, 500, 502, 503, 599] {
            assert_eq!(
                classify_followup_response(status, b"", key),
                FollowupResponseClass::Retryable,
                "status {status}"
            );
        }
        for status in [201, 204, 302, 307, 400, 403, 404, 405, 409, 422] {
            assert_eq!(
                classify_followup_response(status, b"", key),
                FollowupResponseClass::DeterministicMismatch,
                "status {status}"
            );
        }
    }

    #[test]
    fn ctr_of_007_stop_delivery_is_immediate_and_retains_attempt_budget() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let mut round = FollowupRound::unsent(
            coords,
            1,
            owner,
            1,
            FollowupReason::Recheck,
            t(0),
        )
        .unwrap();
        assert_eq!(backoff_after_attempt(0), Some(Duration::seconds(15)));
        assert_eq!(backoff_after_attempt(1), Some(Duration::seconds(15)));
        assert_eq!(backoff_after_attempt(2), Some(Duration::seconds(60)));
        assert_eq!(backoff_after_attempt(3), None);

        // Lease is capped at 30 seconds and attempt count advances.
        claim_delivery(&mut round, t(0), 120).unwrap();
        assert_eq!(round.attempt_count, 1);
        assert_eq!(round.lease_expires_at, Some(t(0) + Duration::seconds(30)));
        // Deterministic protocol/config mismatch stops on the first attempt.
        stop_delivery(&mut round, t(1)).unwrap();
        assert_eq!(round.delivery_state, RoundDeliveryState::Exhausted);
        assert_eq!(round.attempt_count, 1);
        assert_eq!(round.exhausted_at, Some(t(1)));
        assert_eq!(round.next_delivery_at, None);
        assert_eq!(round.lease_expires_at, None);
        assert!(claim_delivery(&mut round, t(100), 30).is_err());
        assert!(is_unresolved_delivery(&round));

        // Retryable failures retain the 3-attempt budget with 15s/60s gaps.
        let mut retry = FollowupRound::unsent(
            coords,
            2,
            owner,
            1,
            FollowupReason::Recheck,
            t(0),
        )
        .unwrap();
        claim_delivery(&mut retry, t(0), 30).unwrap();
        fail_delivery(&mut retry, t(0) + Duration::seconds(5)).unwrap();
        assert_eq!(retry.attempt_count, 1);
        assert_eq!(retry.next_delivery_at, Some(t(0) + Duration::seconds(15)));
        assert!(claim_delivery(&mut retry, t(0) + Duration::seconds(14), 30).is_err());
        claim_delivery(&mut retry, t(0) + Duration::seconds(15), 30).unwrap();
        fail_delivery(&mut retry, t(0) + Duration::seconds(16)).unwrap();
        assert_eq!(retry.attempt_count, 2);
        assert_eq!(retry.next_delivery_at, Some(t(0) + Duration::seconds(75)));
        assert!(claim_delivery(&mut retry, t(0) + Duration::seconds(74), 30).is_err());
        claim_delivery(&mut retry, t(0) + Duration::seconds(75), 30).unwrap();
        fail_delivery(&mut retry, t(0) + Duration::seconds(80)).unwrap();
        assert_eq!(retry.delivery_state, RoundDeliveryState::Exhausted);
        assert_eq!(retry.attempt_count, 3);
        assert!(claim_delivery(&mut retry, t(500), 30).is_err());

        // Abrupt crash/restart keeps the attempt count and applies backoff.
        let mut crashed = FollowupRound::unsent(
            coords,
            3,
            owner,
            1,
            FollowupReason::Deadline,
            t(45),
        )
        .unwrap();
        claim_delivery(&mut crashed, t(45), 30).unwrap();
        assert!(release_expired_lease(&mut crashed, t(45) + Duration::seconds(29)).unwrap() == false);
        assert!(release_expired_lease(&mut crashed, t(45) + Duration::seconds(30)).unwrap());
        assert_eq!(crashed.attempt_count, 1);
        assert_eq!(crashed.delivery_state, RoundDeliveryState::Unsent);
        assert_eq!(
            crashed.next_delivery_at,
            Some(t(45) + Duration::seconds(30))
        );
    }

    #[test]
    fn ctr_of_007_gov_required_is_preserved_while_delivery_retries_continue() {
        let coords = coordinates();
        let owner = Uuid::new_v4();
        let obligation = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 1,
            round: 3,
            state: FollowupState::GovRequired,
            reason: FollowupReason::Deadline,
            deadline_at: t(60),
            next_check_at: None,
            created_at: t(0),
            updated_at: t(45),
        };
        let mut round = FollowupRound::unsent(
            coords,
            3,
            owner,
            1,
            FollowupReason::Deadline,
            t(45),
        )
        .unwrap();
        assert_eq!(
            delivery_eligibility(&obligation, &round, Some(owner), 1, t(45)),
            FollowupSendEligibility::Sendable
        );
        claim_delivery(&mut round, t(45), 30).unwrap();
        fail_delivery(&mut round, t(45) + Duration::seconds(5)).unwrap();
        assert_eq!(
            delivery_eligibility(&obligation, &round, Some(owner), 1, t(45) + Duration::seconds(10)),
            FollowupSendEligibility::NotDue
        );
        claim_delivery(&mut round, t(45) + Duration::seconds(15), 30).unwrap();
        acknowledge_delivery(&mut round, t(45) + Duration::seconds(20)).unwrap();
        assert_eq!(round.delivery_state, RoundDeliveryState::Acked);
        // A solidified GOV_REQUIRED obligation is never rewritten by ACK.
        assert!(obligation_after_ack(
            &obligation,
            &round,
            Some(owner),
            1,
            t(45) + Duration::seconds(20)
        )
        .is_none());
        let outcome =
            acknowledge_current_round(&obligation, &round, t(45) + Duration::seconds(20));
        assert_eq!(outcome.state, FollowupState::GovRequired);
        assert_eq!(outcome.reason, FollowupReason::Deadline);
        assert_eq!(outcome.next_check_at, None);

        // Ordinary round expires at the hard deadline; DEADLINE round remains
        // eligible under GOV_REQUIRED.
        let ordinary = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 1,
            round: 1,
            state: FollowupState::Pending,
            reason: FollowupReason::Recheck,
            deadline_at: t(60),
            next_check_at: Some(t(30)),
            created_at: t(0),
            updated_at: t(15),
        };
        let ordinary_round = FollowupRound::unsent(
            coords,
            1,
            owner,
            1,
            FollowupReason::Recheck,
            t(15),
        )
        .unwrap();
        assert_eq!(
            delivery_eligibility(&ordinary, &ordinary_round, Some(owner), 1, t(59)),
            FollowupSendEligibility::Sendable
        );
        assert_eq!(
            delivery_eligibility(&ordinary, &ordinary_round, Some(owner), 1, t(60)),
            FollowupSendEligibility::Stale
        );
        assert_eq!(
            delivery_eligibility(&obligation, &round, Some(owner), 2, t(46)),
            FollowupSendEligibility::Stale,
            "epoch change invalidates the old round"
        );
        assert_eq!(
            delivery_eligibility(&obligation, &round, Some(Uuid::new_v4()), 1, t(46)),
            FollowupSendEligibility::Stale,
            "owner change invalidates the old round"
        );

        // A normal ACK returns the obligation to WAITING with same owner,
        // round/reason and 15-minute cadence; a late old-owner ACK updates
        // nothing.
        let pending = FollowupObligation {
            coordinates: coords,
            owner_principal_id: Some(owner),
            eligibility_epoch: 2,
            round: 1,
            state: FollowupState::Pending,
            reason: FollowupReason::OwnerChanged,
            deadline_at: t(60),
            next_check_at: Some(t(30)),
            created_at: t(0),
            updated_at: t(15),
        };
        let mut acked = FollowupRound::unsent(
            coords,
            1,
            owner,
            2,
            FollowupReason::OwnerChanged,
            t(15),
        )
        .unwrap();
        claim_delivery(&mut acked, t(15), 30).unwrap();
        acknowledge_delivery(&mut acked, t(16)).unwrap();
        let next = obligation_after_ack(&pending, &acked, Some(owner), 2, t(16)).unwrap();
        assert_eq!(next.state, FollowupState::Waiting);
        assert_eq!(next.reason, FollowupReason::OwnerChanged);
        assert_eq!(next.round, 1);
        assert_eq!(next.next_check_at, Some(t(31)));
        assert!(obligation_after_ack(&pending, &acked, Some(Uuid::new_v4()), 2, t(16)).is_none());
        assert!(obligation_after_ack(&pending, &acked, Some(owner), 3, t(16)).is_none());
    }
}
