import Std

/-!
# Workflow timer, HR escalation and outbox delivery model

This module is a conditional Lean 4.19.0 model for
`SVC_WORKFLOW_TIMER_ESCALATION_V1`, contracts `CTR-WTE-001` through
`CTR-WTE-006`.

The model covers six finite slices:

1. terminal-state monotonicity for `FIRED | CANCELLED | EXHAUSTED`;
2. idempotent timer registration and hard-deadline non-extension;
3. bounded lease exclusivity and attempt accounting;
4. `BUSINESS` / active-instance / current-visit and feature-flag gates;
5. `/execution-unrunnable` fast-feedback idempotency and anti-storm rules;
6. strict outbox ACK handling and bounded backoff.

All identifiers, timestamps and retry counters are symbolic natural numbers.
The table is a key-indexed partial map, which models the
`UNIQUE (timer_kind, target_key)` and outbox event-key constraints
extensionally. PostgreSQL locks, SQL transactions, HTTP/JSON parsing, UUIDs
and real clocks remain implementation obligations, not theorems here.
-/

set_option warningAsError true

namespace SvcWorkflow.WorkflowTimer

inductive TimerKind where
  | stepSla
  | waitingResume
  | ownerFollowupDeadline
  | hrEscalationSla
  | periodicCheck
  deriving DecidableEq, Repr

inductive TimerState where
  | armed
  | fired
  | cancelled
  | exhausted
  deriving DecidableEq, Repr

def TimerState.isTerminal : TimerState → Bool
  | .fired => true
  | .cancelled => true
  | .exhausted => true
  | .armed => false

theorem terminal_states_are_exactly_fired_cancelled_exhausted (state : TimerState) :
    state.isTerminal = true ↔
      state = .fired ∨ state = .cancelled ∨ state = .exhausted := by
  cases state <;> simp [TimerState.isTerminal]

inductive ExecutionClass where
  | business
  | nonBusiness
  deriving DecidableEq, Repr

inductive InstanceStatus where
  | active
  | terminal
  | cancelled
  | archived
  deriving DecidableEq, Repr

inductive ErrorCode where
  | agentNotFound
  | agentDisabled
  deriving DecidableEq, Repr

def decodeErrorCode : Nat → Option ErrorCode
  | 1 => some .agentNotFound
  | 2 => some .agentDisabled
  | _ => none

theorem accepted_error_code_is_closed (wire : Nat) (code : ErrorCode)
    (decoded : decodeErrorCode wire = some code) :
    code = .agentNotFound ∨ code = .agentDisabled := by
  cases wire with
  | zero => simp [decodeErrorCode] at decoded
  | succ wire =>
      cases wire with
      | zero =>
          simp [decodeErrorCode] at decoded
          exact Or.inl decoded.symm
      | succ wire =>
          cases wire with
          | zero =>
              simp [decodeErrorCode] at decoded
              exact Or.inr decoded.symm
          | succ wire => simp [decodeErrorCode] at decoded

inductive EscalationReason where
  | agentNotFound
  | agentDisabled
  | slaExhausted
  | ownerUnassigned
  | govEscalation
  deriving DecidableEq, Repr

def ErrorCode.toReason : ErrorCode → EscalationReason
  | .agentNotFound => .agentNotFound
  | .agentDisabled => .agentDisabled

inductive DeliveryState where
  | pending
  | delivered
  | dead
  deriving DecidableEq, Repr

structure WakeKey where
  workflowInstanceId : Nat
  nodeVisitId : Nat
  reason : EscalationReason
  generation : Nat
  deriving DecidableEq, Repr

structure TimerKey where
  timerKind : TimerKind
  targetKey : Nat
  deriving DecidableEq, Repr

structure Timer where
  timerKind : TimerKind
  targetKey : Nat
  workflowInstanceId : Nat
  nodeVisitId : Nat
  ownerPrincipalId : Option Nat
  executionClass : ExecutionClass
  state : TimerState
  nextFireAt : Nat
  hardDeadlineAt : Option Nat
  leaseUntil : Option Nat
  leaseOwner : Option Nat
  attemptCount : Nat
  maxAttempts : Nat
  lastErrorCode : Option ErrorCode
  generation : Nat
  deriving DecidableEq, Repr

def Timer.key (timer : Timer) : TimerKey :=
  ⟨timer.timerKind, timer.targetKey⟩

def Timer.hasActiveLease (timer : Timer) (now : Nat) : Bool :=
  match timer.leaseUntil with
  | some leaseEnd => decide (now < leaseEnd)
  | none => false

def Timer.hasValidLease (timer : Timer) (owner : Nat) (now : Nat) : Bool :=
  decide (timer.leaseOwner = some owner) && timer.hasActiveLease now

theorem active_lease_has_until (timer : Timer) (now : Nat)
    (active : timer.hasActiveLease now = true) :
    ∃ leaseEnd, timer.leaseUntil = some leaseEnd ∧ now < leaseEnd := by
  unfold Timer.hasActiveLease at active
  cases h : timer.leaseUntil with
  | none => simp [h] at active
  | some leaseEnd =>
      simp [h] at active
      exact ⟨leaseEnd, rfl, active⟩

theorem valid_lease_spec (timer : Timer) (owner now : Nat)
    (valid : timer.hasValidLease owner now = true) :
    timer.leaseOwner = some owner ∧
      ∃ leaseEnd, timer.leaseUntil = some leaseEnd ∧ now < leaseEnd := by
  unfold Timer.hasValidLease at valid
  simp only [Bool.and_eq_true] at valid
  refine ⟨?_, active_lease_has_until timer now valid.2⟩
  simpa using valid.1

theorem valid_lease_owner_unique (timer : Timer) (first second now : Nat)
    (firstValid : timer.hasValidLease first now = true)
    (secondValid : timer.hasValidLease second now = true) :
    first = second := by
  obtain ⟨hfirst, _⟩ := valid_lease_spec timer first now firstValid
  obtain ⟨hsecond, _⟩ := valid_lease_spec timer second now secondValid
  rw [hfirst] at hsecond
  exact Option.some.inj hsecond

def maxLeaseSeconds : Nat := 30

def backoffSeconds : Nat → Nat
  | 0 => 15
  | 1 => 60
  | 2 => 300
  | _ => 600

theorem backoff_schedule_values :
    backoffSeconds 0 = 15 ∧ backoffSeconds 1 = 60 ∧
    backoffSeconds 2 = 300 ∧ backoffSeconds 3 = 600 := by
  decide

theorem backoff_bounded (attempt : Nat) : backoffSeconds attempt ≤ 600 := by
  cases attempt with
  | zero => simp [backoffSeconds]
  | succ attempt =>
      cases attempt with
      | zero => simp [backoffSeconds]
      | succ attempt =>
          cases attempt with
          | zero => simp [backoffSeconds]
          | succ attempt => simp [backoffSeconds]

structure Registration where
  timerKind : TimerKind
  targetKey : Nat
  workflowInstanceId : Nat
  nodeVisitId : Nat
  ownerPrincipalId : Option Nat
  executionClass : ExecutionClass
  firstFireAt : Nat
  hardDeadlineAt : Option Nat
  maxAttempts : Nat
  generation : Nat
  deriving DecidableEq, Repr

