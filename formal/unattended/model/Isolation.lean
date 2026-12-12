import Progress

/- Project one admitted root out of a bounded round-robin run.
   The unit of time is a COMMITTED quantum, including the persisted wheel
   position. Other roots can be blocked forever. A quantum for them must
   still return control. Nothing here bounds a hung call or a wall clock. -/
set_option autoImplicit false
namespace Unattended.Isolation
open Unattended.Search

structure Slot where
  work : Queue
  wait : Nat
  deriving DecidableEq

def rotate (others : Nat) (check : Check) (hint : Advice) (s : Slot) : Slot :=
  if s.wait = 0 then ⟨tick check hint s.work, others⟩
  else ⟨s.work, s.wait - 1⟩

def Wheel (others : Nat) (check : Check) (s : Nat → Slot) : Prop :=
  (s 0).wait ≤ others ∧ ∀ t, ∃ h, s (t+1) = rotate others check h (s t)

variable {others : Nat} {check : Check} {s : Nat → Slot}

theorem below_capacity (run : Wheel others check s) (t : Nat) : (s t).wait ≤ others := by
  induction t with
  | zero => exact run.1
  | succ t ih =>
    obtain ⟨h, step⟩ := run.2 t
    rw [step, rotate]
    split
    · exact Nat.le_refl _
    · exact Nat.le_trans (Nat.sub_le _ _) ih

theorem no_reset (run : Wheel others check s) :
    Persists check (fun t => (s t).work) := by
  intro t
  obtain ⟨h, step⟩ := run.2 t
  dsimp only
  rw [step, rotate]
  split
  · exact Or.inr ⟨h, rfl⟩
  · exact Or.inl rfl

theorem due (run : Wheel others check s) (t w : Nat) (count : (s t).wait = w) :
    (s (t+w)).wait = 0 := by
  induction w generalizing t with
  | zero => exact count
  | succ w ih =>
    obtain ⟨h, step⟩ := run.2 t
    have next : (s (t+1)).wait = w := by
      simp [step, rotate, count]
    rw [show t + w.succ = t+1+w by omega]
    exact ih _ next

theorem one_share (run : Wheel others check s) :
    Scheduled check (fun t => (s t).work) (others + 1) := by
  intro t _
  have bound := below_capacity run t
  have turn := due run t _ rfl
  obtain ⟨h, step⟩ := run.2 (t + (s t).wait)
  exact ⟨t + (s t).wait, by omega, by omega, h, by simp [step, rotate, turn]⟩

/-- No coverage, progress, login or termination assumption for OTHER roots. -/
theorem local_deadline (run : Wheel others check s) (solvable : Covered check (s 0).work) :
    ∃ t, t ≤ rank (s 0).work * (others + 1) ∧ (s t).work = [] := by
  exact finishes solvable (no_reset run) _ (one_share run) _ (Nat.le_refl _)

/-- Assigning every retry to the first blocked root or restarting the
    wheel on every arrival leaves the healthy root unvisited indefinitely. -/
def starved : Nat → Slot := fun _ => ⟨queue, 1⟩

theorem wakeups_insufficient :
    (∀ t, (starved t).work ≠ []) ∧
    Persists second (fun t => (starved t).work) ∧
    ¬ Wheel 1 second starved := by
  refine ⟨fun _ => by simp [starved, queue], fun _ => Or.inl rfl, ?_⟩
  intro valid
  have h := due valid 0 1 rfl
  exact Nat.one_ne_zero h

end Unattended.Isolation

#print axioms Unattended.Isolation.below_capacity
#print axioms Unattended.Isolation.no_reset
#print axioms Unattended.Isolation.due
#print axioms Unattended.Isolation.one_share
#print axioms Unattended.Isolation.local_deadline
#print axioms Unattended.Isolation.wakeups_insufficient
