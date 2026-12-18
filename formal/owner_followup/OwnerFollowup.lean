import Std

/-!
# Owner follow-up obligation, epoch fence, delivery budget and gap projection model

Contract: SVC_WORKFLOW_OWNER_FOLLOWUP_V1 / CTR-OF-005, CTR-OF-006, CTR-OF-007.
Implementation context: `src/domain/workflow_instance/owner_followup.rs`.

This module models the pure domain state machine for bounded Owner follow-up
responsibility:
- Closed obligation states (`WAITING`, `PENDING`, `GOV_REQUIRED`) and reasons
  (`RECHECK`, `OWNER_CHANGED`, `DEADLINE`).
- Fixed 15/60 minute clock and non-reusable round budget (`1..=3`).
- Primary-DB Owner + `eligibility_epoch` fence (preventing A -> B -> A revival).
- Unresolved-delivery non-duplication (no new key minted for the same Owner).
- Independent per-round delivery state machine (`UNSENT`, `IN_FLIGHT`, `ACKED`,
  `EXHAUSTED`) with 3-attempt cap and 30-second lease cap.
- Closed CTR-OF-006 gap priority order (`AUTHORITY_MISSING` > `DELIVERY_UNKNOWN`
  > `SOURCE_UNVERIFIED` > `NO_DISPOSITION`).

Abstraction boundary: timestamps, coordinates, principals and epochs are
symbolic `Nat` values. SQL transactions, HTTP transport, JSON serialization and
cryptographic auth remain implementation obligations outside this model.
-/

set_option warningAsError true

namespace SvcWorkflow.OwnerFollowup

def recheckIntervalMinutes : Nat := 15
def deadlineMinutes : Nat := 60
def maxFollowupRounds : Nat := 3
def maxDeliveryAttempts : Nat := 3
def maxDeliveryLeaseSeconds : Nat := 30

inductive FollowupState where
  | waiting
  | pending
  | govRequired
  deriving DecidableEq, Repr

inductive FollowupReason where
  | recheck
  | ownerChanged
  | deadline
  deriving DecidableEq, Repr

inductive RoundDeliveryState where
  | unsent
  | inFlight
  | acked
  | exhausted
  deriving DecidableEq, Repr

inductive GapKind where
  | authorityMissing
  | deliveryUnknown
  | sourceUnverified
  | noDisposition
  deriving DecidableEq, Repr

inductive GapNextAction where
  | restoreAuthority
  | reconcile
  | reviewOrBind
  deriving DecidableEq, Repr

def GapKind.nextAction : GapKind → GapNextAction
  | .authorityMissing => .restoreAuthority
  | .deliveryUnknown => .reconcile
  | .sourceUnverified => .reconcile
  | .noDisposition => .reviewOrBind

structure Obligation where
  coordinates : Nat
  owner : Option Nat
  epoch : Nat
  round : Nat
  state : FollowupState
  reason : FollowupReason
  deadlineAt : Nat
  nextCheckAt : Option Nat
  deriving DecidableEq, Repr

structure Round where
  coordinates : Nat
  round : Nat
  owner : Nat
  epoch : Nat
  reason : FollowupReason
  deliveryState : RoundDeliveryState
  attemptCount : Nat
  nextDeliveryAt : Option Nat
  leaseExpiresAt : Option Nat
  acked : Bool
  frozen : Bool
  deriving DecidableEq, Repr

structure RoundAllocation where
  round : Nat
  owner : Nat
  epoch : Nat
  reason : FollowupReason
  deriving DecidableEq, Repr

structure ProgressInput where
  currentOwner : Option Nat
  currentEpoch : Nat
  unresolvedForCurrentOwner : Bool
  now : Nat
  deriving DecidableEq, Repr

structure ProgressPlan where
  freezeRound : Option Nat
  allocation : Option RoundAllocation
  nextObligation : Option Obligation
  deriving DecidableEq, Repr

structure AckOutcome where
  state : FollowupState
  reason : FollowupReason
  nextCheckAt : Option Nat
  deriving DecidableEq, Repr

