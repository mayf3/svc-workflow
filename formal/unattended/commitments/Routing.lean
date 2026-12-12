import Cohort
import Worker

/-!
A distinction the counters cannot represent. A clock signal is a possible
reason to inspect. A pending case and an original execution are different
obligations. This is a research model, not a scheduler or an execution grant.
-/
set_option autoImplicit false
namespace Routing
open Duty Cohort

structure Input where
  due : Bool
  prereq : Bool
  activeCase : Bool
  approvedPolicy : Bool
  agentIsOwner : Bool
  independentRemedy : Bool
  deriving DecidableEq, Repr

def original (s : Input) := s.due && s.prereq && !s.activeCase
def intake (s : Input) := s.activeCase && s.approvedPolicy
def progressRoute (s : Input) := original s || intake s || (s.activeCase && s.independentRemedy)

theorem blocked (s : Input) (opened : s.activeCase = true) :
    original s = false := by simp [original,opened]

theorem owner_cannot_create_route (s : Input) (name : Bool) :
    progressRoute {s with agentIsOwner := name} = progressRoute s := rfl

theorem timer_signal_indistinguishable (guess : Bool → Bool) :
    ¬ ∀ s : Input, guess s.due = original s := by
  intro h
  have a := h ⟨true,true,true,false,true,false⟩
  have b := h ⟨true,true,false,false,true,false⟩
  have wrong := a.symm.trans b
  contradiction

theorem remedy_is_load_bearing (agent : Bool) :
    let x : Input := ⟨true,true,true,false,agent,false⟩
    x.due = true ∧ progressRoute x = false ∧
      progressRoute {x with independentRemedy := true} = true := by
  exact ⟨rfl,rfl,rfl⟩

inductive Effect where
  | unknown | absent | happened
  deriving DecidableEq, Repr

inductive Responsibility where
  | reconcile | originalOnly | retrieve | settle
  deriving DecidableEq, Repr

def decision (originalSatisfied : Bool) : Effect → Responsibility
  | .unknown => .reconcile
  | .absent => .originalOnly
  | .happened => if originalSatisfied then .settle else .retrieve

theorem terminal_is_not_effect (satisfied : Bool) :
    decision satisfied .unknown = .reconcile ∧
    decision satisfied .unknown ≠ .originalOnly ∧ decision satisfied .unknown ≠ .settle :=
  ⟨rfl,by decide +revert,by decide +revert⟩

/-- A shadow record and an owner wake are not authoritative receipts. -/
inductive Signal where
  | inspect | shadow | notify | refused | takeover
  deriving DecidableEq, Repr

structure State where
  ledger : Ledger
  inspections : Nat
  signals : Nat
  epochs : Nat

def observe (x : State) : Signal → State
  | .inspect | .shadow => {x with inspections := x.inspections+1}
  | .notify | .refused => {x with signals := x.signals+1}
  | .takeover => {x with epochs := x.epochs+1}

theorem no_receipt (x : State) (a : Signal) : (observe x a).ledger = x.ledger := by
  cases a <;> rfl

theorem unchanged_after_arbitrary_signals (x : State) (xs : List Signal) (ss : List Scope) :
    debt (xs.foldl observe x).ledger ss = debt x.ledger ss := by
  induction xs generalizing x with
  | nil => rfl
  | cons a l ih =>
    rw [List.foldl_cons,ih,no_receipt]

/-- Any sequence consisting solely of these signals is consistent with
permanent business debt. This is not a prediction of the next user action. -/
theorem quiet_run (x : Nat → State) (ss : List Scope) (actions : Nat → Signal)
    (only : ∀ i, x (i+1) = observe (x i) (actions i)) (nonzero : 0 < debt (x 0).ledger ss) :
    ∀ n, ¬ AllAt ss (fun i => (x i).ledger) n := by
  have same : ∀ n, (x n).ledger = (x 0).ledger := by
    intro n
    induction n with
    | zero => rfl
    | succ i ih => rw [only,no_receipt,ih]
  intro n doneAll
  have empty : debt (x n).ledger ss = 0 := (zero_iff _ _).mpr doneAll
  rw [same] at empty
  omega

end Routing
