import Evidence

/-!
Positive rules over facts within a stable window. A fact may itself be an
independent, checked receipt. Disjunction is multiple rules for the same fact.
Revocation or conflicting authority starts a new window. Missing information
must not be silently classed as a known impossibility.
-/
set_option autoImplicit false
namespace Frontier
open Duty Cohort

structure Rule where
  conclusion : Nat
  needs : List Nat
  deriving DecidableEq, Repr

abbrev Facts := Nat → Bool
abbrev Rules := List Rule

def layer (rs : Rules) (known : Facts) : Facts := fun g => known g ||
  rs.any fun r => decide (r.conclusion = g) && r.needs.all known

def stage (rs : Rules) (initial : Facts) : Nat → Facts
  | 0 => initial
  | t+1 => layer rs (stage rs initial t)

def Reach (rs : Rules) (initial : Facts) (g : Nat) :=
  ∃ n, stage rs initial n g = true

theorem step (rs : Rules) (f : Facts) (g : Nat) :
    layer rs f g = true ↔ f g = true ∨
      ∃ r ∈ rs, r.conclusion = g ∧ ∀ p ∈ r.needs, f p = true := by
  simp [layer,List.any_eq_true,List.all_eq_true]

theorem persists (rs : Rules) (f : Facts) (g i j : Nat)
    (ij : i ≤ j) (hi : stage rs f i g = true) : stage rs f j g = true := by
  induction ij with
  | refl => exact hi
  | step _ ih => exact (step ..).mpr (Or.inl ih)

theorem simultaneous (rs : Rules) (f : Facts) (gs : List Nat)
    (can : ∀ g ∈ gs, Reach rs f g) : ∃ n, ∀ g ∈ gs, stage rs f n g = true := by
  induction gs with
  | nil => exact ⟨0,by simp⟩
  | cons a gs ih =>
    obtain ⟨i,hit⟩ := can a (by simp)
    obtain ⟨j,hits⟩ := ih (fun g hg => can g (by simp [hg]))
    refine ⟨max i j,fun g hg => ?_⟩
    rcases List.mem_cons.mp hg with eq|tail
    · subst g
      exact persists _ _ _ _ _ (by omega) hit
    · exact persists _ _ _ _ _ (by omega) (hits g tail)

theorem rule_fires (rs : Rules) (f : Facts) (r : Rule)
    (member : r ∈ rs) (pre : ∀ p ∈ r.needs, Reach rs f p) :
    Reach rs f r.conclusion := by
  obtain ⟨n,common⟩ := simultaneous rs f r.needs pre
  exact ⟨n+1,(step ..).mpr (Or.inr ⟨r,member,rfl,common⟩)⟩

/-- A certificate of a missing external input or a cycle with no independent
entry. Every alternative producer needs at least one member of the cut. -/
def Cut (rs : Rules) (f : Facts) (k : Nat → Prop) :=
  (∀ g, k g → f g = false) ∧
  (∀ r ∈ rs, k r.conclusion → ∃ p ∈ r.needs, k p)

theorem cut_iff (rs : Rules) (f : Facts) (g : Nat) :
    ¬ Reach rs f g ↔ ∃ k, k g ∧ Cut rs f k := by
  constructor
  · intro no
    refine ⟨fun p => ¬ Reach rs f p,no,?_,?_⟩
    · intro p hp
      cases h : f p
      · rfl
      · exact (hp ⟨0,h⟩).elim
    · intro r mem bad
      apply Classical.byContradiction
      intro h
      exact bad (rule_fires rs f r mem fun p hp =>
        Classical.byContradiction fun nope => h ⟨p,hp,nope⟩)
  · rintro ⟨k,hg,hf,closed⟩ ⟨n,hit⟩
    induction n generalizing g with
    | zero =>
      change f g = true at hit
      rw [hf g hg] at hit
      contradiction
    | succ i ih =>
      rcases (step ..).mp hit with same|⟨rule,member,e,prereq⟩
      · exact ih g hg same
      · obtain ⟨p,hp,missing⟩ := closed rule member (e.symm ▸ hg)
        exact ih p missing (prereq p hp)

/-- Under incomplete authority, derive lower and upper conclusions separately. -/
theorem monotone (rs : Rules) (small big : Facts)
    (bounds : ∀ p, small p = true → big p = true) (g : Nat)
    (can : Reach rs small g) : Reach rs big g := by
  apply Classical.byContradiction
  intro no
  obtain ⟨k,hg,hb,closed⟩ := (cut_iff ..).mp no
  refine (cut_iff rs small g).mpr ⟨k,hg,?_,closed⟩ can
  intro p hp
  cases eq : small p
  · rfl
  · have := bounds p eq
    rw [hb p hp] at this
    contradiction

/-- A bounded response per enabled rule. This concerns *verified facts*,
not attempted calls. It does not require an operator to rank the tasks. -/
def Serves (rs : Rules) (x : Nat → Facts) (w : Nat) :=
  (∀ t g, x t g = true → x (t+w) g = true) ∧
    (∀ t r, r ∈ rs → (∀ p ∈ r.needs, x t p = true) →
      x (t+w) r.conclusion = true)

theorem timely (rs : Rules) (x : Nat → Facts) (w : Nat) (service : Serves rs x w)
    (n g : Nat) (path : stage rs (x 0) n g = true) : x (n*w) g = true := by
  induction n generalizing g with
  | zero => simpa [stage] using path
  | succ i ih =>
    rw [Nat.succ_mul]
    rcases (step ..).mp path with same|⟨rule,member,e,prereq⟩
    · exact service.1 _ g (ih g same)
    · rw [← e]
      exact service.2 _ _ member (fun p hp => ih p (prereq p hp))

theorem sufficient_window (rs : Rules) (x : Nat → Facts) (w n : Nat)
    (service : Serves rs x w) (roots : List Scope) (goal : Scope → Nat)
    (a : Nat → Scope → Evidence.Audit)
    (checked : ∀ t s, s ∈ roots → x t (goal s) = true → ∃ o, Evidence.valid (a t s) s o)
    (plan : ∀ s ∈ roots, stage rs (x 0) n (goal s) = true) :
    debt (Evidence.joined (a (n*w))) roots = 0 := by
  apply (Evidence.cohort_zero ..).mpr
  intro s hs
  exact checked _ _ hs (timely rs x w service n _ (plan s hs))

def circular : Rules := [⟨1,[2]⟩,⟨2,[1]⟩]
theorem two_agents_no_entry : ¬ Reach circular (fun _ => false) 1 := by
  refine (cut_iff ..).mpr ⟨fun p => p=1 ∨ p=2,Or.inl rfl,fun _ _ => rfl,?_⟩
  intro r hr _
  simp [circular] at hr
  rcases hr with rfl|rfl <;> simp

theorem independent_entry :
    stage (⟨2,[3]⟩ :: circular) (fun p => decide (p=3)) 2 1 = true := by decide

end Frontier
