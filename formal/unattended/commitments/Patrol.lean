import Routing

/-!
Two instructions can be correct locally for different purposes and still
induce a global loop. The proposed check is before dispatch; the existing
service transaction must still validate the latest state at commit.
-/
set_option autoImplicit false
namespace Patrol
open Routing

inductive Source where
  | dispatcher | repair
  deriving DecidableEq, Repr

/-- Restricted to a due, otherwise-ready visit and an unchanged open case. -/
def attempt (s : Input) (actor : Source) :=
  match actor with
  | .dispatcher => s.due
  | .repair => s.due && !s.activeCase

def count (s : Input) : List Source → Nat
  | [] => 0
  | a::rest => (if attempt s a then 1 else 0) + count s rest

def alternating : Nat → List Source
  | 0 => []
  | n+1 => .repair :: .dispatcher :: alternating n

theorem disagreement (s : Input) (due : s.due = true) (blocked : s.activeCase = true) :
    attempt s .dispatcher = true ∧ attempt s .repair = false := by
  simp [attempt,due,blocked]

theorem local_quiet_is_insufficient (s : Input) (due : s.due = true)
    (blocked : s.activeCase = true) (n : Nat) : count s (alternating n) = n := by
  induction n with
  | zero => rfl
  | succ n ih => simp [alternating,count,attempt,due,blocked,ih,Nat.add_comm]

structure View where
  binding : Duty.Scope
  nodeVisit : Nat
  version : Nat
  signals : Input
  deriving DecidableEq

def issue (expected live : View) (actor : Source) :=
  decide (expected = live) && attempt live.signals actor && original live.signals

theorem blocked_all_sources (expected live : View) (a : Source)
    (opened : live.signals.activeCase = true) : issue expected live a = false := by
  simp [issue,Routing.blocked _ opened]

theorem stale_view (expected live : View) (a : Source) (stale : expected ≠ live) :
    issue expected live a = false := by simp [issue,stale]

theorem ready_all_sources (fresh : View) (a : Source) (eligible : original fresh.signals = true) :
    issue fresh fresh a = true := by
  have h := eligible
  simp [original] at h
  cases a <;> simp [issue,attempt,eligible,h]

theorem changed_condition_resumes (before after : View)
    (changed : before.version ≠ after.version) (ready : original after.signals = true)
    (a : Source) :
    issue before after a = false ∧ issue after after a = true := by
  exact ⟨stale_view _ _ a (fun h => changed (congrArg View.version h)),ready_all_sources _ a ready⟩

/-- Durable API receipt, successful transition and verified original delivery
are three distinct statements. Here "matching" includes the operation id and
a persisted visit transition read back independently of the command. -/
structure Receipt where
  completed : Bool
  status : Nat
  matching : Bool
  deriving DecidableEq

def advanced (r : Receipt) :=
  r.completed && decide (200 ≤ r.status ∧ r.status < 300) && r.matching

theorem conflict_is_no_progress (r : Receipt) (code : r.status = 409) :
    advanced r = false := by simp [advanced,code]

theorem receipt_alone_insufficient (judge : Bool → Bool) :
    ¬ ∀ r : Receipt, judge r.completed = advanced r := by
  intro h
  have bad := (h ⟨true,200,true⟩).symm.trans (h ⟨true,409,false⟩)
  contradiction

theorem missing_link_unverified (completed : Bool) (status : Nat) :
    advanced ⟨completed,status,false⟩ = false := by simp [advanced]

end Patrol