def Registration.key (registration : Registration) : TimerKey :=
  ⟨registration.timerKind, registration.targetKey⟩

def Registration.toTimer (registration : Registration) : Timer :=
  { timerKind := registration.timerKind
    targetKey := registration.targetKey
    workflowInstanceId := registration.workflowInstanceId
    nodeVisitId := registration.nodeVisitId
    ownerPrincipalId := registration.ownerPrincipalId
    executionClass := registration.executionClass
    state := .armed
    nextFireAt := registration.firstFireAt
    hardDeadlineAt := registration.hardDeadlineAt
    leaseUntil := none
    leaseOwner := none
    attemptCount := 0
    maxAttempts := registration.maxAttempts
    lastErrorCode := none
    generation := registration.generation }

structure TimerTable where
  timers : TimerKey → Option Timer

def TimerTable.lookup (table : TimerTable) (key : TimerKey) : Option Timer :=
  table.timers key

def TimerTable.insert (table : TimerTable) (key : TimerKey) (timer : Timer) : TimerTable :=
  { timers := fun candidate =>
      if candidate = key then some timer else table.timers candidate }

inductive RegistrationResult where
  | created (timer : Timer)
  | duplicateIgnored (existing : Timer)
  deriving DecidableEq, Repr

def TimerTable.register (table : TimerTable) (registration : Registration) :
    TimerTable × RegistrationResult :=
  match table.lookup registration.key with
  | some existing => (table, .duplicateIgnored existing)
  | none =>
      let timer := registration.toTimer
      (table.insert registration.key timer, .created timer)

def TimerTable.restart (table : TimerTable) : TimerTable :=
  table

theorem duplicate_registration_preserves_table
    (table : TimerTable) (registration : Registration) (existing : Timer)
    (present : table.lookup registration.key = some existing) :
    (table.register registration).1 = table ∧
    (table.register registration).2 = .duplicateIgnored existing := by
  simp [TimerTable.register, present]

theorem duplicate_registration_preserves_existing_timer
    (table : TimerTable) (registration : Registration) (existing : Timer)
    (present : table.lookup registration.key = some existing) :
    (table.register registration).1.lookup registration.key = some existing := by
  simp [TimerTable.register, present]

theorem duplicate_registration_preserves_hard_deadline
    (table : TimerTable) (registration : Registration) (existing : Timer)
    (present : table.lookup registration.key = some existing) :
    ∃ kept, (table.register registration).1.lookup registration.key = some kept ∧
      kept.hardDeadlineAt = existing.hardDeadlineAt :=
  ⟨existing, by simp [TimerTable.register, present], rfl⟩

theorem duplicate_registration_never_rearms_terminal_timer
    (table : TimerTable) (registration : Registration) (existing : Timer)
    (present : table.lookup registration.key = some existing)
    (terminal : existing.state.isTerminal = true) :
    ∃ kept, (table.register registration).1.lookup registration.key = some kept ∧
      kept.state = existing.state ∧ kept.state.isTerminal = true :=
  ⟨existing, by simp [TimerTable.register, present], rfl, terminal⟩

theorem new_registration_creates_armed_timer_with_deadline
    (table : TimerTable) (registration : Registration)
    (absent : table.lookup registration.key = none) :
    (table.register registration).1.lookup registration.key =
        some registration.toTimer ∧
    registration.toTimer.state = .armed ∧
    registration.toTimer.hardDeadlineAt = registration.hardDeadlineAt ∧
    registration.toTimer.attemptCount = 0 := by
  cases h : table.lookup registration.key with
  | some existing => simp [h] at absent
  | none =>
      have hnone : table.timers registration.key = none := by
        simpa [TimerTable.lookup] using h
      simp [TimerTable.register, TimerTable.lookup, hnone, TimerTable.insert,
        Registration.toTimer]

theorem new_registration_preserves_existing_keys
    (table : TimerTable) (registration : Registration) (other : TimerKey)
    (different : other ≠ registration.key) :
    (table.register registration).1.lookup other = table.lookup other := by
  unfold TimerTable.register
  cases h : table.lookup registration.key with
  | some existing => simp [h]
  | none => simp [h, TimerTable.insert, TimerTable.lookup, different]

theorem second_registration_is_ignored
    (table : TimerTable) (registration : Registration) :
    ((table.register registration).1.register registration).1 =
      (table.register registration).1 ∧
    ∃ existing,
      (table.register registration).1.lookup registration.key = some existing ∧
      ((table.register registration).1.register registration).2 =
        .duplicateIgnored existing := by
  unfold TimerTable.register at *
  cases h : table.lookup registration.key with
  | some existing => simp [h]
  | none => simp [h, TimerTable.insert, TimerTable.lookup]

theorem restart_preserves_terminal_state
    (table : TimerTable) (key : TimerKey) (timer : Timer)
    (present : table.lookup key = some timer)
    (terminal : timer.state.isTerminal = true) :
    table.restart.lookup key = some timer ∧ timer.state.isTerminal = true := by
  exact ⟨by simpa [TimerTable.restart] using present, terminal⟩

theorem restart_preserves_hard_deadline
    (table : TimerTable) (key : TimerKey) (timer : Timer)
    (present : table.lookup key = some timer) :
    ∃ kept, table.restart.lookup key = some kept ∧
      kept.hardDeadlineAt = timer.hardDeadlineAt :=
  ⟨timer, by simpa [TimerTable.restart] using present, rfl⟩

theorem restart_then_duplicate_registration_preserves_hard_deadline
    (table : TimerTable) (registration : Registration) (existing : Timer)
    (present : table.lookup registration.key = some existing) :
    ∃ kept, (table.restart.register registration).1.lookup registration.key =
        some kept ∧
      kept.hardDeadlineAt = existing.hardDeadlineAt := by
  have restartPresent : table.restart.lookup registration.key = some existing := by
    simpa [TimerTable.restart] using present
  exact duplicate_registration_preserves_hard_deadline table registration existing
    restartPresent

inductive TimerAction where
  | claim (owner : Nat) (now : Nat) (leaseSeconds : Nat)
  | complete (owner : Nat) (now : Nat)
  | fail (owner : Nat) (now : Nat)
  | cancel
  | restart
  deriving DecidableEq, Repr

inductive StepOutcome where
  | ignored
  | claimed (owner : Nat) (leaseUntil : Nat)
  | fired
  | failed (nextFireAt : Nat)
  | exhausted
  | cancelled
  deriving DecidableEq, Repr

abbrev Claimable (timer : Timer) (now leaseSeconds : Nat) : Prop :=
  timer.state = .armed ∧
  timer.attemptCount < timer.maxAttempts ∧
  timer.hasActiveLease now = false ∧
  0 < leaseSeconds ∧
  leaseSeconds ≤ maxLeaseSeconds

def canClaim (timer : Timer) (now leaseSeconds : Nat) : Bool :=
  decide (Claimable timer now leaseSeconds)

abbrev LeaseUsable (timer : Timer) (owner now : Nat) : Prop :=
  timer.state = .armed ∧ timer.hasValidLease owner now = true