structure GapFacts where
  deliveryUnknown : Bool
  sourceUnverified : Bool
  noDisposition : Bool
  deriving DecidableEq, Repr

structure Projection where
  hasView : Bool
  viewState : Option FollowupState
  gap : Option GapKind
  deriving DecidableEq, Repr

inductive SendEligibility where
  | sendable
  | notDue
  | stale
  deriving DecidableEq, Repr

def deadlineFor (caseCreatedAt : Nat) : Nat :=
  caseCreatedAt + deadlineMinutes

def nextCheckAfter (base deadlineAt : Nat) : Nat :=
  Nat.min (base + recheckIntervalMinutes) deadlineAt

def ownerFenceMatches (rowOwner : Option Nat) (rowEpoch : Nat)
    (currentOwner : Option Nat) (currentEpoch : Nat) : Bool :=
  match rowOwner, currentOwner with
  | some left, some right => decide (left = right ∧ rowEpoch = currentEpoch)
  | _, _ => false

def roundFenceMatches (r : Round) (o : Obligation)
    (currentOwner : Option Nat) (currentEpoch : Nat) : Bool :=
  decide (o.round = r.round ∧
    o.owner = some r.owner ∧
    o.epoch = r.epoch ∧
    r.epoch = currentEpoch ∧
    currentOwner = some r.owner ∧
    r.frozen = false)

def effectiveObligationAt (o : Obligation) (now : Nat) : Obligation :=
  if o.state ≠ .govRequired ∧ o.deadlineAt ≤ now then
    { o with state := .govRequired, reason := .deadline, nextCheckAt := none }
  else o

def nextRoundBounded (r : Nat) : Option Nat :=
  if r + 1 ≤ maxFollowupRounds then some (r + 1) else none

def planProgress (o : Obligation) (inp : ProgressInput) : ProgressPlan :=
  let ownerMatches := ownerFenceMatches o.owner o.epoch inp.currentOwner inp.currentEpoch
  let freeze := if !ownerMatches && o.round > 0 then some o.round else none
  if o.state = .govRequired then
    { freezeRound := freeze, allocation := none, nextObligation := none }
  else if o.deadlineAt ≤ inp.now then
    let base : Obligation :=
      { o with state := .govRequired, reason := .deadline, nextCheckAt := none }
    match inp.currentOwner, nextRoundBounded o.round with
    | some owner, some nr =>
        if !inp.unresolvedForCurrentOwner then
          { freezeRound := freeze
            allocation := some ⟨nr, owner, inp.currentEpoch, .deadline⟩
            nextObligation := some { base with round := nr, owner := some owner, epoch := inp.currentEpoch } }
        else
          { freezeRound := freeze, allocation := none, nextObligation := some base }
    | _, _ =>
        { freezeRound := freeze, allocation := none, nextObligation := some base }
  else if !ownerMatches then
    match inp.currentOwner, nextRoundBounded o.round with
    | some owner, some nr =>
        if maxFollowupRounds ≤ nr then
          if !inp.unresolvedForCurrentOwner then
            { freezeRound := freeze
              allocation := some ⟨nr, owner, inp.currentEpoch, .deadline⟩
              nextObligation := some { o with
                owner := some owner, epoch := inp.currentEpoch, round := nr,
                state := .govRequired, reason := .deadline, nextCheckAt := none } }
          else
            { freezeRound := freeze
              allocation := none
              nextObligation := some { o with
                state := .govRequired, reason := .deadline, nextCheckAt := none } }
        else if inp.unresolvedForCurrentOwner then
          { freezeRound := freeze, allocation := none, nextObligation := none }
        else
          { freezeRound := freeze
            allocation := some ⟨nr, owner, inp.currentEpoch, .ownerChanged⟩
            nextObligation := some { o with
              owner := some owner, epoch := inp.currentEpoch, round := nr,
              state := .pending, reason := .ownerChanged,
              nextCheckAt := some (nextCheckAfter inp.now o.deadlineAt) } }
    | _, _ =>
        { freezeRound := freeze, allocation := none, nextObligation := none }
  else
    match inp.currentOwner with
    | none => { freezeRound := none, allocation := none, nextObligation := none }
    | some owner =>
        if o.state ≠ .waiting then
          { freezeRound := none, allocation := none, nextObligation := none }
        else
          let due := match o.nextCheckAt with
            | some nc => decide (nc ≤ inp.now)
            | none => false
          if !due || inp.unresolvedForCurrentOwner then
            { freezeRound := none, allocation := none, nextObligation := none }
          else
            match nextRoundBounded o.round with
            | none => { freezeRound := none, allocation := none, nextObligation := none }
            | some nr =>
                if maxFollowupRounds ≤ nr then
                  { freezeRound := none
                    allocation := some ⟨nr, owner, inp.currentEpoch, .deadline⟩
                    nextObligation := some { o with
                      round := nr, state := .govRequired, reason := .deadline, nextCheckAt := none } }
                else
                  { freezeRound := none
                    allocation := some ⟨nr, owner, inp.currentEpoch, .recheck⟩
                    nextObligation := some { o with
                      round := nr, state := .pending, reason := .recheck,
                      nextCheckAt := some (nextCheckAfter inp.now o.deadlineAt) } }

