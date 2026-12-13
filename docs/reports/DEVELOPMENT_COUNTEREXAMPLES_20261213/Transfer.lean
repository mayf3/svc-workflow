import Replanning

/- A task's concrete state may contain arbitrary identifiers, text, evidence,
   programs or consumer data. Only a structure-preserving observation can
   justify reusing a bounded policy. All legal outcomes must be represented.
   The order of successor states is immaterial. Alternative order matters for
   deterministic tie breaking. The original receipts remain local to each
   concrete task, even when two observations lead to the same action. -/
set_option autoImplicit false
namespace Transfer
open Strategy Replanning

variable {C S A : Type} (c : Game C A) (g : Game S A) (view : C → S)

structure Projects : Prop where
  finish : ∀ x, c.done x = g.done (view x)
  actions : ∀ x, c.choices x = g.choices (view x)
  outcomes : ∀ x a t, t ∈ g.after (view x) a ↔ ∃ y ∈ c.after x a, view y = t

theorem nonempty (ok : Projects c g view) (x : C) (a : A) :
    c.after x a ≠ [] ↔ g.after (view x) a ≠ [] := by
  have witness {α : Type} (z : List α) : z ≠ [] ↔ ∃ u, u ∈ z := by
    cases z with
    | nil => simp
    | cons u us => exact ⟨fun _ => ⟨u,by simp⟩,fun _ => by simp⟩
  rw [witness,witness]
  constructor
  · rintro ⟨y,h⟩
    exact ⟨view y,(ok.outcomes x a _).mpr ⟨y,h,rfl⟩⟩
  · rintro ⟨t,h⟩
    obtain ⟨y,hy,_⟩ := (ok.outcomes x a t).mp h
    exact ⟨y,hy⟩

theorem preservesGood (ok : Projects c g view) (p : C → Bool) (q : S → Bool)
    (corr : ∀ y, p y = q (view y)) (x : C) :
    good c p x = good g q (view x) := by
  funext a
  apply Bool.eq_iff_iff.mpr
  rw [good_iff,good_iff,nonempty c g view ok]
  constructor
  · rintro ⟨ha,h⟩
    refine ⟨ha,?_⟩
    intro t ht
    obtain ⟨y,hy,rfl⟩ := (ok.outcomes x a t).mp ht
    exact (corr y).symm.trans (h y hy)
  · rintro ⟨ha,h⟩
    exact ⟨ha,fun y hy => (corr y).trans (h _ ((ok.outcomes x a _).mpr ⟨y,hy,rfl⟩))⟩

theorem sameSolution (ok : Projects c g view) (n : Nat) (x : C) :
    solve c n x = solve g n (view x) := by
  induction n generalizing x with
  | zero => exact ok.finish x
  | succ n ih =>
    rw [solve,solve,ok.finish,ok.actions,preservesGood c g view ok _ _ ih x]

theorem sameWin (ok : Projects c g view) (n : Nat) (x : C) :
    win c n x ↔ win g n (view x) := by
  rw [← solve_iff,← solve_iff,sameSolution c g view ok]

theorem sameChoice (ok : Projects c g view) (n : Nat) (x : C) :
    choose c n x = choose g n (view x) := by
  cases n with
  | zero => rfl
  | succ n =>
    rw [choose,choose,ok.finish,ok.actions,
        preservesGood c g view ok _ _ (sameSolution c g view ok n) x]

theorem sameDepth (ok : Projects c g view) (n : Nat) (x : C) :
    depth c x n = depth g (view x) n := by
  induction n with
  | zero => rfl
  | succ n ih => rw [depth,depth,sameSolution c g view ok,ih]

theorem sameReplan (ok : Projects c g view) (cap n : Nat) (x : C) :
    replan c cap n x = replan g cap n (view x) := by
  simp only [replan,sameDepth c g view ok,sameChoice c g view ok]

theorem commonPolicy (ok : Projects c g view) (cap n : Nat) (x : C)
    (room : n ≤ cap) (solvable : win g n (view x)) :
    follows c (fun k y => replan g cap k (view y)) n x := by
  have e : (fun k y => replan g cap k (view y)) = replan c cap :=
    funext fun k => funext fun y => (sameReplan c g view ok cap k y).symm
  rw [e]
  exact stationary c cap n x room ((sameWin c g view ok n x).mpr solvable)

theorem acrossTasks {D : Type} (d : Game D A) (other : D → S)
    (left : Projects c g view) (right : Projects d g other)
    (x : C) (y : D) (same : view x = other y) (cap n : Nat) :
    replan c cap n x = replan d cap n y ∧ (win c n x ↔ win d n y) := by
  rw [sameReplan c g view left,sameReplan d g other right,
      sameWin c g view left,sameWin d g other right,same]
  exact ⟨rfl,Iff.rfl⟩

/-- Even the concrete label can change at every edge. No decidable equality,
    interpretation or finite enumeration of labels is assumed. -/
def decorate {Tag : Type} (next : Tag → S → A → S → Tag) : Game (S × Tag) A where
  done x := g.done x.1
  choices x := g.choices x.1
  after x a := (g.after x.1 a).map fun s => (s,next x.2 x.1 a s)

theorem arbitraryLabels {Tag : Type} (next : Tag → S → A → S → Tag) :
    Projects (decorate g next) g Prod.fst := by
  refine ⟨fun _ => rfl, fun _ => rfl, ?_⟩
  intro x a t
  constructor
  · intro h
    exact ⟨_, List.mem_map.mpr ⟨t,h,rfl⟩, rfl⟩
  · rintro ⟨y,h,rfl⟩
    obtain ⟨s,hs,rfl⟩ := List.mem_map.mp h
    exact hs

theorem ignoresLabels {Tag : Type} (next : Tag → S → A → S → Tag)
    (s : S) (x y : Tag) (cap n : Nat) :
    replan (decorate g next) cap n (s,x) = replan (decorate g next) cap n (s,y) := by
  rw [sameReplan _ g _ (arbitraryLabels g next),sameReplan _ g _ (arbitraryLabels g next)]

end Transfer
