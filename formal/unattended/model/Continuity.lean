import QuestionRevision
import TechnicalCustody
import Attention

set_option autoImplicit false
namespace Unattended.Custody

structure Key where
  caseId : Nat
  revision : Nat
  deriving DecidableEq, Repr

structure Receipt where
  key : Key
  request : Nat
  actor : Nat
  ref : Nat
  deriving DecidableEq, Repr

inductive Cell
  | pending | waiting (r : Receipt) | accepted (r : Receipt)
  deriving DecidableEq, Repr

inductive Action
  | registerWait (r : Receipt)
  | accept (r : Receipt)
  | lostAck | restart | rollback | legacyWrite
  deriving DecidableEq, Repr

/-- A fixed revision; a revised offer gets its own cell. The boolean
    stands for an independent check of role, operation and evidence. -/
def step (current : Key) (proved : Bool) (cell : Cell) : Action → Cell
  | .registerWait r =>
      if r.key = current ∧ proved ∧ cell = .pending then .waiting r else cell
  | .accept r =>
      if r.key = current ∧ proved then
        match cell with
        | .pending => .accepted r
        | .waiting w => if w.request = r.request then cell else .accepted r
        | .accepted _ => cell
      else cell
  | _ => cell

theorem final_across_trace (k : Key) (r : Receipt) (trace : List (Bool × Action)) :
    trace.foldl (fun c x => step k x.1 c x.2) (.accepted r) = .accepted r := by
  induction trace with
  | nil => rfl
  | cons x xs ih =>
    have once : step k x.1 (.accepted r) x.2 = .accepted r := by
      cases x.2 <;> simp [step]
    simpa only [List.foldl_cons, once] using
      (show (xs.foldl (fun c y => step k y.1 c y.2) (.accepted r)) = _ from ih)

theorem unproved_no_transfer (k : Key) (c : Cell) (a : Action) :
    step k false c a = c := by cases a <;> simp [step]

theorem stale_no_transfer (k : Key) (c : Cell) (r : Receipt) (stale : r.key ≠ k) :
    step k true c (.accept r) = c ∧ step k true c (.registerWait r) = c := by
  simp [step, stale]

theorem same_request_cannot_change_meaning (k : Key) (w r : Receipt)
    (same : w.request = r.request) : step k true (.waiting w) (.accept r) = .waiting w := by
  simp [step, same]

theorem repair_after_wait (k : Key) (w r : Receipt) (active : r.key = k)
    (fresh : w.request ≠ r.request) :
    step k true (.waiting w) (.accept r) = .accepted r := by
  simp [step, active, fresh]

def oldWrite (s : Cell) : Action → Cell
  | .registerWait w => .waiting w
  | .accept r => .accepted r
  | _ => s

theorem old_wait_destroys_accepted (w r : Receipt) :
    oldWrite (.accepted r) (.registerWait w) ≠ .accepted r := by simp [oldWrite]

-- A final key, without the original receipt identity and payload, cannot
-- distinguish whether a delayed request repeats an actual acceptance.
theorem final_label_insufficient (policy : Bool → Nat) :
    ¬ (policy true = 1 ∧ policy true = 2) :=
  Agent.Information.indistinguishable (fun _ : Nat => true) (fun r x => x = r)
    1 2 rfl (by simp) policy

-- Compare lookup in a filtered collection with exact access to one key.
-- This is a fixed snapshot of a partial map. Pagination can defer an item;
-- freshness across two different snapshots is not implied.
def catalog (keys : List Nat) (atKey : Nat → Option Visibility) :=
  keys.filter fun k => (atKey k).any visible

def direct (atKey : Nat → Option Visibility) (k : Nat) : Bool :=
  match atKey k with
  | some v => visible v
  | none => false

theorem catalog_iff_direct (keys : List Nat) (atKey : Nat → Option Visibility)
    (k : Nat) (covers : atKey k ≠ none → k ∈ keys) :
    k ∈ catalog keys atKey ↔ direct atKey k = true := by
  cases h : atKey k with
  | none => simp [catalog, direct, h]
  | some v =>
    have member := covers (by simp [h])
    simp [catalog, direct, h, member]

theorem answered_is_not_actionable (keys : List Nat) (atKey : Nat → Option Visibility)
    (k : Nat) (v : Visibility) (found : atKey k = some v) (h : v.answered = true) :
    k ∉ catalog keys atKey ∧ direct atKey k = false := by
  simp [catalog, direct, found, visible, h]

theorem old_link_diverges :
    let v : Visibility := ⟨true,true,true,true,true,true,true⟩
    visible v = false ∧ v.designated = true := by decide

end Unattended.Custody
