import Duty
import Drain

/-!
Use a fixed authority-enumerated list of original obligations. A missing row
counts as debt. Row-level success and independent business acceptance have
different types. A successful operation receipt alone is insufficient.
-/
set_option autoImplicit false
namespace Cohort

open Duty

structure Material where
  decoded : Bool
  boundPath : Bool
  boundHash : Bool
  verifiedBytes : Bool
  deriving DecidableEq, Repr

def intact (m : Material) :=
  m.decoded && m.boundPath && m.boundHash && m.verifiedBytes

theorem intact_iff (m : Material) :
    intact m = true ↔ m.decoded = true ∧ m.boundPath = true ∧
    m.boundHash = true ∧ m.verifiedBytes = true := by simp [intact,and_assoc]

/-- A clean byte round trip does not establish permission or receipt. -/
def delivered (m : Material) (readerAuthorized : Bool) (s : Scope) (receipt : Support) :=
  intact m && readerAuthorized && decide (observed s receipt = some true)

theorem delivery_requires_reader (m : Material) (s : Scope) (u : Support)
    (canRead : Bool) (ok : delivered m canRead s u = true) :
    intact m = true ∧ canRead = true ∧ observed s u = some true := by
  simpa [delivered,and_assoc] using ok

theorem self_consistent_insufficient (validate : Bool → Bool) :
    ¬ ∀ bound : Bool, validate true = intact ⟨true,true,bound,true⟩ := by
  intro h
  have bad := (h true).symm.trans (h false)
  contradiction

structure Record where
  outcome : Support
  authorityAtExecution : Bool
  independentAcceptance : Bool
  accountingComplete : Bool
  remaining : Nat
  deriving DecidableEq

def accepted (s : Scope) (r : Record) :=
  decide (observed s r.outcome = some true) && r.authorityAtExecution &&
    r.independentAcceptance && r.accountingComplete

theorem accepted_iff (s : Scope) (r : Record) :
    accepted s r = true ↔ observed s r.outcome = some true ∧
      r.authorityAtExecution = true ∧ r.independentAcceptance = true ∧
      r.accountingComplete = true := by simp [accepted,and_assoc]

abbrev Ledger := Scope → Option Record

def done (s : Scope) (index : Ledger) := (index s).any (accepted s)
def unitDebt (s : Scope) (index : Ledger) :=
  if done s index then 0 else ((index s).map Record.remaining).getD 0 + 1

def debt (index : Ledger) : List Scope → Nat
  | [] => 0
  | s::ss => unitDebt s index + debt index ss

theorem unit_zero (s : Scope) (index : Ledger) :
    unitDebt s index = 0 ↔ done s index = true := by
  unfold unitDebt
  split <;> simp_all

theorem zero_iff (index : Ledger) (roots : List Scope) :
    debt index roots = 0 ↔ ∀ s ∈ roots, done s index = true := by
  induction roots with
  | nil => simp [debt]
  | cons s ss ih => simp [debt,unit_zero,ih]

theorem missing_is_debt {index : Ledger} {s : Scope} {roots : List Scope}
    (registered : s ∈ roots) (missing : index s = none) : 0 < debt index roots := by
  have h : debt index roots ≠ 0 := by
    intro hz
    have doneS := (zero_iff index roots).mp hz s registered
    simp [done,missing] at doneS
  omega

theorem wrong_scope_is_debt {index : Ledger} {s : Scope} {r : Record}
    (slot : index s = some r) (mismatch : s ≠ r.outcome.bound) :
    done s index = false := by
  simp [done,slot,accepted,observed,stable,mismatch]

theorem retraction_reopens {index : Ledger} {s : Scope} {r : Record}
    (slot : index s = some r) (withdrawn : r.outcome.revoked = true) :
    0 < unitDebt s index := by
  simp [unitDebt,done,slot,accepted,observed,stable,withdrawn]

theorem goal_receipt {index : Ledger} {s : Scope} {roots : List Scope}
    (clear : debt index roots = 0) (registered : s ∈ roots) :
    ∃ r, index s = some r ∧ r.outcome.bound = s ∧
      r.outcome.evidence.key = s.operation ∧ r.outcome.evidence.trusted = true ∧
      r.outcome.evidence.applied = true ∧ r.authorityAtExecution = true ∧
      r.independentAcceptance = true ∧ r.accountingComplete = true := by
  have ok := (zero_iff _ _).mp clear s registered
  cases h : index s with
  | none => simp [done,h] at ok
  | some r =>
    have valid : accepted s r = true := by simpa [done,h] using ok
    obtain ⟨o,a,b,c⟩ := (accepted_iff s r).mp valid
    obtain ⟨key,_,_,_,trust,op,yes⟩ := (observation_iff _ _ _).mp o
    exact ⟨r,rfl,key.symm,op,trust,yes,a,b,c⟩

/-- A new user question, wake or a disappearance from an action list does
not change this predicate unless the original ledger and evidence change. -/
def AllAt (ss : List Scope) (x : Nat → Ledger) (t : Nat) :=
  ∀ s ∈ ss, done s (x t) = true

def series (ss : List Scope) (x : Nat → Ledger) : Drain.Series := fun t => debt (x t) ss

theorem first_clearance (ss : List Scope) (x : Nat → Ledger) (a s : Drain.Series)
    (law : Drain.Law (series ss x) a s) (n : Nat) :
    (∃ t, t ≤ n ∧ AllAt ss x t) ↔
    ∃ t, t ≤ n ∧ debt (x 0) ss + Drain.total a t ≤ Drain.total s t := by
  simpa [Drain.EmptyBy,AllAt,series,zero_iff] using Drain.empty_iff law n

theorem cannot_clear_blocked (ss : List Scope) (x : Nat → Ledger) (k : Scope)
    (registered : k ∈ ss) (blocked : ∀ t, done k (x t) = false) :
    ∀ t, ¬ AllAt ss x t := by
  intro t clear
  have bad := clear k registered
  rw [blocked t] at bad
  contradiction

theorem reopen_after_clear (ss : List Scope) (x : Nat → Ledger) (a s : Drain.Series)
    (law : Drain.Law (series ss x) a s) {t : Nat}
    (clear : AllAt ss x t) (reopened : ¬ AllAt ss x (t+1)) :
    s t < a t := by
  have before : series ss x t = 0 := (zero_iff _ _).mpr clear
  have after : series ss x (t+1) ≠ 0 := fun h => reopened ((zero_iff _ _).mp h)
  have step := law t
  omega

end Cohort