def canComplete (timer : Timer) (owner now : Nat) : Bool :=
  decide (LeaseUsable timer owner now)

def canFail (timer : Timer) (owner now : Nat) : Bool :=
  decide (LeaseUsable timer owner now)

def claimTimer (timer : Timer) (owner now leaseSeconds : Nat) : Timer × StepOutcome :=
  if canClaim timer now leaseSeconds then
    ({ timer with
        leaseOwner := some owner
        leaseUntil := some (now + leaseSeconds)
        attemptCount := timer.attemptCount + 1 },
      .claimed owner (now + leaseSeconds))
  else (timer, .ignored)

def completeTimer (timer : Timer) (owner now : Nat) : Timer × StepOutcome :=
  if canComplete timer owner now then
    ({ timer with state := .fired, leaseOwner := none, leaseUntil := none }, .fired)
  else (timer, .ignored)

def failTimer (timer : Timer) (owner now : Nat) : Timer × StepOutcome :=
  if canFail timer owner now then
    if timer.attemptCount ≥ timer.maxAttempts then
      ({ timer with state := .exhausted, leaseOwner := none, leaseUntil := none },
        .exhausted)
    else
      let nextFireAt := now + backoffSeconds timer.attemptCount
      ({ timer with nextFireAt := nextFireAt, leaseOwner := none, leaseUntil := none },
        .failed nextFireAt)
  else (timer, .ignored)

def cancelTimerStep (timer : Timer) : Timer × StepOutcome :=
  if timer.state = .armed then
    ({ timer with state := .cancelled, leaseOwner := none, leaseUntil := none }, .cancelled)
  else (timer, .ignored)

def stepTimer (action : TimerAction) (timer : Timer) : Timer × StepOutcome :=
  if timer.state.isTerminal then (timer, .ignored)
  else match action with
    | .claim owner now leaseSeconds => claimTimer timer owner now leaseSeconds
    | .complete owner now => completeTimer timer owner now
    | .fail owner now => failTimer timer owner now
    | .cancel => cancelTimerStep timer
    | .restart => (timer, .ignored)

theorem terminal_timer_step_unchanged (timer : Timer) (action : TimerAction)
    (terminal : timer.state.isTerminal = true) :
    stepTimer action timer = (timer, .ignored) := by
  simp [stepTimer, terminal]

theorem terminal_timer_never_returns_to_armed (timer : Timer) (action : TimerAction)
    (terminal : timer.state.isTerminal = true) :
    (stepTimer action timer).1.state ≠ .armed := by
  rw [terminal_timer_step_unchanged timer action terminal]
  intro armed
  rw [armed] at terminal
  simp [TimerState.isTerminal] at terminal

def runTimerActions : List TimerAction → Timer → Timer
  | [], timer => timer
  | action :: rest, timer => runTimerActions rest (stepTimer action timer).1

theorem terminal_timer_stays_terminal_under_arbitrary_actions
    (actions : List TimerAction) (timer : Timer)
    (terminal : timer.state.isTerminal = true) :
    runTimerActions actions timer = timer ∧
      (runTimerActions actions timer).state.isTerminal = true := by
  induction actions with
  | nil => exact ⟨rfl, terminal⟩
  | cons action rest ih =>
      simp only [runTimerActions]
      rw [terminal_timer_step_unchanged timer action terminal]
      exact ih

theorem claim_grants_bounded_lease
    (timer : Timer) (owner now leaseSeconds : Nat)
    (claimable : canClaim timer now leaseSeconds = true) :
    (claimTimer timer owner now leaseSeconds).1.leaseOwner = some owner ∧
    (claimTimer timer owner now leaseSeconds).1.leaseUntil =
      some (now + leaseSeconds) ∧
    leaseSeconds ≤ maxLeaseSeconds ∧
    (claimTimer timer owner now leaseSeconds).1.attemptCount =
      timer.attemptCount + 1 ∧
    (claimTimer timer owner now leaseSeconds).1.attemptCount ≤
      timer.maxAttempts ∧
    (claimTimer timer owner now leaseSeconds).1.state = .armed := by
  have hfacts : Claimable timer now leaseSeconds := by
    simpa [canClaim] using claimable
  rcases hfacts with ⟨hstate, hbudget, _hinactive, _hpos, hle⟩
  have hresult : (claimTimer timer owner now leaseSeconds).1 =
      { timer with
        leaseOwner := some owner
        leaseUntil := some (now + leaseSeconds)
        attemptCount := timer.attemptCount + 1 } := by
    simp [claimTimer, claimable]
  rw [hresult]
  refine ⟨rfl, rfl, hle, rfl, ?_, hstate⟩
  change timer.attemptCount + 1 ≤ timer.maxAttempts
  omega

theorem claim_rejected_during_active_lease
    (timer : Timer) (owner now leaseSeconds : Nat)
    (active : timer.hasActiveLease now = true) :
    claimTimer timer owner now leaseSeconds = (timer, .ignored) := by
  have notCan : canClaim timer now leaseSeconds = false := by
    simp [canClaim, Claimable, active]
  simp [claimTimer, notCan]

theorem claim_rejected_when_attempt_budget_exhausted
    (timer : Timer) (owner now leaseSeconds : Nat)
    (limit : timer.attemptCount ≥ timer.maxAttempts) :
    claimTimer timer owner now leaseSeconds = (timer, .ignored) := by
  have hlt : ¬ timer.attemptCount < timer.maxAttempts := by omega
  have notCan : canClaim timer now leaseSeconds = false := by
    simp [canClaim, Claimable, hlt]
  simp [claimTimer, notCan]

theorem completion_requires_valid_lease
    (timer : Timer) (owner now : Nat)
    (invalid : timer.hasValidLease owner now = false) :
    completeTimer timer owner now = (timer, .ignored) := by
  have notCan : canComplete timer owner now = false := by
    simp [canComplete, LeaseUsable, invalid]
  simp [completeTimer, notCan]

theorem failure_requires_valid_lease
    (timer : Timer) (owner now : Nat)
    (invalid : timer.hasValidLease owner now = false) :
    failTimer timer owner now = (timer, .ignored) := by
  have notCan : canFail timer owner now = false := by
    simp [canFail, LeaseUsable, invalid]
  simp [failTimer, notCan]

theorem claim_preserves_attempt_bound
    (timer : Timer) (owner now leaseSeconds : Nat)
    (bound : timer.attemptCount ≤ timer.maxAttempts) :
    (claimTimer timer owner now leaseSeconds).1.attemptCount ≤
      (claimTimer timer owner now leaseSeconds).1.maxAttempts := by
  cases h : canClaim timer now leaseSeconds with
  | false =>
      simp [claimTimer, h]
      exact bound
  | true =>
      have hfacts : Claimable timer now leaseSeconds := by
        simpa [canClaim] using h
      rcases hfacts with ⟨_, hlt, _, _, _⟩
      simp [claimTimer, h]
      omega

theorem complete_preserves_attempt_bound
    (timer : Timer) (owner now : Nat)
    (bound : timer.attemptCount ≤ timer.maxAttempts) :
    (completeTimer timer owner now).1.attemptCount ≤
      (completeTimer timer owner now).1.maxAttempts := by
  unfold completeTimer
  split <;> simp_all

