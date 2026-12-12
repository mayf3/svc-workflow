import Std

/-! Model of the single writer at each durable boundary. Numbers denote
    distinct verified image identities. Atomic rename, durable fsync,
    trusted host grants and a non-rewound independent witness are assumptions.
    The proofs do not establish those physical facts. -/
set_option autoImplicit false

namespace Obligation.Durability

structure Disk where
  current : Nat
  next : Option Nat
  deriving DecidableEq, Repr

def complete (fresh : Nat) : Disk := ⟨fresh,none⟩
def pending (old fresh : Nat) : Disk := ⟨old,some fresh⟩

/-- The host already retained the decision (old, fresh). -/
def install (old fresh : Nat) (d : Disk) : Option Disk :=
  if d.current = old then
    if d.next = some fresh then some (complete fresh) else none
  else if d = complete fresh then some d else none

theorem exactly_two {a b : Nat} (diff : a ≠ b) (d : Disk) :
    install a b d = some (complete b) ↔ d = pending a b ∨ d = complete b := by
  rcases d with ⟨c,n⟩
  by_cases h : c = a
  · subst c
    simp [install,pending,complete,diff]
  · simp [install,pending,complete,h]

theorem one_result {a b : Nat} {d r : Disk} (h : install a b d = some r) :
    r = complete b := by
  unfold install at h
  split at h
  · split at h
    · exact (Option.some.inj h).symm
    · contradiction
  · split at h
    · rename_i e
      exact (Option.some.inj h).symm.trans e
    · contradiction

theorem restart_after_commit {a b : Nat} (diff : a ≠ b) {d r : Disk}
    (h : install a b d = some r) :
    install a b r = some r := by
  rw [one_result h]
  exact (exactly_two diff _).2 (.inr rfl)

theorem missing_prepared (a b : Nat) : install a b (complete a) = none := by
  simp [install,complete]

/-- Reconstructing a decision from an old image by resubmitting is unsound. -/
theorem two_possible_debits (a : Nat) :
    ∃ b c, b ≠ c ∧ install a b (pending a b) = some (complete b) ∧
                      install a c (pending a c) = some (complete c) :=
  ⟨a+1,a+2,by simp [install,pending]⟩

structure Snapshot where
  localHead : Nat
  witness : Nat
  historicalMaximum : Nat
  deriving DecidableEq

def view (s : Snapshot) := (s.localHead,s.witness)
def current (s : Snapshot) : Prop := s.localHead = s.historicalMaximum

theorem independent_anchor {s : Snapshot} (trusted : s.witness = s.historicalMaximum) :
    current s ↔ s.localHead = s.witness := by rw [trusted]; rfl

theorem double_rewind :
    ¬ ∃ classify : Nat × Nat → Prop, ∀ s : Snapshot, classify (view s) ↔ current s := by
  rintro ⟨f,h⟩
  have a := (h ⟨1,1,1⟩).2 rfl
  have b := (h ⟨1,1,2⟩).1 a
  exact (by unfold current; decide : ¬current ⟨1,1,2⟩) b

structure Envelope where
  installation : Nat
  rootSet : Nat
  grant : Nat
  checker : Nat
  policy : Nat
  deadline : Nat
  deriving DecidableEq

def enroll (pin requested : Envelope) (first empty : Bool) : Bool :=
  first && empty && decide (pin = requested)

theorem admission_exact (p r : Envelope) (first empty : Bool) :
    enroll p r first empty = true ↔ first = true ∧ empty = true ∧ p = r := by
  simp [enroll,and_assoc]

theorem complete_wipe_not_first (p : Envelope) :
    enroll p p false true = false := rfl

/-- If the same authority can grant first enrollment twice, both runs
    can consume their whole local budgets. -/
theorem reset_cost (n : Nat) (pos : 0 < n) : n < n+n := by omega

structure Choice where
  high : Nat
  receivers : Nat
  deriving DecidableEq

def ok (old needed : Nat) (c : Choice) : Bool :=
  decide (old ≤ c.high ∧ needed ≤ c.receivers)

def prune (old needed : Nat) (options : List Choice) := options.filter (ok old needed)

theorem preserve_feasible {c : Choice} (old n : Nat) (xs : List Choice) :
    c ∈ prune old n xs ↔ c ∈ xs ∧ old ≤ c.high ∧ n ≤ c.receivers := by
  simp [prune,ok]

theorem idempotent (old n : Nat) (xs : List Choice) :
    prune old n (prune old n xs) = prune old n xs := by
  apply List.filter_eq_self.mpr
  intro c h
  exact (List.mem_filter.mp h).2

theorem strictly_better :
    prune 2 2 [⟨1,2⟩,⟨2,1⟩,⟨2,2⟩] = [⟨2,2⟩] := by decide

theorem must_revalidate (high n : Nat) (positive : 0 < n) :
    ok high n ⟨high,n⟩ = true ∧ ok high n ⟨high,n-1⟩ = false := by
  simp [ok]
  omega

end Obligation.Durability
