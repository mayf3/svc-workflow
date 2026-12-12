import Continuity

/-! Historical publication, current designation and ownership of a verified
answer are different facts. Nonces and evidence sources are abstract. -/
set_option autoImplicit false
namespace Unattended.Readback

/-- Version one arose in the escalation transaction. For a successor only
its own publication record can witness its publisher. -/
def publisher (first revision : Nat) (record : Option Nat) : Option Nat :=
  if revision = 1 then some first else record

theorem missing_successor (first revision : Nat) (later : 1 < revision) :
    publisher first revision none = none := by
  simp [publisher, Nat.ne_of_gt later]

theorem original_preserved (first : Nat) :
    publisher first 1 none = some first := by rfl

/-- Identical current Owner and escalation record. One possible history
had no turnover, the other had an intervening Owner publish revision two. -/
theorem restored_owner_insufficient (decideFromLegacy : Nat → Nat → Nat → Bool) :
    ¬ (∀ first current second : Nat, decideFromLegacy first current 2 = decide (second = current)) := by
  intro h
  have a := h 1 1 1
  have b := h 1 1 2
  simp at a b
  simp [a] at b

structure Snapshot where
  designated : Nat
  active : Bool
  requestedBy : Nat
  answeredBy : Nat

/-- request key, question, digest and revision have already been matched.
The opaque payload can be the answer, or the linked resolution. -/
def read (actor : Nat) (s : Snapshot) (payload : Nat) : Option Nat :=
  if s.active ∧ actor = s.designated ∧ actor = s.requestedBy ∧ actor = s.answeredBy
  then some payload else none

theorem changed_recipient (s : Snapshot) (old next : Nat) (origin : s.requestedBy = old)
    (change : next ≠ old) (x y : Nat) :
    read next s x = none ∧ read next s x = read next s y := by
  simp [read, origin, change]

theorem read_iff (s : Snapshot) (actor x : Nat) :
    read actor s x = some x ↔
      s.active ∧ actor = s.designated ∧ actor = s.requestedBy ∧ actor = s.answeredBy := by
  unfold read
  split
  next h => exact ⟨fun _ => h, fun _ => rfl⟩
  next h =>
    constructor
    · intro bad
      cases bad
    · intro ok
      exact False.elim (h ok)

/-- Reading different instants could authorize an answer at neither instant. -/
theorem two_snapshots_fail :
    let a : Snapshot := ⟨1, true, 2, 2⟩
    let b : Snapshot := ⟨2, true, 1, 1⟩
    read 1 a 7 = none ∧ read 1 b 7 = none ∧
      read 1 { b with designated := a.designated } 7 = some 7 := by decide

/-- The same case may have an applicable prior decision or a revoked one. -/
theorem case_is_not_coverage (infer : Nat → Bool) :
    ¬ (∀ key : Nat, ∀ valid : Bool, infer key = valid) := by
  intro h
  have a := h 0 true
  have b := h 0 false
  simp [a] at b

open Custody in
theorem no_unproved_takeover (k : Key) (history : List Action) :
    history.foldl (fun c a => step k false c a) Cell.pending = Cell.pending := by
  induction history with
  | nil => rfl
  | cons a history ih =>
    rw [List.foldl_cons, unproved_no_transfer]
    exact ih

/-- Semantic equality is shared by multiple independently confirmed
requests. Exact replays bind the proof of this request, not the winner. -/
def replay (visible : Bool) (originalProof offeredProof : Nat) : Bool :=
  visible && decide (originalProof = offeredProof)

theorem replay_iff (allowed : Bool) (original offered : Nat) :
    replay allowed original offered = true ↔ allowed = true ∧ original = offered := by
  simp [replay]

theorem winner_identity_insufficient (policy : Nat → Nat → Bool) :
    ¬ (∀ winner request offered : Nat,
        policy winner offered = replay true request offered) := by
  intro h
  have a := h 1 2 2
  have b := h 1 1 2
  simp [replay] at a b
  simp [a] at b

end Unattended.Readback

#print axioms Unattended.Readback.missing_successor
#print axioms Unattended.Readback.original_preserved
#print axioms Unattended.Readback.restored_owner_insufficient
#print axioms Unattended.Readback.changed_recipient
#print axioms Unattended.Readback.read_iff
#print axioms Unattended.Readback.two_snapshots_fail
#print axioms Unattended.Readback.case_is_not_coverage
#print axioms Unattended.Readback.no_unproved_takeover
#print axioms Unattended.Readback.replay_iff
#print axioms Unattended.Readback.winner_identity_insufficient