theorem fail_preserves_attempt_bound
    (timer : Timer) (owner now : Nat)
    (bound : timer.attemptCount ≤ timer.maxAttempts) :
    (failTimer timer owner now).1.attemptCount ≤
      (failTimer timer owner now).1.maxAttempts := by
  unfold failTimer
  split
  · split <;> simp_all
  · simp_all

theorem cancel_preserves_attempt_bound
    (timer : Timer)
    (bound : timer.attemptCount ≤ timer.maxAttempts) :
    (cancelTimerStep timer).1.attemptCount ≤
      (cancelTimerStep timer).1.maxAttempts := by
  unfold cancelTimerStep
  split <;> simp_all

theorem step_preserves_attempt_bound (action : TimerAction) (timer : Timer)
    (bound : timer.attemptCount ≤ timer.maxAttempts) :
    (stepTimer action timer).1.attemptCount ≤
      (stepTimer action timer).1.maxAttempts := by
  cases hterm : timer.state.isTerminal with
  | true => simp [stepTimer, hterm, bound]
  | false =>
      cases action with
      | claim owner now leaseSeconds =>
          simp only [stepTimer, hterm]
          exact claim_preserves_attempt_bound timer owner now leaseSeconds bound
      | complete owner now =>
          simp only [stepTimer, hterm]
          exact complete_preserves_attempt_bound timer owner now bound
      | fail owner now =>
          simp only [stepTimer, hterm]
          exact fail_preserves_attempt_bound timer owner now bound
      | cancel =>
          simp only [stepTimer, hterm]
          exact cancel_preserves_attempt_bound timer bound
      | restart =>
          simp [stepTimer, hterm]
          exact bound

theorem arbitrary_actions_preserve_attempt_bound
    (actions : List TimerAction) (timer : Timer)
    (bound : timer.attemptCount ≤ timer.maxAttempts) :
    (runTimerActions actions timer).attemptCount ≤
      (runTimerActions actions timer).maxAttempts := by
  induction actions generalizing timer with
  | nil => exact bound
  | cons action rest ih =>
      simp only [runTimerActions]
      have stepBound := step_preserves_attempt_bound action timer bound
      exact ih (stepTimer action timer).1 stepBound

theorem failed_attempt_below_max_returns_armed_with_bounded_backoff
    (timer : Timer) (owner now : Nat)
    (valid : canFail timer owner now = true)
    (below : timer.attemptCount < timer.maxAttempts) :
    (failTimer timer owner now).1.state = .armed ∧
    (failTimer timer owner now).1.nextFireAt =
      now + backoffSeconds timer.attemptCount ∧
    backoffSeconds timer.attemptCount ≤ 600 := by
  have hfacts : LeaseUsable timer owner now := by
    simpa [canFail] using valid
  have hstate : timer.state = .armed := hfacts.1
  have hge : ¬ timer.attemptCount ≥ timer.maxAttempts := by omega
  have hb := backoff_bounded timer.attemptCount
  simp [failTimer, valid, hge, hstate]
  exact hb

theorem failure_at_max_attempts_transitions_to_exhausted
    (timer : Timer) (owner now : Nat)
    (valid : canFail timer owner now = true)
    (atMax : timer.attemptCount ≥ timer.maxAttempts) :
    (failTimer timer owner now).1.state = .exhausted ∧
    (failTimer timer owner now).2 = .exhausted := by
  simp [failTimer, valid, atMax]

theorem exhausted_timer_never_fires (timer : Timer) (action : TimerAction)
    (exhausted : timer.state = .exhausted) :
    stepTimer action timer = (timer, .ignored) ∧
    (stepTimer action timer).1.state ≠ .fired := by
  have terminal : timer.state.isTerminal = true := by
    simp [exhausted, TimerState.isTerminal]
  constructor
  · exact terminal_timer_step_unchanged timer action terminal
  · rw [terminal_timer_step_unchanged timer action terminal]
    intro fired
    rw [exhausted] at fired
    simp at fired

theorem exhausted_timer_cannot_be_claimed
    (timer : Timer) (owner now leaseSeconds : Nat)
    (exhausted : timer.state = .exhausted) :
    claimTimer timer owner now leaseSeconds = (timer, .ignored) := by
  have notCan : canClaim timer now leaseSeconds = false := by
    simp [canClaim, Claimable, exhausted]
  simp [claimTimer, notCan]

structure WorkflowContext where
  instanceId : Nat
  instanceStatus : InstanceStatus
  executionClass : ExecutionClass
  currentVisitId : Option Nat
  generation : Nat
  featureEnabled : Bool
  deriving DecidableEq, Repr

structure OutboxEntry where
  key : WakeKey
  attemptCount : Nat
  state : DeliveryState
  nextAttemptAt : Nat
  deriving DecidableEq, Repr

abbrev Outbox := WakeKey → Option OutboxEntry

abbrev TimerWakeGate (context : WorkflowContext) (timer : Timer) (now : Nat) : Prop :=
  context.featureEnabled = true ∧
  timer.executionClass = .business ∧
  context.executionClass = .business ∧
  context.instanceStatus = .active ∧
  context.currentVisitId = some timer.nodeVisitId ∧
  timer.workflowInstanceId = context.instanceId ∧
  timer.state = .armed ∧
  timer.nextFireAt ≤ now

def timerWakeAllowed (context : WorkflowContext) (timer : Timer) (now : Nat) : Bool :=
  decide (TimerWakeGate context timer now)

def timerWakeEntry (context : WorkflowContext) (timer : Timer)
    (reason : EscalationReason) (now : Nat) : Option OutboxEntry :=
  if timerWakeAllowed context timer now then
    let key := {
      workflowInstanceId := timer.workflowInstanceId
      nodeVisitId := timer.nodeVisitId
      reason := reason
      generation := timer.generation }
    some {
      key := key
      attemptCount := 0
      state := .pending
      nextAttemptAt := now }
  else none

def outboxEnqueue (outbox : Outbox) (entry : OutboxEntry) : Outbox :=
  match outbox entry.key with
  | some _ => outbox
  | none => fun key => if key = entry.key then some entry else outbox key

def emitTimerWake (context : WorkflowContext) (timer : Timer)
    (reason : EscalationReason) (now : Nat) (outbox : Outbox) : Outbox :=
  match timerWakeEntry context timer reason now with
  | some entry => outboxEnqueue outbox entry
  | none => outbox

theorem timer_wake_requires_enabled_business_active_current_visit
    (context : WorkflowContext) (timer : Timer) (reason : EscalationReason) (now : Nat)
    (entry : OutboxEntry)
    (emitted : timerWakeEntry context timer reason now = some entry) :
    TimerWakeGate context timer now := by
  have allowed : timerWakeAllowed context timer now = true := by
    cases hb : timerWakeAllowed context timer now with
    | true => rfl
    | false => simp [timerWakeEntry, hb] at emitted
  simpa [timerWakeAllowed] using allowed

