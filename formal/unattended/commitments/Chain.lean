import Frontier
import Routes

/-!
A per-goal, one-slot-per-round test schedule. Stage 0 represents the
presence of the complete preconditions, stage 1 the committed resolution,
and subsequent stages the actual visits on the designated success trail.
Not a service rate of any deployed worker.
-/
set_option autoImplicit false
namespace Chain
open Frontier

def links (length : Nat) : Rules :=
  (List.range length).map (fun i => ⟨i+1,[i]⟩)

def supplied (ready : Bool) : Facts := fun i => ready && decide (i = 0)

theorem finished (length : Nat) (ready : Bool) (n i : Nat) :
    stage (links length) (supplied ready) n i = true ↔
      ready = true ∧ i ≤ length ∧ i ≤ n := by
  induction n generalizing i with
  | zero =>
    simp [stage,supplied]
    omega
  | succ n ih =>
    rw [stage,Frontier.step]
    constructor
    · rintro (same|⟨r,mem,e,h⟩)
      · obtain ⟨ok,a,b⟩ := (ih i).mp same
        exact ⟨ok,a,by omega⟩
      · obtain ⟨p,hp,eq⟩ := List.mem_map.mp mem
        have bound := List.mem_range.mp hp
        subst r
        change p+1 = i at e
        obtain ⟨ok,_,prior⟩ := (ih p).mp (h p (by simp))
        exact ⟨ok,by omega,by omega⟩
    · rintro ⟨ok,size,time⟩
      cases i with
      | zero => exact Or.inl ((ih 0).mpr ⟨ok,by omega,by omega⟩)
      | succ p =>
        right
        refine ⟨⟨p+1,[p]⟩, List.mem_map.mpr ⟨p, List.mem_range.mpr (by omega),rfl⟩,rfl,?_⟩
        intro v hv
        have eq : v = p := List.mem_singleton.mp hv
        exact (ih v).mpr ⟨ok,by omega,by omega⟩

/-- Minimum, conditional on the independent entry being supplied. -/
theorem earliest (length : Nat) (ready : Bool) (n : Nat) :
    stage (links length) (supplied ready) n length = true ↔ ready = true ∧ length ≤ n := by
  simp [finished]

def costs := [Routes.repairR 1 + 1, Routes.reviewR 2 + 1,
  Routes.distributionR 1 + 1, Routes.distributionR 1 + 1]

theorem aggregate : costs.sum = 16 ∧ costs.max? = some 5 := by decide

def allReady (inputs : List Bool) (n : Nat) : Bool :=
  decide (inputs.length = costs.length) &&
    (inputs.zip costs).all fun pair => stage (links pair.2) (supplied pair.1) n pair.2

theorem fixed (a b c d : Bool) (n : Nat) :
    allReady [a,b,c,d] n = true ↔
    a = true ∧ b = true ∧ c = true ∧ d = true ∧ 5 ≤ n := by
  have h : costs = [3,5,4,4] := rfl
  simp [allReady,h,List.zip,List.zipWith,List.all_cons,earliest]
  constructor
  · rintro ⟨⟨a',_⟩,⟨b',lim⟩,⟨c',_⟩,d',_⟩
    exact ⟨a',b',c',d',lim⟩
  · rintro ⟨a',b',c',d',lim⟩
    exact ⟨⟨a',by omega⟩,⟨b',lim⟩,⟨c',by omega⟩,d',by omega⟩

/-- A positive control kept separate from the unproved preconditions. -/
theorem all_at_five :
    allReady [true,true,true,true] 5 = true ∧ allReady [true,true,true,true] 4 = false := by
  decide

end Chain