def acknowledgeCurrentRound (o : Obligation) (r : Round) (ackedAt : Nat) : AckOutcome :=
  if o.state = .govRequired then
    ⟨.govRequired, .deadline, none⟩
  else if o.deadlineAt ≤ ackedAt then
    ⟨.govRequired, .deadline, none⟩
  else
    ⟨.waiting, r.reason, some (nextCheckAfter ackedAt o.deadlineAt)⟩

def claimDelivery (r : Round) (now leaseSeconds : Nat) : Option Round :=
  if leaseSeconds = 0 || r.frozen || r.deliveryState ≠ .unsent || maxDeliveryAttempts ≤ r.attemptCount then
    none
  else
    match r.nextDeliveryAt with
    | none => none
    | some nd =>
        if nd ≤ now then
          let capped := Nat.min leaseSeconds maxDeliveryLeaseSeconds
          some { r with
            attemptCount := r.attemptCount + 1
            deliveryState := .inFlight
            nextDeliveryAt := none
            leaseExpiresAt := some (now + capped) }
        else none

def failDelivery (r : Round) (now : Nat) : Option Round :=
  if r.deliveryState ≠ .inFlight then
    none
  else if r.frozen || maxDeliveryAttempts ≤ r.attemptCount then
    some { r with deliveryState := .exhausted, leaseExpiresAt := none, nextDeliveryAt := none }
  else
    let delay := if r.attemptCount ≤ 1 then 15 else 60
    some { r with deliveryState := .unsent, leaseExpiresAt := none, nextDeliveryAt := some (now + delay) }

def acknowledgeDelivery (r : Round) : Option Round :=
  if r.deliveryState = .acked then
    some r
  else if r.attemptCount = 0 then
    none
  else
    some { r with deliveryState := .acked, acked := true, nextDeliveryAt := none, leaseExpiresAt := none }

def deliveryEligibility (o : Obligation) (r : Round)
    (currentOwner : Option Nat) (currentEpoch now : Nat) : SendEligibility :=
  if !roundFenceMatches r o currentOwner currentEpoch then .stale
  else if r.reason ≠ o.reason then .stale
  else if r.reason ≠ .deadline ∧ o.deadlineAt ≤ now then .stale
  else if r.deliveryState ≠ .unsent then .notDue
  else if maxDeliveryAttempts ≤ r.attemptCount then .stale
  else match r.nextDeliveryAt with
    | some nd => if nd ≤ now then .sendable else .notDue
    | none => .notDue

def projectOwnerFollowupAt (o : Obligation) (coords : Nat)
    (currentOwner : Option Nat) (currentEpoch now : Nat) (facts : GapFacts) : Projection :=
  if o.coordinates ≠ coords then
    ⟨false, none, none⟩
  else
    let fenceOk := ownerFenceMatches o.owner o.epoch currentOwner currentEpoch
    let eff := effectiveObligationAt o now
    let authorityMissing := !fenceOk
    let handoff := eff.state = .govRequired
    let pendingReconcile := authorityMissing || facts.deliveryUnknown || facts.sourceUnverified
    let gap : Option GapKind :=
      if !(handoff || pendingReconcile) then none
      else if authorityMissing then some .authorityMissing
      else if facts.deliveryUnknown then some .deliveryUnknown
      else if facts.sourceUnverified then some .sourceUnverified
      else if facts.noDisposition then some .noDisposition
      else none
    if fenceOk then ⟨true, some eff.state, gap⟩
    else ⟨false, none, gap⟩