theorem disabled_flag_emits_zero_timer_wakes
    (context : WorkflowContext) (timer : Timer) (reason : EscalationReason)
    (now : Nat) (outbox : Outbox) (disabled : context.featureEnabled = false) :
    timerWakeEntry context timer reason now = none ∧
    emitTimerWake context timer reason now outbox = outbox := by
  have hfalse : timerWakeAllowed context timer now = false := by
    simp [timerWakeAllowed, TimerWakeGate, disabled]
  simp [timerWakeEntry, emitTimerWake, hfalse]

theorem non_business_timer_never_emits_wake
    (context : WorkflowContext) (timer : Timer) (reason : EscalationReason) (now : Nat)
    (nonBusiness : timer.executionClass = .nonBusiness) :
    timerWakeEntry context timer reason now = none := by
  have hfalse : timerWakeAllowed context timer now = false := by
    simp [timerWakeAllowed, TimerWakeGate, nonBusiness]
  simp [timerWakeEntry, hfalse]

theorem non_business_context_never_emits_wake
    (context : WorkflowContext) (timer : Timer) (reason : EscalationReason) (now : Nat)
    (nonBusiness : context.executionClass = .nonBusiness) :
    timerWakeEntry context timer reason now = none := by
  have hfalse : timerWakeAllowed context timer now = false := by
    simp [timerWakeAllowed, TimerWakeGate, nonBusiness]
  simp [timerWakeEntry, hfalse]

theorem inactive_instance_never_emits_wake
    (context : WorkflowContext) (timer : Timer) (reason : EscalationReason) (now : Nat)
    (inactive : context.instanceStatus ≠ .active) :
    timerWakeEntry context timer reason now = none := by
  have hfalse : timerWakeAllowed context timer now = false := by
    simp [timerWakeAllowed, TimerWakeGate, inactive]
  simp [timerWakeEntry, hfalse]

theorem stale_visit_never_emits_wake
    (context : WorkflowContext) (timer : Timer) (reason : EscalationReason) (now : Nat)
    (stale : context.currentVisitId ≠ some timer.nodeVisitId) :
    timerWakeEntry context timer reason now = none := by
  have hfalse : timerWakeAllowed context timer now = false := by
    simp [timerWakeAllowed, TimerWakeGate, stale]
  simp [timerWakeEntry, hfalse]

theorem terminal_timer_never_emits_timer_wake
    (context : WorkflowContext) (timer : Timer) (reason : EscalationReason) (now : Nat)
    (terminal : timer.state.isTerminal = true) :
    timerWakeEntry context timer reason now = none := by
  have notArmed : timer.state ≠ .armed := by
    intro armed
    rw [armed] at terminal
    simp [TimerState.isTerminal] at terminal
  have hfalse : timerWakeAllowed context timer now = false := by
    simp [timerWakeAllowed, TimerWakeGate, notArmed]
  simp [timerWakeEntry, hfalse]

structure FastFeedbackPayload where
  workflowInstanceId : Nat
  nodeVisitId : Nat
  targetAgentId : Nat
  errorCode : ErrorCode
  observedAt : Nat
  deriving DecidableEq, Repr

def FastFeedbackPayload.toWakeKey (payload : FastFeedbackPayload) (generation : Nat) :
    WakeKey :=
  { workflowInstanceId := payload.workflowInstanceId
    nodeVisitId := payload.nodeVisitId
    reason := payload.errorCode.toReason
    generation := generation }

def FastFeedbackPayload.toOutboxEntry (payload : FastFeedbackPayload) (generation : Nat) :
    OutboxEntry :=
  { key := payload.toWakeKey generation
    attemptCount := 0
    state := .pending
    nextAttemptAt := payload.observedAt }

structure FastFeedbackRequest where
  idempotencyKey : Nat
  payload : FastFeedbackPayload
  deriving DecidableEq, Repr

inductive FeedbackConflict where
  | staleVisit
  | inactiveInstance
  | nonBusiness
  | instanceMismatch
  | payloadMismatch
  deriving DecidableEq, Repr

inductive FastFeedbackReply where
  | accepted (wakeKey : WakeKey) (replayed : Bool)
  | conflict (cause : FeedbackConflict)
  deriving DecidableEq, Repr

def FastFeedbackReply.status : FastFeedbackReply → Nat
  | .accepted _ _ => 200
  | .conflict _ => 409

theorem conflict_reply_status_is_409 (cause : FeedbackConflict) :
    (FastFeedbackReply.conflict cause).status = 409 := by
  rfl

structure ProcessedFeedback where
  payload : FastFeedbackPayload
  wakeKey : WakeKey
  deriving DecidableEq, Repr

structure EscalationState where
  timers : TimerTable
  outbox : Outbox
  processed : Nat → Option ProcessedFeedback

def cancelVisitTimers (table : TimerTable) (instanceId visitId : Nat) : TimerTable :=
  { timers := fun key =>
      match table.timers key with
      | some timer =>
          if timer.workflowInstanceId = instanceId ∧
             timer.nodeVisitId = visitId ∧
             timer.state = .armed then
            some { timer with state := .cancelled, leaseOwner := none, leaseUntil := none }
          else some timer
      | none => none }

theorem cancel_visit_timers_cancels_matching_armed_timer
    (table : TimerTable) (key : TimerKey) (timer : Timer)
    (instanceId visitId : Nat)
    (present : table.lookup key = some timer)
    (matching : timer.workflowInstanceId = instanceId ∧
      timer.nodeVisitId = visitId ∧ timer.state = .armed) :
    ∃ cancelled, (cancelVisitTimers table instanceId visitId).lookup key = some cancelled ∧
      cancelled.state = .cancelled ∧
      cancelled.hardDeadlineAt = timer.hardDeadlineAt := by
  have hpresent : table.timers key = some timer := by
    simpa [TimerTable.lookup] using present
  refine ⟨{ timer with state := .cancelled, leaseOwner := none, leaseUntil := none },
    ?_, rfl, rfl⟩
  simp [cancelVisitTimers, TimerTable.lookup, hpresent, matching]

theorem cancel_visit_timers_preserves_terminal_states
    (table : TimerTable) (instanceId visitId : Nat) (key : TimerKey) (timer : Timer)
    (present : table.lookup key = some timer)
    (terminal : timer.state.isTerminal = true) :
    (cancelVisitTimers table instanceId visitId).lookup key = some timer := by
  have hpresent : table.timers key = some timer := by
    simpa [TimerTable.lookup] using present
  have notArmed : timer.state ≠ .armed := by
    intro armed
    rw [armed] at terminal
    simp [TimerState.isTerminal] at terminal
  simp [cancelVisitTimers, TimerTable.lookup, hpresent, notArmed]

theorem cancel_visit_timers_preserves_other_visit
    (table : TimerTable) (instanceId visitId : Nat) (key : TimerKey) (timer : Timer)
    (present : table.lookup key = some timer)
    (different : timer.workflowInstanceId ≠ instanceId ∨
      timer.nodeVisitId ≠ visitId) :
    (cancelVisitTimers table instanceId visitId).lookup key = some timer := by
  have hpresent : table.timers key = some timer := by
    simpa [TimerTable.lookup] using present
  have notMatch : ¬ (timer.workflowInstanceId = instanceId ∧
      timer.nodeVisitId = visitId ∧ timer.state = .armed) := by
    rcases different with h | h
    · intro cond
      exact h cond.1
    · intro cond
      exact h cond.2.1
  simp [cancelVisitTimers, TimerTable.lookup, hpresent, notMatch]

