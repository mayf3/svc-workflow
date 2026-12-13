import Replanning

/- Checkable negative witness, followed by a finite independent exercise.
   An empty successor list is unusable. A possible hang requires an
   explicit transition, e.g. back to the same observation. -/
set_option autoImplicit false
namespace FiniteStudy
open Strategy

variable {S A : Type} [DecidableEq S] (g : Game S A)

def closed (xs : List S) : Bool :=
  xs.all fun s => !g.done s && (g.choices s).all fun a =>
    (g.after s a).isEmpty || (g.after s a).any fun t => decide (t ∈ xs)

theorem closed_iff (xs : List S) : closed g xs = true ↔ trap g (fun t => t ∈ xs) := by
  simp only [closed, List.all_eq_true, Bool.and_eq_true, Bool.not_eq_true',
    Bool.or_eq_true, List.isEmpty_iff, List.any_eq_true, decide_eq_true_eq, trap, valid]
  constructor
  · intro check s mem
    refine ⟨(check s mem).1,?_⟩
    rintro a ⟨v,nonempty⟩
    exact ((check s mem).2 a v).resolve_left nonempty
  · intro t s mem
    refine ⟨(t s mem).1,?_⟩
    intro a v
    by_cases empty : g.after s a = []
    · exact Or.inl empty
    · exact Or.inr ((t s mem).2 a ⟨v,empty⟩)

theorem refute (xs : List S) (s : S) (mem : s ∈ xs) (c : closed g xs = true) :
    ¬ ∃ n f, follows g f n s :=
  (dichotomy _ _).mpr ⟨_,(closed_iff _ _).mp c,mem⟩

/-- Two pending observations, one terminal observation, two actions.
    Each of four state-action positions encodes a subset of outcomes. -/
def pending : List Nat := [0,1]

def model (code : Nat) : Game Nat Nat where
  done s := s == 2
  choices s := if s < 2 then [0,1] else []
  after s a := [0,1,2].filter fun t => code.testBit (6*s + 3*a + t)

def losing (code : Nat) : List Nat :=
  pending.filter fun s => !(solve (model code) 2 s)

/-- 1 and 2 are chosen actions with a one-step bound, 3 and 4 take
    two steps. Zero requires an actual trap. Nine signals a check failure. -/
def verdict (code s : Nat) : Nat :=
  let game := model code
  match choose game 1 s with
  | some a => 1+a
  | none => match choose game 2 s with
    | some a => 3+a
    | none => if s ∈ losing code ∧ closed game (losing code) = true then 0 else 9

omit [DecidableEq S] in
theorem checkedMove (game : Game S A) (s : S) (n : Nat) (a : A)
    (h : choose game (n+1) s = some a) :
    follows game (choose game) (n+1) s := by
  apply synthesize
  rw [choose] at h
  split at h
  · contradiction
  · have rest := (good_iff game _ s _).mp (List.find?_some h)
    rw [win]
    exact Or.inr ⟨a,⟨List.mem_of_find?_eq_some h,rest.1⟩,
      fun t ht => (solve_iff _ _ _).mp (rest.2 t ht)⟩

theorem validPositive (code s : Nat) (h : verdict code s ≠ 0) (enough : verdict code s ≠ 9) :
    follows (model code) (choose (model code)) 2 s := by
  cases one : choose (model code) 1 s with
  | some a =>
    have w := sound _ _ _ _ (checkedMove _ _ 0 _ one)
    exact synthesize _ _ _ (monotoneStep _ 1 _ w)
  | none =>
    cases two : choose (model code) 2 s with
    | some b => exact checkedMove _ _ 1 _ two
    | none =>
      simp [verdict,one,two] at h enough
      exact False.elim (Bool.noConfusion ((h enough.1).symm.trans enough.2))

theorem validNegative (code s : Nat) (h : verdict code s = 0) :
    ¬ ∃ n f, follows (model code) f n s := by
  unfold verdict at h
  dsimp only at h
  split at h
  · omega
  · split at h
    · omega
    · split at h
      · rename_i ok
        exact refute _ _ _ ok.1 ok.2
      · contradiction

def encoded (code : Nat) := verdict code 0 + 10 * verdict code 1

def slot : Option Nat → Nat
  | none => 0
  | some a => a+1

/-- At each nonterminal state compare a horizon-two reset with a fresh
    computation of the least winning horizon below that ceiling. -/
def restart (code : Nat) :=
  let g := model code
  slot (choose g 2 0) + 4 * slot (choose g 2 1) +
    16 * slot (Replanning.replan g 2 2 0) + 64 * slot (Replanning.replan g 2 2 1)

end FiniteStudy
