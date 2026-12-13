import Strategy

/- Replanning with the initial horizon can silently make every waiting
   step look safe. In a fixed evidence game, minimize the winning depth
   before choosing. This does not replenish a grant, a fault allowance or
   any other resource. All must still be faithfully represented in s. -/
set_option autoImplicit false
namespace Replanning
open Strategy

variable {S A : Type} (g : Game S A)

def depth (s : S) : Nat → Nat
  | 0 => 0
  | n+1 => if solve g n s then depth s n else n+1

theorem keeps (cap : Nat) (s : S) :
    win g cap s → win g (depth g s cap) s := by
  induction cap with
  | zero => exact id
  | succ n ih =>
    intro h
    rw [depth]
    split
    · rename_i ok
      exact ih ((solve_iff g n s).mp ok)
    · exact h

theorem least (cap n : Nat) (s : S) (ok : win g n s) : depth g s cap ≤ n := by
  induction cap with
  | zero => exact Nat.zero_le _
  | succ k ih =>
    rw [depth]
    split
    · exact ih
    · rename_i failed
      by_cases h : k+1 ≤ n
      · exact h
      · exact (failed ((solve_iff g k s).mpr (monotone g s (by omega) ok))).elim

def replan (cap : Nat) : Policy S A := fun _ s => choose g (depth g s cap) s

/-- The policy ignores the caller's remaining depth. Recomputing with a
    fixed, adequate search ceiling still realizes the original guarantee. -/
theorem stationary (cap n : Nat) (s : S) (room : n ≤ cap) (h : win g n s) :
    follows g (replan g cap) n s := by
  induction n generalizing s with
  | zero => exact h
  | succ n ih =>
    rw [follows]
    by_cases done : g.done s = true
    · exact Or.inl done
    have w := keeps g cap s (monotone g s room h)
    have m := least g cap _ s h
    cases d : depth g s cap with
    | zero =>
      rw [d,win] at w
      exact (done w).elim
    | succ k =>
      rw [d] at m w
      have follow := synthesize g (k+1) s w
      rw [follows] at follow
      obtain ⟨a,e,v,post⟩ := follow.resolve_left done
      refine Or.inr ⟨a,by simpa [replan,d] using e,v,?_⟩
      intro t ht
      exact ih t (by omega) (monotone g t (by omega) (sound g _ k t (post t ht)))

/-- Action false waits, true finishes. A blind restart of the two-step
    plan chooses to wait no matter how often the supervisor wakes it. -/
def exampleGame : Game Bool Bool where
  done s := s
  choices _ := [false,true]
  after s a := [s || a]

def reset : Policy Bool Bool := fun _ s => choose exampleGame 2 s

theorem resettingStalls (n : Nat) : ¬ follows exampleGame reset n false := by
  induction n with
  | zero => simp [follows,exampleGame]
  | succ n ih =>
    rw [follows]
    rintro (h | ⟨a,e,_,post⟩)
    · contradiction
    · have same : some false = some a := e
      cases Option.some.inj same
      exact ih (post false (by decide))

theorem fixedLookahead :
    follows exampleGame (choose exampleGame) 2 false ∧
    choose exampleGame 2 false = some false ∧
    replan exampleGame 2 2 false = some true ∧
    follows exampleGame (replan exampleGame 2) 1 false := by
  have ok := (solve_iff exampleGame 1 false).mp (by decide)
  exact ⟨synthesize _ _ _ (monotoneStep _ _ _ ok),by decide,by decide,
    stationary _ _ _ _ (by decide) ok⟩

end Replanning