def validateFeedback (context : WorkflowContext) (payload : FastFeedbackPayload) :
    Option FeedbackConflict :=
  if context.currentVisitId ≠ some payload.nodeVisitId then some .staleVisit
  else if context.instanceStatus ≠ .active then some .inactiveInstance
  else if context.executionClass ≠ .business then some .nonBusiness
  else if context.instanceId ≠ payload.workflowInstanceId then some .instanceMismatch
  else none

def enqueueWake (featureEnabled : Bool) (outbox : Outbox) (entry : OutboxEntry) : Outbox :=
  if featureEnabled then outboxEnqueue outbox entry else outbox

def processFastFeedback (context : WorkflowContext) (state : EscalationState)
    (request : FastFeedbackRequest) : EscalationState × FastFeedbackReply :=
  match state.processed request.idempotencyKey with
  | some previous =>
      if previous.payload = request.payload then
        (state, .accepted previous.wakeKey true)
      else
        (state, .conflict .payloadMismatch)
  | none =>
      match validateFeedback context request.payload with
      | some cause => (state, .conflict cause)
      | none =>
          let wakeKey := request.payload.toWakeKey context.generation
          let timers := cancelVisitTimers state.timers
            request.payload.workflowInstanceId request.payload.nodeVisitId
          let entry := request.payload.toOutboxEntry context.generation
          let outbox := enqueueWake context.featureEnabled state.outbox entry
          let processed : Nat → Option ProcessedFeedback := fun key =>
            if key = request.idempotencyKey then
              some { payload := request.payload, wakeKey := wakeKey }
            else state.processed key
          ({ timers := timers, outbox := outbox, processed := processed },
            .accepted wakeKey false)

theorem outbox_enqueue_has_entry (outbox : Outbox) (entry : OutboxEntry) :
    (outboxEnqueue outbox entry entry.key).isSome = true := by
  unfold outboxEnqueue
  cases h : outbox entry.key with
  | some existing => simp [h]
  | none => simp [h]

theorem duplicate_wake_key_keeps_existing_outbox_entry
    (outbox : Outbox) (entry : OutboxEntry) (existing : OutboxEntry)
    (present : outbox entry.key = some existing) :
    outboxEnqueue outbox entry = outbox ∧
    outboxEnqueue outbox entry entry.key = some existing := by
  simp [outboxEnqueue, present]

theorem same_key_payload_mismatch_returns_409_without_state_change
    (context : WorkflowContext) (state : EscalationState) (request : FastFeedbackRequest)
    (previous : ProcessedFeedback)
    (stored : state.processed request.idempotencyKey = some previous)
    (mismatch : previous.payload ≠ request.payload) :
    (processFastFeedback context state request).1 = state ∧
    (processFastFeedback context state request).2 = .conflict .payloadMismatch ∧
    (processFastFeedback context state request).2.status = 409 := by
  simp [processFastFeedback, stored, mismatch, FastFeedbackReply.status]

theorem stale_visit_returns_409_without_state_change
    (context : WorkflowContext) (state : EscalationState) (request : FastFeedbackRequest)
    (fresh : state.processed request.idempotencyKey = none)
    (stale : context.currentVisitId ≠ some request.payload.nodeVisitId) :
    (processFastFeedback context state request).1 = state ∧
    (processFastFeedback context state request).2 = .conflict .staleVisit ∧
    (processFastFeedback context state request).2.status = 409 := by
  simp [processFastFeedback, fresh, validateFeedback, stale, FastFeedbackReply.status]

theorem inactive_instance_returns_409_without_state_change
    (context : WorkflowContext) (state : EscalationState) (request : FastFeedbackRequest)
    (fresh : state.processed request.idempotencyKey = none)
    (visitMatches : context.currentVisitId = some request.payload.nodeVisitId)
    (inactive : context.instanceStatus ≠ .active) :
    (processFastFeedback context state request).1 = state ∧
    (processFastFeedback context state request).2 = .conflict .inactiveInstance ∧
    (processFastFeedback context state request).2.status = 409 := by
  simp [processFastFeedback, fresh, validateFeedback, visitMatches, inactive,
    FastFeedbackReply.status]

theorem non_business_fast_feedback_returns_409_without_state_change
    (context : WorkflowContext) (state : EscalationState) (request : FastFeedbackRequest)
    (fresh : state.processed request.idempotencyKey = none)
    (visitMatches : context.currentVisitId = some request.payload.nodeVisitId)
    (active : context.instanceStatus = .active)
    (nonBusiness : context.executionClass ≠ .business) :
    (processFastFeedback context state request).1 = state ∧
    (processFastFeedback context state request).2 = .conflict .nonBusiness ∧
    (processFastFeedback context state request).2.status = 409 := by
  simp [processFastFeedback, fresh, validateFeedback, visitMatches, active,
    nonBusiness, FastFeedbackReply.status]

theorem accepted_fast_feedback_enqueues_wake
    (context : WorkflowContext) (state : EscalationState) (request : FastFeedbackRequest)
    (fresh : state.processed request.idempotencyKey = none)
    (valid : validateFeedback context request.payload = none)
    (enabled : context.featureEnabled = true) :
    (processFastFeedback context state request).2 =
        .accepted (request.payload.toWakeKey context.generation) false ∧
    ((processFastFeedback context state request).1.outbox
        (request.payload.toWakeKey context.generation)).isSome = true := by
  have hout : (outboxEnqueue state.outbox
      (request.payload.toOutboxEntry context.generation)
      (request.payload.toWakeKey context.generation)).isSome = true := by
    simpa [FastFeedbackPayload.toOutboxEntry] using
      outbox_enqueue_has_entry state.outbox
        (request.payload.toOutboxEntry context.generation)
  simp [processFastFeedback, fresh, valid, enqueueWake, enabled, hout]

theorem accepted_fast_feedback_cancels_visit_timers
    (context : WorkflowContext) (state : EscalationState) (request : FastFeedbackRequest)
    (fresh : state.processed request.idempotencyKey = none)
    (valid : validateFeedback context request.payload = none)
    (key : TimerKey) (timer : Timer)
    (present : state.timers.lookup key = some timer)
    (matching : timer.workflowInstanceId = request.payload.workflowInstanceId ∧
      timer.nodeVisitId = request.payload.nodeVisitId ∧ timer.state = .armed) :
    ∃ cancelled,
      (processFastFeedback context state request).1.timers.lookup key = some cancelled ∧
      cancelled.state = .cancelled := by
  have htimers : (processFastFeedback context state request).1.timers =
      cancelVisitTimers state.timers
        request.payload.workflowInstanceId request.payload.nodeVisitId := by
    simp [processFastFeedback, fresh, valid]
  rw [htimers]
  obtain ⟨cancelled, hlookup, hstate, _⟩ :=
    cancel_visit_timers_cancels_matching_armed_timer state.timers key timer
      request.payload.workflowInstanceId request.payload.nodeVisitId present matching
  exact ⟨cancelled, hlookup, hstate⟩

