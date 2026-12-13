import Std

/- An exit report, order and private diagnostic must agree. A digest is
   an abstract identifier. Faithful measurement and injectivity on the
   admitted inputs are assumptions, never consequences of a matching bit. -/
set_option autoImplicit false
namespace Transcript

inductive Value where
  | integer (n : Nat)
  | bit (b : Bool)
  | approximate (n : Nat)
  | missing
  deriving DecidableEq

def weak : Value → Option Nat
  | .integer n | .approximate n => some n
  | .bit b => some (if b then 1 else 0)
  | .missing => none

theorem coercion :
    weak (.integer 0) = weak (.bit false) ∧ weak (.integer 0) = weak (.approximate 0) ∧
    Value.integer 0 ≠ .bit false ∧ Value.integer 0 ≠ .approximate 0 := by decide

def ordered (x y z : Value) : Bool :=
  match x,y,z with
  | .integer i,.integer j,.integer k => decide (0 < i ∧ i < j ∧ j < k)
  | _,_,_ => false

theorem strict (x y z : Value) :
    ordered x y z = true ↔ ∃ i j k : Nat, x = .integer i ∧ y = .integer j ∧ z = .integer k ∧
      0 < i ∧ i < j ∧ j < k := by
  cases x <;> cases y <;> cases z <;> simp [ordered]

theorem nonStrict :
    ∃ x y z : Nat, 0 < x ∧ x ≤ y ∧ y ≤ z ∧ ordered (.integer x) (.integer y) (.integer z) = false :=
  ⟨1,1,2,by decide⟩

def accept (exit stored measured x y z : Value) : Bool :=
  decide (exit = .integer 0) && decide (stored = measured) && ordered x y z

theorem sound (e a b x y z : Value) :
    accept e a b x y z = true ↔ e = .integer 0 ∧ a = b ∧
      ∃ i j k : Nat, x = .integer i ∧ y = .integer j ∧ z = .integer k ∧ 0 < i ∧ i < j ∧ j < k := by
  simp [accept,strict,and_assoc]

theorem noUncheckedLog :
    ∃ a b : Value, a ≠ b ∧
      accept (.integer 0) a a (.integer 1) (.integer 2) (.integer 3) = true ∧
      accept (.integer 0) a b (.integer 1) (.integer 2) (.integer 3) = false :=
  ⟨.integer 1,.integer 2,by decide⟩

theorem rebound {A : Type} (f : A → Value)
    (faithful : ∀ u v : A, f u = f v → u = v) {u v : A} {e x y z : Value}
    (h : accept e (f u) (f v) x y z = true) : u = v ∧ e = .integer 0 := by
  obtain ⟨e',d,_⟩ := (sound _ _ _ _ _ _).mp h
  exact ⟨faithful u v d,e'⟩

/- A reported observation with no reference cannot settle the outstanding
   key. The independent replay must additionally verify the referenced bytes. -/
def settle (pending key : Nat) (observed : Bool) (receipt : Option Nat) : Bool :=
  decide (pending = key) && observed && receipt.isSome

theorem requires (p k : Nat) (b : Bool) (r : Option Nat) :
    settle p k b r = true ↔ p = k ∧ b = true ∧ ∃ d, r = some d := by
  cases r <;> simp [settle]

theorem noReference (p : Nat) : settle p p true none = false := by simp [settle]

def coded (i : Nat) : Nat :=
  let cell (n : Nat) : Value := match n % 4 with
    | 0 => .integer 1
    | 1 => .integer 2
    | 2 => .integer 3
    | _ => .approximate 2
  let code : Value := match i / 256 with
    | 0 => .integer 0
    | 1 => .bit false
    | 2 => .approximate 0
    | _ => .missing
  if accept code (cell (i/64)) (.integer 2) (cell (i/16)) (cell (i/4)) (cell i) then 1 else 0

end Transcript
