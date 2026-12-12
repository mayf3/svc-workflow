import Std
/-! Distinguish local snapshot drift from loss of global authorization.
    A local denial may advance the cursor only inside a valid global transaction.
    Persistent progress assumes those cursor commits eventually finish. -/
set_option autoImplicit false
namespace Obligation.Progress

structure State where
  cursor : Nat
  spent : Nat
  pending : Option Nat
  deriving DecidableEq

def advance (s : State) (size : Nat) := (s.cursor+1) % size

def tryReserve (size : Nat) (s : State) (globalOK sameRoot : Bool) : State :=
  if !globalOK || s.pending.isSome || size = 0 then s
  else if sameRoot then ⟨advance s size,s.spent+1,some s.cursor⟩
  else {s with cursor := advance s size}

theorem pending_preserved (s : State) (root : Nat) (g changed : Bool) (n : Nat)
    (h : s.pending = some root) : tryReserve n s g changed = s := by
  simp [tryReserve,h]

theorem global_denial (s : State) (n : Nat) (verified : Bool) :
    tryReserve n s false verified = s := by simp [tryReserve]

theorem no_debit_on_drift (s : State) (n : Nat) (pos : 0 < n) (idle : s.pending = none) :
    let r := tryReserve n s true false
    r.spent = s.spent ∧ r.pending = none ∧ r.cursor = (s.cursor+1)%n := by
  simp [tryReserve,idle,Nat.ne_of_gt pos,advance]

/-- Each drift in the prefix is fully local, each durable cursor commit
    succeeds, and the next root has not yet reserved a slot. -/
def skips (n : Nat) (s : State) : Nat → State
  | 0 => s
  | k+1 => tryReserve n (skips n s k) true false

theorem skip_invariant (s : State) (n k : Nat) (pos : 0 < n) (valid : s.cursor < n)
    (idle : s.pending = none) :
    (skips n s k).cursor = (s.cursor+k)%n ∧
    (skips n s k).spent = s.spent ∧ (skips n s k).pending = none := by
  induction k with
  | zero => simp [skips,Nat.mod_eq_of_lt valid,idle]
  | succ k ih =>
    have step := no_debit_on_drift (skips n s k) n pos ih.2.2
    simp only [skips,step.2.2,step.1,step.2.1,ih.1,ih.2.1]
    simp [Nat.mod_add_mod,Nat.add_assoc]

theorem cannot_starve_next (s : State) (n k : Nat) (pos : 0 < n) (valid : s.cursor < n)
    (idle : s.pending = none) :
    let r := tryReserve n (skips n s k) true true
    r.pending = some ((s.cursor+k)%n) ∧ r.spent = s.spent+1 := by
  obtain ⟨a,b,c⟩ := skip_invariant s n k pos valid idle
  simp [tryReserve,c,Nat.ne_of_gt pos,a,b]

def abortEveryTime (s : State) : Nat → State
  | 0 => s
  | n+1 => abortEveryTime s n

theorem old_cursor_stuck (s : State) (n : Nat) :
    (abortEveryTime s n).cursor = s.cursor := by
  induction n with
  | zero => rfl
  | succ n ih => exact ih

structure Anchor where
  clock : Nat
  epoch : Nat
  deriving DecidableEq

def canFollow (floor next : Anchor) :=
  decide (floor.clock ≤ next.clock ∧ floor.epoch ≤ next.epoch)

def keep (floor next : Anchor) (trusted : Bool) :=
  if trusted && canFollow floor next then next else floor

theorem earlier_rejected_after_change (floor next older : Anchor)
    (ok : canFollow floor next = true)
    (olderEpoch : older.epoch < next.epoch ∨ older.clock < next.clock) :
    canFollow (keep floor next true) older = false := by
  simp [keep,ok]
  simp [canFollow]
  omega

theorem cannot_poison (floor foreign : Anchor) : keep floor foreign false = floor := rfl

theorem unrecorded_denial :
    let a : Anchor := ⟨10,1⟩
    let b : Anchor := ⟨12,2⟩
    let retry : Anchor := ⟨11,1⟩
    canFollow a retry = true ∧ canFollow (keep a b true) retry = false := by decide

def agrees (expected : Nat) (reading : Option Nat) := decide (reading = some expected)

theorem replacement_without_time_change (expected different : Nat) (neq : different ≠ expected) :
    agrees expected (some expected) = true ∧ agrees expected (some different) = false ∧
    agrees expected none = false := by simp [agrees,neq]

/-- A host that cannot protect the final decision interval cannot derive
    stability from any finite collection of earlier reads alone. -/
theorem last_read_not_atomic (k : Nat) :
    ∃ f g : Nat → Nat, (∀ t ≤ k, f t = g t) ∧ f (k+1) ≠ g (k+1) := by
  refine ⟨fun _ => 0,fun t => if t ≤ k then 0 else 1,?_,?_⟩
  · intro t h; simp [h]
  · simp [show ¬ k+1 ≤ k by omega]

inductive Candidate where
  | reserved | staged | switched | ready | restore | rejected | hold
  deriving DecidableEq

/-- Local denials must not erase a durable switch. Missing outcome evidence
    after a switch cannot justify publication. -/
def failed (p : Candidate) (outcomeKnown : Bool) : Candidate :=
  match p with
  | .reserved | .staged => .rejected
  | .switched => if outcomeKnown then .restore else .hold
  | _ => .hold

theorem denied_never_published (p : Candidate) (known : Bool) :
    failed p known ≠ .ready := by
  cases p <;> cases known <;> decide

theorem pending_must_reconcile (p : Candidate) (known : Bool) (h : p = .switched) :
    failed p known = .restore ∨ failed p known = .hold := by
  subst p
  cases known <;> decide

theorem pre_switch_rejection (p : Candidate) (known : Bool)
    (phase : p = .reserved ∨ p = .staged) : failed p known = .rejected := by
  rcases phase with rfl | rfl <;> rfl

end Obligation.Progress
