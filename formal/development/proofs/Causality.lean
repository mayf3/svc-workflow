import Std

/- Timestamps describe intervals, not points. We assume a single
   trustworthy monotone host clock for the measured processes. -/
set_option autoImplicit false
namespace Causality

structure Window where
  lo : Nat
  hi : Nat

def Valid (w : Window) : Prop := 0 < w.lo ∧ w.lo < w.hi
def Inside (w : Window) (t : Nat) : Prop := w.lo ≤ t ∧ t < w.hi
def Before (x y : Window) : Prop := x.hi ≤ y.lo

theorem allInstants (x y : Window) (hx : Valid x) (hy : Valid y) :
    Before x y ↔ ∀ a b, Inside x a → Inside y b → a < b := by
  unfold Valid at hx hy
  unfold Before Inside
  constructor
  · intros; omega
  · intro h
    have := h (x.hi - 1) y.lo (by omega) (by omega)
    omega

theorem trans {a b c : Window} (h : Before a b) (k : Before b c) (valid : Valid b) :
    Before a c := by unfold Valid at valid; unfold Before at *; omega

/- Two internally ordered histories need not be in their required order. -/
theorem split :
    ∃ observation baseline model controller : Nat, observation < baseline ∧
    observation < model ∧ model < controller ∧ baseline < controller ∧ ¬ baseline < model :=
  ⟨1,3,2,4,by decide⟩

theorem overlap :
    ∃ a b : Window, a.lo < b.lo ∧ Valid a ∧ Valid b ∧ ¬ Before a b ∧
    ∃ t, Inside a t ∧ Inside b t :=
  ⟨⟨1000,2000⟩,⟨1999,2000⟩,by
    refine ⟨by decide,?_,?_,?_,1999,?_,?_⟩ <;> simp [Valid,Before,Inside]⟩

def chain : List Window → Prop
  | [] => True
  | [x] => Valid x
  | x::y::xs => Valid x ∧ Before x y ∧ chain (y::xs)

theorem firstValid (x : Window) (xs : List Window) (ok : chain (x::xs)) : Valid x := by
  cases xs with
  | nil => exact ok
  | cons y ys => exact (show Valid x ∧ Before x y ∧ chain (y::ys) from ok).1

theorem allLater (x : Window) (xs : List Window) (ok : chain (x::xs)) :
    ∀ y ∈ xs, Valid y ∧ Before x y := by
  induction xs generalizing x with
  | nil => simp
  | cons y ys ih =>
    obtain ⟨_,xy,rest⟩ : Valid x ∧ Before x y ∧ chain (y::ys) := ok
    have vy := firstValid _ _ rest
    intro w member
    rcases List.mem_cons.mp member with eq | tail
    · subst w; exact ⟨vy,xy⟩
    · obtain ⟨vw,yw⟩ := ih y rest w tail
      exact ⟨vw,trans xy yw vy⟩

theorem noPrecomputation (claim : Window) (later : List Window) (ok : chain (claim::later))
    (engine : Window) (h : engine ∈ later) (c m : Nat)
    (i : Inside claim c) (j : Inside engine m) : c < m := by
  obtain ⟨v,b⟩ := allLater claim later ok engine h
  exact (allInstants _ _ (firstValid _ _ ok) v).mp b c m i j

/- The offline reader substitutes its PID only, never the result. -/
def sameResult {A : Type} [DecidableEq A] (witness : Nat) (stored : Nat × A) (reread : Nat × A) :=
  decide (stored = (witness,reread.2))

theorem rebinding {A : Type} [DecidableEq A] (n : Nat) (x y : Nat × A) :
    sameResult n x y = true ↔ x.1 = n ∧ x.2 = y.2 := by
  cases x; simp [sameResult]

def encoded (i : Nat) : Nat :=
  let span (n : Nat) : Window :=
    let a := (n % 4 + 1) * 1000
    if n % 8 < 4 then ⟨a,a+1⟩ else ⟨a,a+1000⟩
  let a := span (i/64)
  let b := span (i/8)
  let c := span i
  if a.hi ≤ b.lo ∧ b.hi ≤ c.lo then 1 else 0

/- Keeping a single overwritten clock for the expected start and end
   would reject every valid nonempty interval. -/
def recorded (previous start finish expires : Nat) : Bool :=
  decide (previous < start ∧ start < finish ∧ finish < expires)

theorem overwritten (p a b d : Nat) (ok : recorded p a b d = true) :
    (a,b) ≠ (b,b) ∧ recorded p b b d = false := by
  simp [recorded] at ok ⊢
  omega

theorem roundTrip (p a b d : Nat) :
    recorded p a b d = true ↔ p < a ∧ a < b ∧ b < d := by simp [recorded]

theorem subsequent {p a b c e d : Nat} (h : recorded p a b d = true)
    (k : recorded b c e d = true) : a < b ∧ b < c ∧ c < e ∧ e < d := by
  simp [recorded] at h k
  omega

def engines (i : Nat) : Nat :=
  if recorded (i/512) ((i/64)%8) ((i/8)%8) (i%8) then 1 else 0

end Causality
