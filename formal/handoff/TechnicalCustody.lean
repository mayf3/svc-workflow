import Std

/-!
Investigation of proposed CTR-ADH-007 before HUMAN_REQUIRED. Lean 4.19.0:
`lean -DwarningAsError=true formal/handoff/TechnicalCustody.lean`.
One enrolled, open obligation at one decision revision. Adapted from
self-healing-v1@f9c03460, formal/ObligationTransfer.lean (original operation
binding, one active writer, atomic cutover) and SelfHealingLoop.tla (named hold).
The canonical custody CAS commits acceptance before a lossy ACK. A source
PENDING_HANDOFF row can still require reconciliation after the commit. It
cannot then authorize a second business writer. The receiver's binding and
transaction ID can be re-read from the canonical store after restart.

Premises: authenticated source grants and wait records, current authorization
checked under the CAS, durable indexed storage, atomic steps, and availability
when a read succeeds. An external ticket would need independent validation and
a canonical custody commit at this boundary. Delivery, repair completion and
real database correctness are outside the theorem. No production authority.
-/
namespace Proposed.TechnicalCustody

structure Key where
  domain : Nat
  instanceId : Nat
  visit : Nat
  caseId : Nat
  revision : Nat
  deriving DecidableEq

inductive Work where
  | repair (operation originalAcceptance : Nat)
  | readOriginal (operation attempt payloadDigest : Nat)
  | reuseDecision (decisionRef : Nat)
  | followDependency (dependencyRef : Nat)
  | gatherEvidence (missingRef : Nat)
  deriving DecidableEq

structure Offer where
  key : Key
  originalOwner : Nat
  target : Nat
  authorityRef : Nat
  work : Work
  deriving DecidableEq

/-- A trusted authorization fact supplied by the issuing authority under the
commit lock. The presented principal and permitted offer are checked separately. -/
structure Grant where
  subject : Nat
  permitted : Offer
  deriving DecidableEq

/-- Can only represent a canonical commit for this binding. The natural number
names its persisted transaction, supplied by the store, never by the ACK. -/
structure Receipt (o : Offer) where
  transaction : Nat
  grant : Grant
  bound : grant = ⟨o.target,o⟩

/-- A verifiable source record for the original role's named wait. -/
structure WaitFact where
  offer : Offer
  responsible : Nat
  releaseConditionRef : Nat
  sourceRecordRef : Nat
  deriving DecidableEq

inductive SourceRow where
  | pending
  | waiting (releaseConditionRef sourceRecordRef : Nat)
  deriving DecidableEq

structure Store (o : Offer) where
  source : Option SourceRow
  accepted : Option (Receipt o)
  wire : Option (Key × Nat)      -- untrusted, volatile notification

def initial (o : Offer) : Store o := ⟨some .pending, none, none⟩

inductive Event where
  | commit (authenticatedPrincipal : Nat) (grant : Grant) (transaction : Nat)
  | registerWait (fact : WaitFact)
  | failedOrUnknown             -- no authoritative reply
  | restart                    -- lose in-flight notification
  | notice (key : Key) (transaction : Nat) -- possibly untrue
  | readback (key : Key)
  | settle

def step (o : Offer) (s : Store o) : Event → Store o
  | .commit actor g tx =>
    if h : s.source.isSome ∧ s.accepted.isNone ∧ actor = o.target ∧ g = ⟨o.target,o⟩ then
      {s with accepted := some ⟨tx, g, h.2.2.2⟩, wire := some (o.key,tx)} else s
  | .registerWait fact =>
    if s.source.isSome ∧ s.accepted.isNone ∧ fact.offer = o ∧ fact.responsible = o.originalOwner then
      {s with source := some (.waiting fact.releaseConditionRef fact.sourceRecordRef)} else s
  | .failedOrUnknown | .restart => {s with wire := none}
  | .notice k tx => {s with wire := some (k,tx)}
  | .readback k => if k = o.key then {s with wire := s.accepted.map (fun r => (k,r.transaction))} else s
  | .settle => match s.accepted with
    | none => s
    | some r => if s.wire = some (o.key,r.transaction) then {s with source := none} else s

def run (o : Offer) (s : Store o) (events : List Event) : Store o := events.foldl (step o) s

/-- Raw storage can contain both pieces of evidence. Only the original role
before a canonical commit, or the committed receiver afterwards, owns the work. -/
def HeldBy (o : Offer) (s : Store o) (p : Nat) : Prop :=
  (s.accepted.isSome = true ∧ p = o.target) ∨
  (s.accepted = none ∧ s.source.isSome = true ∧ p = o.originalOwner)

