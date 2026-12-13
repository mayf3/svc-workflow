import Ranking

/- One physical service slot. This product is valid only when one service
   does not invalidate any other actor's evidence, budget or authority.
   Shared dependencies must instead be represented in the joint state. -/
set_option autoImplicit false
namespace Batch
open Strategy Ranking

variable {S T A B : Type} (g : Game S A) (h : Game T B)

def combine : Game (S × T) (Sum A B) where
  done x := g.done x.1 && h.done x.2
  choices x := (g.choices x.1).map Sum.inl ++ (h.choices x.2).map Sum.inr
  after x a := match a with
  | .inl left => (g.after x.1 left).map fun s => (s,x.2)
  | .inr right => (h.after x.2 right).map fun t => (x.1,t)

variable (f : S → Nat) (k : T → Nat)
def sumCost (x : S × T) := f x.1 + k x.2

theorem leftValid (s : S) (t : T) (a : A) :
    valid (combine g h) (s,t) (.inl a) ↔ valid g s a := by
  simp [valid,combine]

theorem rightValid (s : S) (t : T) (b : B) :
    valid (combine g h) (s,t) (.inr b) ↔ valid h t b := by
  simp [valid,combine]

theorem progress (one : decreases g f) (two : decreases h k) :
    decreases (combine g h) (sumCost f k) := by
  rintro ⟨s,t⟩ openPair
  cases e : g.done s with
  | false =>
    obtain ⟨a,v,p⟩ := one s e
    refine ⟨.inl a,(leftValid _ _ _ _ _).mpr v,?_⟩
    intro x member
    obtain ⟨u,hu,rfl⟩ := List.mem_map.mp member
    exact Nat.add_lt_add_right (p u hu) _
  | true =>
    have pending : h.done t = false := by simpa [combine,e] using openPair
    obtain ⟨a,v,p⟩ := two t pending
    refine ⟨.inr a,(rightValid _ _ _ _ _).mpr v,?_⟩
    intro x member
    obtain ⟨u,hu,rfl⟩ := List.mem_map.mp member
    exact Nat.add_lt_add_left (p u hu) _

theorem worst (one : slow g f) (two : slow h k) :
    slow (combine g h) (sumCost f k) := by
  constructor
  · rintro ⟨s,t⟩ final
    have hx : g.done s = true ∧ h.done t = true := by simpa [combine] using final
    simp [sumCost,one.1 _ hx.1,two.1 _ hx.2]
  rintro ⟨s,t⟩ a v
  cases a with
  | inl left =>
    obtain ⟨u,hu,cost⟩ := one.2 s left ((leftValid _ _ _ _ _).mp v)
    refine ⟨(u,t),List.mem_map.mpr ⟨u,hu,rfl⟩,?_⟩
    simp only [sumCost]
    omega
  | inr right =>
    obtain ⟨u,hu,cost⟩ := two.2 t right ((rightValid _ _ _ _ _).mp v)
    refine ⟨(s,u),List.mem_map.mpr ⟨u,hu,rfl⟩,?_⟩
    simp only [sumCost]
    omega

theorem combinedBound (one : decreases g f) (two : decreases h k)
    (lo : slow g f) (lo' : slow h k) (n : Nat) (s : S) (t : T) :
    (∃ p, follows (combine g h) p n (s,t)) ↔ f s + k t ≤ n :=
  exactBudget _ _ (progress _ _ _ _ one two) (worst _ _ _ _ lo lo') n (s,t)

/-- One unserved component suffices to refute a universal delivery claim. -/
theorem persists {bad : S → Prop} (closed : trap g bad) :
    trap (combine g h) (fun x => bad x.1) := by
  rintro ⟨s,t⟩ b
  obtain ⟨hold,fails⟩ := closed s b
  refine ⟨by simp [combine,hold],?_⟩
  intro a v
  cases a with
  | inl l =>
    obtain ⟨u,hu,bu⟩ := fails l ((leftValid _ _ _ _ _).mp v)
    exact ⟨(u,t),List.mem_map.mpr ⟨u,hu,rfl⟩,bu⟩
  | inr r =>
    obtain ⟨u,hu⟩ := List.exists_mem_of_ne_nil _ ((rightValid _ _ _ _ _).mp v).2
    exact ⟨(s,u),List.mem_map.mpr ⟨u,hu,rfl⟩,b⟩

/-- A single shared grant may be spendable on either job, but only once. -/
def shared (goal : Option Bool → Bool) : Game (Option Bool) Bool where
  done := goal
  choices s := if s.isSome then [] else [false,true]
  after _ k := [some k]

theorem sharedCounterexample :
    (∀ b, win (shared (fun s => decide (s = some b))) 1 none) ∧
    ∀ n, ¬ win (shared (fun s => decide (s = some true ∧ s = some false))) n none := by
  constructor
  · intro b
    rw [win]
    right
    refine ⟨b,?_,?_⟩
    · cases b <;> simp [shared,valid]
    · intro t ht
      simp [shared] at ht
      simp [ht,win,shared]
  intro n
  have bad : trap (shared (fun s => decide (s = some true ∧ s = some false))) (fun _ => True) := by
    intro s _
    refine ⟨?_,fun a _ => ⟨some a,by simp [shared],trivial⟩⟩
    cases s <;> simp [shared]
  exact excluded _ bad n none trivial

end Batch