theorem fast_feedback_replay_is_idempotent
    (context : WorkflowContext) (state : EscalationState) (request : FastFeedbackRequest)
    (fresh : state.processed request.idempotencyKey = none)
    (valid : validateFeedback context request.payload = none) :
    let first := processFastFeedback context state request
    let second := processFastFeedback context first.1 request
    second.1 = first.1 ∧
    second.2 = .accepted (request.payload.toWakeKey context.generation) true := by
  simp [processFastFeedback, fresh, valid]

theorem fast_feedback_disabled_flag_enqueues_zero_wakes
    (context : WorkflowContext) (state : EscalationState) (request : FastFeedbackRequest)
    (fresh : state.processed request.idempotencyKey = none)
    (valid : validateFeedback context request.payload = none)
    (disabled : context.featureEnabled = false) :
    (processFastFeedback context state request).1.outbox = state.outbox := by
  simp [processFastFeedback, fresh, valid, enqueueWake, disabled]

inductive TransportResponse where
  | http (status : Nat) (ok : Bool) (requestId : Option WakeKey)
  | timeout
  deriving DecidableEq, Repr

inductive DeliveryAction where
  | acknowledged
  | stopped
  | retry (delaySeconds : Nat)
  | ignored
  deriving DecidableEq, Repr

def isExactAck (expected : WakeKey) (response : TransportResponse) : Bool :=
  match response with
  | .http status ok requestId =>
      decide (status = 200) && ok && decide (requestId = some expected)
  | .timeout => false

def isDeterministicClientError (status : Nat) : Bool :=
  decide (400 ≤ status) && decide (status < 500) &&
  decide (status ≠ 401) && decide (status ≠ 408) && decide (status ≠ 429)

def classifyDelivery (expected : WakeKey) (attempt : Nat)
    (response : TransportResponse) : DeliveryAction :=
  if isExactAck expected response then .acknowledged
  else
    match response with
    | .http status _ _ =>
        if isDeterministicClientError status then .stopped
        else .retry (backoffSeconds attempt)
    | .timeout => .retry (backoffSeconds attempt)

def deliverEntry (now : Nat) (expected : WakeKey) (entry : OutboxEntry)
    (response : TransportResponse) : OutboxEntry × DeliveryAction :=
  if entry.state = .pending then
    match classifyDelivery expected entry.attemptCount response with
    | .acknowledged => ({ entry with state := .delivered }, .acknowledged)
    | .stopped => ({ entry with state := .dead }, .stopped)
    | .retry delay =>
        ({ entry with
            attemptCount := entry.attemptCount + 1
            nextAttemptAt := now + delay }, .retry delay)
    | .ignored => (entry, .ignored)
  else (entry, .ignored)

theorem exact_ack_marks_entry_delivered
    (now : Nat) (expected : WakeKey) (entry : OutboxEntry)
    (pending : entry.state = .pending) :
    (deliverEntry now expected entry (.http 200 true (some expected))).2 = .acknowledged ∧
    (deliverEntry now expected entry (.http 200 true (some expected))).1.state =
      .delivered := by
  simp [deliverEntry, pending, classifyDelivery, isExactAck]

theorem non_200_response_never_acknowledged
    (expected : WakeKey) (status : Nat) (ok : Bool) (requestId : Option WakeKey)
    (notTwoHundred : status ≠ 200) :
    isExactAck expected (.http status ok requestId) = false := by
  simp [isExactAck, notTwoHundred]

theorem wrong_request_id_200_is_not_acknowledged
    (now : Nat) (expected other : WakeKey) (entry : OutboxEntry)
    (pending : entry.state = .pending) (different : other ≠ expected) :
    (deliverEntry now expected entry (.http 200 true (some other))).2 ≠ .acknowledged ∧
    (deliverEntry now expected entry (.http 200 true (some other))).1.state ≠
      .delivered := by
  have notAck : isExactAck expected (.http 200 true (some other)) = false := by
    simp [isExactAck, different]
  simp [deliverEntry, pending, classifyDelivery, notAck, isDeterministicClientError]

theorem ok_false_200_is_not_acknowledged
    (now : Nat) (expected : WakeKey) (entry : OutboxEntry)
    (pending : entry.state = .pending) :
    (deliverEntry now expected entry (.http 200 false (some expected))).2 ≠ .acknowledged ∧
    (deliverEntry now expected entry (.http 200 false (some expected))).1.state ≠
      .delivered := by
  simp [deliverEntry, pending, classifyDelivery, isExactAck, isDeterministicClientError]

theorem missing_request_id_200_is_not_acknowledged
    (now : Nat) (expected : WakeKey) (entry : OutboxEntry)
    (pending : entry.state = .pending) :
    (deliverEntry now expected entry (.http 200 true none)).2 ≠ .acknowledged ∧
    (deliverEntry now expected entry (.http 200 true none)).1.state ≠ .delivered := by
  simp [deliverEntry, pending, classifyDelivery, isExactAck, isDeterministicClientError]

theorem acknowledged_implies_exact_ack
    (expected : WakeKey) (attempt : Nat) (response : TransportResponse)
    (classified : classifyDelivery expected attempt response = .acknowledged) :
    isExactAck expected response = true := by
  unfold classifyDelivery at classified
  cases response with
  | timeout => simp [isExactAck] at classified
  | http status ok requestId =>
      by_cases ack : isExactAck expected (.http status ok requestId) = true
      · exact ack
      · have ackFalse : isExactAck expected (.http status ok requestId) = false := by
          cases h : isExactAck expected (.http status ok requestId) with
          | true => exact absurd h ack
          | false => rfl
        simp only [ackFalse, Bool.false_eq_true, ↓reduceIte] at classified
        split at classified <;> cases classified

theorem deliver_entry_delivers_only_on_acknowledged
    (now : Nat) (expected : WakeKey) (entry : OutboxEntry)
    (response : TransportResponse) (pending : entry.state = .pending)
    (delivered : (deliverEntry now expected entry response).1.state = .delivered) :
    classifyDelivery expected entry.attemptCount response = .acknowledged ∧
    isExactAck expected response = true := by
  have hclass : classifyDelivery expected entry.attemptCount response = .acknowledged := by
    cases hc : classifyDelivery expected entry.attemptCount response with
    | acknowledged => rfl
    | stopped => simp [deliverEntry, pending, hc] at delivered
    | retry delay => simp [deliverEntry, pending, hc] at delivered
    | ignored => simp [deliverEntry, pending, hc] at delivered
  exact ⟨hclass, acknowledged_implies_exact_ack expected entry.attemptCount response hclass⟩

theorem deterministic_4xx_stops_retry
    (expected : WakeKey) (attempt : Nat) (status : Nat) (ok : Bool)
    (requestId : Option WakeKey)
    (ge : 400 ≤ status) (lt : status < 500)
    (not401 : status ≠ 401) (not408 : status ≠ 408) (not429 : status ≠ 429) :
    classifyDelivery expected attempt (.http status ok requestId) = .stopped := by
  have notTwoHundred : status ≠ 200 := by omega
  have client : isDeterministicClientError status = true := by
    simp [isDeterministicClientError, ge, lt, not401, not408, not429]
  have notAck : isExactAck expected (.http status ok requestId) = false := by
    simp [isExactAck, notTwoHundred]
  simp [classifyDelivery, notAck, client]