def Covered (s : Store o) : Prop := s.source.isSome = true ∨ s.accepted.isSome = true

theorem step_preserves_coverage (o : Offer) (s : Store o) (e : Event) (h : Covered s) :
    Covered (step o s e) := by
  cases e with
  | commit actor g tx => simp only [step]; split <;> simp_all [Covered]
  | registerWait fact => simp only [step]; split <;> simp_all [Covered]
  | failedOrUnknown | restart | notice => exact h
  | readback k => simp only [step]; split <;> exact h
  | settle =>
    cases ha : s.accepted with
    | none => simpa [step, ha] using h
    | some r => simp only [step, ha]; split <;> simp_all [Covered]

theorem trace_preserves_coverage (o : Offer) (s : Store o) (events : List Event) (h : Covered s) :
    Covered (run o s events) := by
  induction events generalizing s with
  | nil => exact h
  | cons e es ih => exact ih (step o s e) (step_preserves_coverage o s e h)

theorem every_trace_has_exactly_one_holder (o : Offer) (events : List Event) :
    ∃ p, HeldBy o (run o (initial o) events) p ∧ ∀ q, HeldBy o (run o (initial o) events) q → q = p := by
  let s := run o (initial o) events
  have covered : Covered s := trace_preserves_coverage o (initial o) events (by simp [initial, Covered])
  change ∃ p, HeldBy o s p ∧ ∀ q, HeldBy o s q → q = p
  cases hr : s.accepted with
  | none => exact ⟨o.originalOwner, by simp_all [HeldBy, Covered], by simp_all [HeldBy]⟩
  | some r => exact ⟨o.target, by simp [HeldBy, hr], by simp [HeldBy, hr]⟩

inductive Duty where
  | pending (owner : Nat) (work : Work)
  | waiting (owner : Nat) (work : Work) (releaseConditionRef sourceRecordRef : Nat)
  | accepted (receiver : Nat) (work : Work) (transaction : Nat)
  deriving DecidableEq

/-- Logical lookup by original R/revision. A stale copy of the sender's pending
row remains independently discoverable until ACK settlement. No wire data is used. -/
def discover (o : Offer) (s : Store o) (k : Key) : Option Duty :=
  if k ≠ o.key then none else
  match s.accepted, s.source with
  | some r, _ => some (.accepted o.target o.work r.transaction)
  | none, some .pending => some (.pending o.originalOwner o.work)
  | none, some (.waiting release ref) => some (.waiting o.originalOwner o.work release ref)
  | none, none => none

theorem every_trace_is_rediscoverable (o : Offer) (events : List Event) :
    (discover o (run o (initial o) events) o.key).isSome = true := by
  let s := run o (initial o) events
  have h : Covered s := trace_preserves_coverage o (initial o) events (by simp [Covered, initial])
  change (discover o s o.key).isSome = true
  cases ha : s.accepted <;> cases hs : s.source <;> simp_all [Covered, discover]
  rename_i row; cases row <;> rfl

theorem transport_cannot_release_original (o : Offer) (k : Key) (tx : Nat) :
    discover o (run o (initial o) [.notice k tx, .settle, .failedOrUnknown, .restart]) o.key =
        some (.pending o.originalOwner o.work) := by simp [discover, run, step, initial, List.foldl]

theorem wrong_identity_or_grant_rejected (o : Offer) (s : Store o) (actor tx : Nat) (g : Grant)
    (wrong : actor ≠ o.target ∨ g ≠ ⟨o.target,o⟩) : step o s (.commit actor g tx) = s := by
  rcases wrong with ha | hg <;> simp [step, *]

theorem unmatched_ack_cannot_settle (o : Offer) (s : Store o) (r : Receipt o)
    (committed : s.accepted = some r) (wrong : s.wire ≠ some (o.key,r.transaction)) :
    step o s .settle = s := by simp [step, committed, wrong]

theorem named_wait_survives_restart (o : Offer) (release ref : Nat) :
    discover o (run o (initial o)
      [.registerWait ⟨o,o.originalOwner,release,ref⟩, .failedOrUnknown, .restart]) o.key =
      some (.waiting o.originalOwner o.work release ref) := by simp [run, step, initial, discover, List.foldl]

