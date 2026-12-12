import Std

/- Captured checkpoints and publication observations. A witness is the
   result of reconstructing the full typed projection from a trusted pair of
   native snapshots. None means no trusted observation. A verified observation
   of absence can itself be a value. No cryptography or OS semantics assumed. -/
namespace Obligation.Observation

structure Full where
  source : Nat
  prior : Nat
  fresh : Nat
  graph : Nat
  requests : List Nat
  responses : List Nat
  deriving DecidableEq

def publicView (r : Full) := r.graph

theorem hidden_identity (a b : Full) (same : a.graph = b.graph)
    (different : a.fresh ≠ b.fresh) :
    publicView a = publicView b ∧ a ≠ b := by
  refine ⟨same, ?_⟩
  intro eq
  exact different (congrArg Full.fresh eq)

theorem no_inverse :
    ¬ ∃ decode : Nat → Full, ∀ r, decode (publicView r) = r := by
  rintro ⟨decode, law⟩
  let a : Full := ⟨1,9,10,7,[41],[51]⟩
  let b : Full := ⟨1,9,11,7,[42],[52]⟩
  have falseId : a = b := (law a).symm.trans (law b)
  exact (hidden_identity a b rfl (by decide +revert)).2 falseId

def confirm {α : Type} [DecidableEq α] (read : Option α) (report : α) :=
  decide (read = some report)

theorem reconstruct {α : Type} [DecidableEq α] (read : Option α) (report : α) :
    confirm read report = true ↔ read = some report := by simp [confirm]

theorem unique {α : Type} [DecidableEq α] {a b : α} {r : Option α}
    (ha : confirm r a) (hb : confirm r b) : a = b := by
  exact Option.some.inj (((reconstruct _ _).mp ha).symm.trans ((reconstruct _ _).mp hb))

theorem substitution {α : Type} [DecidableEq α] {a b : α} (h : a ≠ b) :
    confirm (some a) b = false := by simp [confirm, h]

theorem receipt_preserved {x y : Full} (h : confirm (some x) y) :
    x.source = y.source ∧ x.prior = y.prior ∧ x.fresh = y.fresh ∧
    x.requests = y.requests ∧ x.responses = y.responses := by
  have e := Option.some.inj ((reconstruct _ _).mp h)
  subst y
  simp

theorem missing_read : confirm (none : Option (Option Nat)) none = false ∧
    confirm (some (none : Option Nat)) none = true := by decide

/- Editing must finish strictly before the precommitted natural slot.
   A test clock for edits cannot also be the timeout clock for a held lock. -/
def inWindow (start slot t : Nat) := decide (start ≤ t ∧ t < slot)

theorem safe_prefix {start slot budget : Nat}
    (enough : start + budget < slot) (edits : List Nat)
    (bound : ∀ t ∈ edits, start ≤ t ∧ t ≤ start + budget) :
    edits.all (inWindow start slot) = true := by
  apply List.all_eq_true.mpr
  intro t m
  have p := bound t m
  simp [inWindow, p.1, Nat.lt_of_le_of_lt p.2 enough]

theorem strict_boundary (start slot delay : Nat) :
    inWindow start slot (start + delay) = true ↔ delay < slot - start := by
  simp only [inWindow, decide_eq_true_eq]
  omega

theorem cross_slot :
    inWindow 0 30000 20524 = true ∧ inWindow 0 20000 20524 = false ∧
    inWindow 0 20524 20524 = false := by decide

theorem cannot_reserve_forever (start slot : Nat) :
    ∃ delay, inWindow start slot (start + delay) = false := by
  exact ⟨slot, by simp [inWindow]⟩

def expired (start now budget : Nat) := decide (start + budget ≤ now)

theorem frozen_timeout (start budget : Nat) (positive : 0 < budget) :
    expired start start budget = false ∧ expired start (start + budget) budget = true := by
  simp only [expired, decide_eq_false_iff_not, decide_eq_true_eq]
  omega

/- One live independent custodian and a private pipe. Worker death closes
   only the worker's own writer. Physical shutdown still needs supervision. -/
inductive Stage where
  | owned | stopping | checked | removed | unknown
  deriving DecidableEq

def lost (custodian : Bool) (inherited : Nat) : Stage :=
  if !custodian then .unknown else if inherited = 0 then .stopping else .owned

def verify (state : Stage) (stopped same : Bool) : Stage :=
  if state = .stopping ∧ stopped ∧ same then .checked else .unknown

def finish (s : Stage) (gone : Bool) : Stage :=
  if s = .checked ∧ gone then .removed else .unknown

def cleaned (custodian : Bool) (inherited : Nat) (stopped same gone : Bool) :=
  decide (finish (verify (lost custodian inherited) stopped same) gone = .removed)

theorem exact_cleanup (m : Bool) (n : Nat) (s i g : Bool) :
    cleaned m n s i g = true ↔ m = true ∧ n = 0 ∧ s = true ∧ i = true ∧ g = true := by
  cases m <;> cases n <;> cases s <;> cases i <;> cases g <;>
    simp [cleaned, lost, verify, finish]

theorem single_writer (n : Nat) :
    cleaned true (n + 1) true true true = false ∧
    cleaned true 0 true true true = true := by
  simp [cleaned, lost, verify, finish]

theorem orphan_ambiguous :
    cleaned false 0 true true true = false ∧ cleaned true 0 false true true = false := by
  decide

/- The sidecar is mandatory even for a withheld release, where its
   contents attest the absence of publication. Extra files still fail. -/
def layout (required actual : Nat) (base pair : Bool) (foreign : Nat) : Bool :=
  base && pair && decide (required = actual ∧ foreign = 0)

def oldLayout (required actual : Nat) (base pair : Bool) (foreign : Nat) : Bool :=
  base && !pair && decide (required = actual ∧ foreign = 0)

theorem old_reader_fails (n : Nat) :
    oldLayout n n true true 0 = false ∧ layout n n true true 0 = true := by
  simp [oldLayout, layout]

theorem extension (n m : Nat) (b : Bool) (other : Nat) :
    layout n m b true other = oldLayout n m b false other := by
  simp [oldLayout, layout]

theorem exact_membership (n m : Nat) (b p : Bool) (other : Nat) :
    layout n m b p other = true ↔
      b = true ∧ p = true ∧ n = m ∧ other = 0 := by
  simp [layout, and_assoc]

theorem outside_forbidden (n m : Nat) (b p : Bool) (other : Nat) :
    layout n m b p (other+1) = false ∧ layout n m b false other = false := by
  simp [layout]

end Obligation.Observation