theorem deterministic_4xx_marks_dead_without_delivery
    (now : Nat) (expected : WakeKey) (entry : OutboxEntry)
    (status : Nat) (ok : Bool) (requestId : Option WakeKey)
    (pending : entry.state = .pending)
    (ge : 400 ≤ status) (lt : status < 500)
    (not401 : status ≠ 401) (not408 : status ≠ 408) (not429 : status ≠ 429) :
    (deliverEntry now expected entry (.http status ok requestId)).1.state = .dead ∧
    (deliverEntry now expected entry (.http status ok requestId)).2 = .stopped := by
  have stop := deterministic_4xx_stops_retry expected entry.attemptCount status ok
    requestId ge lt not401 not408 not429
  simp [deliverEntry, pending, stop]

theorem terminal_delivery_entry_never_retries
    (now : Nat) (expected : WakeKey) (entry : OutboxEntry)
    (notPending : entry.state ≠ .pending) (response : TransportResponse) :
    deliverEntry now expected entry response = (entry, .ignored) := by
  cases hs : entry.state with
  | pending => exact absurd hs notPending
  | delivered => simp [deliverEntry, hs]
  | dead => simp [deliverEntry, hs]

theorem retry_delay_bounded
    (expected : WakeKey) (attempt : Nat) (response : TransportResponse)
    (delay : Nat) (classified : classifyDelivery expected attempt response = .retry delay) :
    delay ≤ 600 := by
  cases response with
  | http status ok requestId =>
      simp only [classifyDelivery] at classified
      split at classified
      · cases classified
      · split at classified
        · cases classified
        · cases classified
          exact backoff_bounded attempt
  | timeout =>
      simp only [classifyDelivery] at classified
      cases classified
      exact backoff_bounded attempt

theorem retry_schedules_within_600_seconds
    (now : Nat) (expected : WakeKey) (entry : OutboxEntry)
    (response : TransportResponse) (delay : Nat)
    (pending : entry.state = .pending)
    (classified : classifyDelivery expected entry.attemptCount response = .retry delay) :
    (deliverEntry now expected entry response).2 = .retry delay ∧
    (deliverEntry now expected entry response).1.attemptCount =
      entry.attemptCount + 1 ∧
    (deliverEntry now expected entry response).1.nextAttemptAt = now + delay ∧
    (deliverEntry now expected entry response).1.nextAttemptAt ≤ now + 600 := by
  have hb : delay ≤ 600 := retry_delay_bounded expected entry.attemptCount response
    delay classified
  simp [deliverEntry, pending, classified]
  omega


-- ── Owner Assistance SLA Escalation Liveness (OWNER_PENDING -> HR_ESCALATION_WAKE) ──

def ownerAssistanceSlaRegistration
    (caseKey instanceId visitId ownerId createdAt slaSeconds : Nat)
    (execClass : ExecutionClass) : Registration :=
  { timerKind := .hrEscalationSla
    targetKey := caseKey
    workflowInstanceId := instanceId
    nodeVisitId := visitId
    ownerPrincipalId := some ownerId
    executionClass := execClass
    firstFireAt := createdAt + slaSeconds
    hardDeadlineAt := some (createdAt + slaSeconds)
    maxAttempts := 5
    generation := 1 }

theorem owner_assistance_sla_registration_arms_escalation_timer
    (table : TimerTable) (caseKey instanceId visitId ownerId createdAt slaSeconds : Nat)
    (execClass : ExecutionClass)
    (absent : table.lookup ⟨.hrEscalationSla, caseKey⟩ = none) :
    let reg := ownerAssistanceSlaRegistration caseKey instanceId visitId ownerId
      createdAt slaSeconds execClass
    (table.register reg).1.lookup ⟨.hrEscalationSla, caseKey⟩ = some reg.toTimer ∧
    reg.toTimer.state = .armed ∧
    reg.toTimer.nextFireAt = createdAt + slaSeconds ∧
    reg.toTimer.hardDeadlineAt = some (createdAt + slaSeconds) := by
  dsimp only
  have h := new_registration_creates_armed_timer_with_deadline table
    (ownerAssistanceSlaRegistration caseKey instanceId visitId ownerId
      createdAt slaSeconds execClass)
    (by simpa [ownerAssistanceSlaRegistration, Registration.key] using absent)
  refine ⟨by simpa [ownerAssistanceSlaRegistration, Registration.key] using h.1, h.2.1, rfl, h.2.2.1⟩

theorem unresolved_owner_pending_emits_hr_wake_at_deadline
    (caseKey instanceId visitId ownerId createdAt slaSeconds now : Nat)
    (context : WorkflowContext) (outbox : Outbox)
    (enabled : context.featureEnabled = true)
    (business : context.executionClass = .business)
    (active : context.instanceStatus = .active)
    (sameInstance : context.instanceId = instanceId)
    (sameVisit : context.currentVisitId = some visitId)
    (due : createdAt + slaSeconds ≤ now) :
    let timer := (ownerAssistanceSlaRegistration caseKey instanceId visitId ownerId
      createdAt slaSeconds .business).toTimer
    let outbox' := emitTimerWake context timer .slaExhausted now outbox
    (outbox' { workflowInstanceId := instanceId
               nodeVisitId := visitId
               reason := .slaExhausted
               generation := 1 }).isSome = true := by
  dsimp only
  have hgate : TimerWakeGate context
      (ownerAssistanceSlaRegistration caseKey instanceId visitId ownerId
        createdAt slaSeconds .business).toTimer now := by
    refine ⟨enabled, rfl, business, active, sameVisit, sameInstance.symm, rfl, due⟩
  have hallow : timerWakeAllowed context
      (ownerAssistanceSlaRegistration caseKey instanceId visitId ownerId
        createdAt slaSeconds .business).toTimer now = true := by
    simp [timerWakeAllowed, hgate]
  simp only [emitTimerWake, timerWakeEntry, hallow, ↓reduceIte]
  exact outbox_enqueue_has_entry outbox _

theorem owner_resolution_cancels_sla_timer_suppressing_wake
    (caseKey instanceId visitId ownerId createdAt slaSeconds now : Nat)
    (context : WorkflowContext) :
    let timer := (ownerAssistanceSlaRegistration caseKey instanceId visitId ownerId
      createdAt slaSeconds .business).toTimer
    let cancelled := (cancelTimerStep timer).1
    cancelled.state = .cancelled ∧
    timerWakeEntry context cancelled .slaExhausted now = none := by
  dsimp only
  have hcancel : (cancelTimerStep
      (ownerAssistanceSlaRegistration caseKey instanceId visitId ownerId
        createdAt slaSeconds .business).toTimer).1.state = .cancelled := by
    simp [cancelTimerStep, ownerAssistanceSlaRegistration, Registration.toTimer]
  refine ⟨hcancel, ?_⟩
  apply terminal_timer_never_emits_timer_wake
  simp [hcancel, TimerState.isTerminal]

end SvcWorkflow.WorkflowTimer