-- ============================================================================
-- Theorems
-- ============================================================================

theorem nextCheckAfter_le_deadline (base deadlineAt : Nat) :
    nextCheckAfter base deadlineAt ≤ deadlineAt := by
  unfold nextCheckAfter
  exact Nat.min_le_right _ _

theorem effective_past_deadline_is_gov_required (o : Obligation) (now : Nat)
    (hdead : o.deadlineAt ≤ now) (hnot : o.state ≠ .govRequired) :
    (effectiveObligationAt o now).state = .govRequired ∧
    (effectiveObligationAt o now).reason = .deadline ∧
    (effectiveObligationAt o now).nextCheckAt = none := by
  simp [effectiveObligationAt, hdead, hnot]

theorem gov_required_never_allocates_in_plan_progress (o : Obligation) (inp : ProgressInput)
    (hgov : o.state = .govRequired) :
    (planProgress o inp).allocation = none ∧ (planProgress o inp).nextObligation = none := by
  simp [planProgress, hgov]

theorem gov_required_never_reverts_on_ack (o : Obligation) (r : Round) (ackedAt : Nat)
    (hgov : o.state = .govRequired) :
    acknowledgeCurrentRound o r ackedAt = ⟨.govRequired, .deadline, none⟩ := by
  simp [acknowledgeCurrentRound, hgov]

theorem ack_past_deadline_solidifies_gov_required (o : Obligation) (r : Round) (ackedAt : Nat)
    (hdead : o.deadlineAt ≤ ackedAt) :
    acknowledgeCurrentRound o r ackedAt = ⟨.govRequired, .deadline, none⟩ := by
  unfold acknowledgeCurrentRound
  split
  · rfl
  · simp [hdead]

theorem deadline_plan_progress_always_solidifies_gov_required
    (o : Obligation) (inp : ProgressInput)
    (hnot : o.state ≠ .govRequired) (hdead : o.deadlineAt ≤ inp.now) :
    ∃ next, (planProgress o inp).nextObligation = some next ∧
      next.state = .govRequired ∧ next.reason = .deadline ∧ next.nextCheckAt = none := by
  unfold planProgress
  simp only [hnot, ↓reduceIte, hdead]
  cases hown : inp.currentOwner with
  | none => exact ⟨_, rfl, rfl, rfl, rfl⟩
  | some owner =>
      cases hnr : nextRoundBounded o.round with
      | none => exact ⟨_, rfl, rfl, rfl, rfl⟩
      | some nr =>
          cases hunres : inp.unresolvedForCurrentOwner with
          | false => exact ⟨_, rfl, rfl, rfl, rfl⟩
          | true => exact ⟨_, rfl, rfl, rfl, rfl⟩

theorem nextRoundBounded_in_range (r nr : Nat) (h : nextRoundBounded r = some nr) :
    1 ≤ nr ∧ nr ≤ maxFollowupRounds := by
  unfold nextRoundBounded at h
  split at h
  · injection h with heq
    subst heq
    omega
  · cases h

