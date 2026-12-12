import Route
import Cohort

/-!
Edges point to necessary dependencies. Every edge of the source manifest must
be supplied. Sources must report invalid, revoked or conflicting evidence as
false. Absence, a cyclic justification or insufficient depth yields no credit.
-/
set_option autoImplicit false
namespace Provenance
open Route Duty

def supported (g : Graph) (current : Nat → Bool) : Nat → Nat → Bool
  | 0, _ => false
  | fuel+1, i =>
      current i && g.all fun e => if e.1 = i then supported g current fuel e.2 else true

theorem valid_source {g : Graph} {current : Nat → Bool} {f i : Nat}
    (ok : supported g current f i = true) : current i = true ∧ 0 < f := by
  cases f with
  | zero => simp [supported] at ok
  | succ n => exact ⟨(Bool.and_eq_true _ _ |>.mp ok).1,Nat.zero_lt_succ _⟩

theorem downstream {g : Graph} {current : Nat → Bool} {i j f n : Nat}
    (walk : Walk g i j n) (ok : supported g current f i = true) :
    n < f ∧ supported g current (f-n) j = true := by
  induction walk generalizing f with
  | stay => exact ⟨(valid_source ok).2,ok⟩
  | @take a b c len edge _ ih =>
    cases f with
    | zero => simp [supported] at ok
    | succ fuel =>
      have every := (Bool.and_eq_true _ _ |>.mp ok).2
      have base : supported g current fuel b = true := by
        simpa using List.all_eq_true.mp every (a,b) edge
      obtain ⟨bound,remaining⟩ := ih base
      exact ⟨by omega,by simpa using remaining⟩

theorem revoked_ancestor {g : Graph} {current : Nat → Bool} {i j n : Nat}
    (walk : Walk g i j n) (revoked : current j = false) (f : Nat) :
    supported g current f i = false := by
  cases h : supported g current f i with
  | false => rfl
  | true =>
    have bad := (valid_source (downstream walk h).2).1
    rw [revoked] at bad
    contradiction

theorem circular_proof_rejected {g : Graph} {i n : Nat} (cycle : Walk g i i (n+1))
    (current : Nat → Bool) (f : Nat) : supported g current f i = false := by
  induction f using Nat.strongRecOn with
  | ind f ih =>
    cases h : supported g current f i with
    | false => rfl
    | true =>
      obtain ⟨bound,next⟩ := downstream cycle h
      have prior := ih (f - (n+1)) (by omega)
      rw [prior] at next
      contradiction

def checked (g : Graph) (current : Nat → Bool) (f : Nat) (s : Scope) (u : Support) : Support :=
  {u with complete := u.complete && supported g current f s.operation}

theorem dependency_lost {g : Graph} {current : Nat → Bool} {j n : Nat}
    (s : Scope) (u : Support) (walk : Walk g s.operation j n) (revoked : current j = false)
    (f now : Nat) (gnt : Mandate) (fenced : Bool) :
    let v := checked g current f s u
    observed s v = none ∧ retry s now gnt v fenced = false := by
  simp [checked,revoked_ancestor walk revoked f,retry,observed,stable]

theorem certificate_depends_on_sources {g : Graph} {current : Nat → Bool} {j n : Nat}
    (s : Scope) (u : Support) (walk : Walk g s.operation j n)
    (f : Nat) (observedYes : observed s (checked g current f s u) = some true) :
    current j = true := by
  have complete := ((observation_iff _ _ _).mp observedYes).2.1
  have accepted : supported g current f s.operation = true :=
    (Bool.and_eq_true _ _ |>.mp complete).2
  exact (valid_source (downstream walk accepted).2).1

/-- A truncated dependency manifest is a concrete limit of the checker. -/
theorem missing_dependency_can_fool :
    let source := fun i : Nat => decide (i ≠ 2)
    supported [(0,1)] source 3 0 = true ∧ supported [(0,1),(1,2)] source 3 0 = false := by
  decide

end Provenance