theorem lost_ack_preserves_two_records_one_custodian (o : Offer) (tx : Nat) :
    let s := run o (initial o) [.commit o.target ⟨o.target,o⟩ tx, .restart, .settle]
    s.source = some .pending ∧ s.wire = none ∧ HeldBy o s o.target ∧
    discover o s o.key = some (.accepted o.target o.work tx) := by
  simp [run, initial, step, List.foldl, HeldBy, discover]

theorem same_key_recovery_uses_original_tx (o : Offer) (tx replayTx : Nat) :
    let s := run o (initial o) [.commit o.target ⟨o.target,o⟩ tx, .restart,
      .commit o.target ⟨o.target,o⟩ replayTx, .readback o.key, .settle, .restart]
    s.source = none ∧ discover o s o.key = some (.accepted o.target o.work tx) := by
  simp [run, initial, step, List.foldl, discover]

theorem unknown_wait_binds_original_effect (o : Offer) (op attempt digest release ref : Nat)
    (kind : o.work = .readOriginal op attempt digest) :
    discover o (run o (initial o) [.registerWait ⟨o,o.originalOwner,release,ref⟩, .restart]) o.key =
    some (.waiting o.originalOwner (.readOriginal op attempt digest) release ref) := by
  simp [run, initial, step, List.foldl, discover, kind]

/-- Mutation: clear the sender when a send is attempted. A lost send and a
restart now leave no named, recoverable responsibility in either ledger. -/
theorem release_before_acceptance_loses_duty (o : Offer) :
    let cleared := {(initial o) with source := none}
    let afterLoss := run o cleared [.failedOrUnknown, .restart, .readback o.key, .settle]
    discover o afterLoss o.key = none ∧ ∀ p, ¬ HeldBy o afterLoss p := by
  simp [run, initial, step, List.foldl, discover, HeldBy]

/-! ## Independent command deadlines

This arithmetic slice models monotonic elapsed ticks from each new command's
entry through its last budget check. The absolute deadline stays fixed for
all steps of that command. Zero remaining ticks cannot pass that check. It
models neither database commit outcomes nor admission, handoff or delivery.
-/
structure CommandWindow where
  enteredAt : Nat
  allowance : Nat

def remainingTicks (cmd : CommandWindow) (now : Nat) : Nat :=
  (cmd.enteredAt + cmd.allowance) - now

/-- Arbitrary work ahead of B shifts B's entry and all its checks equally.
At entry (`elapsedB = 0`), B has its full allowance; later only B's time counts. -/
theorem independent_command_keeps_own_budget (pageEntry timeBeforeB allowanceB elapsedB : Nat) :
    remainingTicks ⟨pageEntry + timeBeforeB, allowanceB⟩ (pageEntry + timeBeforeB + elapsedB) =
      allowanceB - elapsedB := Nat.add_sub_add_left (pageEntry + timeBeforeB) allowanceB elapsedB

/-- Subsequent steps consume the carried remainder, including exhaustion.
No later step can refresh a command to its original budget. -/
theorem same_command_consumes_carried_remainder (cmd : CommandWindow) (now elapsed : Nat) :
    remainingTicks cmd (now + elapsed) = remainingTicks cmd now - elapsed :=
  Nat.sub_add_eq (cmd.enteredAt + cmd.allowance) now elapsed

theorem same_command_budget_never_increases (cmd : CommandWindow) (earlier later : Nat)
    (monotoneClock : earlier ≤ later) :
    remainingTicks cmd later ≤ remainingTicks cmd earlier ∧
    (remainingTicks cmd earlier = 0 → remainingTicks cmd later = 0) := by
  have smaller : remainingTicks cmd later ≤ remainingTicks cmd earlier :=
    Nat.sub_le_sub_left monotoneClock (cmd.enteredAt + cmd.allowance)
  exact ⟨smaller, fun exhausted => Nat.eq_zero_of_le_zero (exhausted ▸ smaller)⟩

/-- With a 5000-tick allowance A passes its last check at 4800. B enters then,
works for 400 ticks and should still have 4600 left. Reusing A's page origin
would instead deny B at its check at 5200. Both commands fit individually. -/
theorem page_shared_deadline_rejects_timely_second_command :
    let pageCommand : CommandWindow := ⟨0, 5000⟩
    let secondCommand : CommandWindow := ⟨4800, 5000⟩
    remainingTicks pageCommand 4800 > 0 ∧
    remainingTicks secondCommand 5200 = 4600 ∧ remainingTicks pageCommand 5200 = 0 := by decide

end Proposed.TechnicalCustody