theorem plan_progress_allocation_round_bounded (o : Obligation) (inp : ProgressInput)
    (alloc : RoundAllocation) (h : (planProgress o inp).allocation = some alloc) :
    1 ≤ alloc.round ∧ alloc.round ≤ maxFollowupRounds := by
  unfold planProgress at h
  split at h
  · cases h
  · split at h
    · -- deadline reached
      cases hown : inp.currentOwner with
      | none => simp [hown] at h
      | some w =>
          cases hnr : nextRoundBounded o.round with
          | none => simp [hown, hnr] at h
          | some nr =>
              have hnr' : nextRoundBounded o.round = some nr := hnr
              simp only [hown, hnr'] at h
              split at h
              · simp only [] at h
                injection h with heq
                subst heq
                exact nextRoundBounded_in_range o.round _ hnr'
              · simp at h
    · -- before deadline
      cases hown : inp.currentOwner with
      | none => simp [hown, ownerFenceMatches] at h
      | some w =>
          cases hnr : nextRoundBounded o.round with
          | none =>
              simp only [hown, hnr] at h
              split at h <;> simp at h
          | some nr =>
              have hnr' : nextRoundBounded o.round = some nr := hnr
              simp only [hown, hnr'] at h
              split at h
              · -- owner fence mismatch
                split at h
                · -- cap reached
                  split at h
                  · simp only [] at h
                    injection h with heq
                    subst heq
                    exact nextRoundBounded_in_range o.round _ hnr'
                  · simp at h
                · -- cap not reached
                  split at h
                  · simp at h
                  · simp only [] at h
                    injection h with heq
                    subst heq
                    exact nextRoundBounded_in_range o.round _ hnr'
              · -- owner fence matches
                split at h
                · simp at h
                · cases hnext : o.nextCheckAt with
                  | none =>
                      simp only [hnext] at h
                      split at h
                      · simp at h
                      · split at h
                        · simp only [] at h
                          injection h with heq
                          subst heq
                          exact nextRoundBounded_in_range o.round _ hnr'
                        · simp only [] at h
                          injection h with heq
                          subst heq
                          exact nextRoundBounded_in_range o.round _ hnr'
                  | some nc =>
                      simp only [hnext] at h
                      split at h
                      · simp at h
                      · split at h
                        · simp only [] at h
                          injection h with heq
                          subst heq
                          exact nextRoundBounded_in_range o.round _ hnr'
                        · simp only [] at h
                          injection h with heq
                          subst heq
                          exact nextRoundBounded_in_range o.round _ hnr'

theorem unresolved_delivery_never_allocates_new_round (o : Obligation) (inp : ProgressInput)
    (hunres : inp.unresolvedForCurrentOwner = true) :
    (planProgress o inp).allocation = none := by
  unfold planProgress
  split
  · rfl
  · split
    · cases inp.currentOwner <;> cases nextRoundBounded o.round <;> simp [hunres]
    · split
      · cases inp.currentOwner <;> cases nextRoundBounded o.round <;> simp [hunres]
        repeat first | rfl | simp [hunres] | split
      · cases inp.currentOwner <;> simp [hunres]
        repeat first | rfl | simp [hunres] | split

theorem epoch_mismatch_breaks_owner_fence (owner : Nat) (e1 e2 : Nat) (hne : e1 ≠ e2) :
    ownerFenceMatches (some owner) e1 (some owner) e2 = false := by
  simp [ownerFenceMatches, hne]

theorem a_to_b_to_a_epoch_change_invalidates_old_round (r : Round) (o : Obligation)
    (newEpoch : Nat) (hne : r.epoch ≠ newEpoch) :
    roundFenceMatches r o (some r.owner) newEpoch = false := by
  simp [roundFenceMatches, hne]

theorem frozen_round_never_passes_fence (r : Round) (o : Obligation)
    (curOwner : Option Nat) (curEpoch : Nat) (hfrozen : r.frozen = true) :
    roundFenceMatches r o curOwner curEpoch = false := by
  simp [roundFenceMatches, hfrozen]

theorem frozen_round_cannot_be_claimed (r : Round) (now lease : Nat)
    (hfrozen : r.frozen = true) :
    claimDelivery r now lease = none := by
  simp [claimDelivery, hfrozen]

theorem exhausted_attempts_cannot_be_claimed (r : Round) (now lease : Nat)
    (hcap : maxDeliveryAttempts ≤ r.attemptCount) :
    claimDelivery r now lease = none := by
  simp [claimDelivery, hcap]

theorem claim_caps_lease_and_increments_attempts (r r' : Round) (now lease : Nat)
    (hclaim : claimDelivery r now lease = some r') :
    r'.attemptCount = r.attemptCount + 1 ∧
    r'.attemptCount ≤ maxDeliveryAttempts ∧
    r'.deliveryState = .inFlight ∧
    ∃ exp, r'.leaseExpiresAt = some exp ∧ exp ≤ now + maxDeliveryLeaseSeconds := by
  unfold claimDelivery at hclaim
  split at hclaim
  · cases hclaim
  · rename_i hcond
    cases hnd : r.nextDeliveryAt with
    | none => simp [hnd] at hclaim
    | some nd =>
        simp only [hnd] at hclaim
        split at hclaim
        · rename_i hdue
          injection hclaim with heq
          subst heq
          refine ⟨rfl, ?_, rfl, now + Nat.min lease maxDeliveryLeaseSeconds, rfl, ?_⟩
          · simp only [Bool.or_eq_true, decide_eq_true_eq, not_or] at hcond
            dsimp only
            omega
          · dsimp only
            exact Nat.add_le_add_left (Nat.min_le_right _ _) now
        · cases hclaim

theorem third_attempt_failure_exhausts_round (r : Round) (now : Nat)
    (hinflight : r.deliveryState = .inFlight)
    (hthird : maxDeliveryAttempts ≤ r.attemptCount) :
    failDelivery r now =
      some { r with deliveryState := .exhausted, leaseExpiresAt := none, nextDeliveryAt := none } := by
  simp [failDelivery, hinflight, hthird]

theorem unattempted_round_cannot_be_acked (r : Round)
    (hnotacked : r.deliveryState ≠ .acked) (hzero : r.attemptCount = 0) :
    acknowledgeDelivery r = none := by
  simp [acknowledgeDelivery, hnotacked, hzero]

theorem acked_delivery_is_idempotent (r : Round) (hacked : r.deliveryState = .acked) :
    acknowledgeDelivery r = some r := by
  simp [acknowledgeDelivery, hacked]

theorem ordinary_round_stale_at_deadline (o : Obligation) (r : Round)
    (curOwner : Option Nat) (curEpoch now : Nat)
    (hord : r.reason ≠ .deadline) (hdead : o.deadlineAt ≤ now) :
    deliveryEligibility o r curOwner curEpoch now = .stale := by
  unfold deliveryEligibility
  split
  · rfl
  · split
    · rfl
    · simp [hord, hdead]

theorem projection_mismatched_coordinates_is_invisible (o : Obligation) (coords : Nat)
    (curOwner : Option Nat) (curEpoch now : Nat) (facts : GapFacts)
    (hne : o.coordinates ≠ coords) :
    projectOwnerFollowupAt o coords curOwner curEpoch now facts = ⟨false, none, none⟩ := by
  simp [projectOwnerFollowupAt, hne]

theorem projection_authority_mismatch_hides_view_and_prioritizes_authority_gap
    (o : Obligation) (curOwner : Option Nat) (curEpoch now : Nat) (facts : GapFacts)
    (hfence : ownerFenceMatches o.owner o.epoch curOwner curEpoch = false) :
    projectOwnerFollowupAt o o.coordinates curOwner curEpoch now facts =
      ⟨false, none, some .authorityMissing⟩ := by
  simp [projectOwnerFollowupAt, hfence]

theorem projection_gap_priority_delivery_over_source_and_disposition
    (o : Obligation) (curOwner : Option Nat) (curEpoch now : Nat)
    (hfence : ownerFenceMatches o.owner o.epoch curOwner curEpoch = true)
    (s d : Bool) :
    (projectOwnerFollowupAt o o.coordinates curOwner curEpoch now ⟨true, s, d⟩).gap =
      some .deliveryUnknown := by
  simp [projectOwnerFollowupAt, hfence]

theorem projection_gap_priority_source_over_disposition
    (o : Obligation) (curOwner : Option Nat) (curEpoch now : Nat)
    (hfence : ownerFenceMatches o.owner o.epoch curOwner curEpoch = true)
    (d : Bool) :
    (projectOwnerFollowupAt o o.coordinates curOwner curEpoch now ⟨false, true, d⟩).gap =
      some .sourceUnverified := by
  simp [projectOwnerFollowupAt, hfence]

end SvcWorkflow.OwnerFollowup
