import Std

/- Count only the root families of failed, readable proposals. A new
   shape is evidence of exploration, never evidence of task acceptance. -/
set_option autoImplicit false
namespace Portfolio

inductive Family where
  | infixOp | call
deriving Repr, DecidableEq

open Family

def avoid (xs ys : Nat) : Option Family :=
  if ys < xs then some infixOp else if xs < ys then some call else none

def allow (blocked parent : Option Family) (root : Bool) (x : Family) : Bool :=
  decide (blocked ≠ some x ∨ (root = false ∧ parent ≠ blocked))

def other : Family → Family
  | infixOp => call
  | call => infixOp

theorem symmetric (i c : Nat) :
    avoid c i = (avoid i c).map other := by
  simp only [avoid]
  split <;> split <;> simp_all [other] <;> omega

theorem tie (n : Nat) (parent : Option Family) (root : Bool) (x : Family) :
    allow (avoid n n) parent root x = true := by simp [avoid, allow]

theorem alternative (o : Option Family) (root : Bool) (p : Option Family) :
    ∃ f, allow o p root f = true := by
  cases o with
  | none => exact ⟨call,by simp [allow]⟩
  | some f =>
    exact ⟨other f,by cases f <;> simp [allow,other]⟩

theorem differentAtRoot (f g : Family) (p : Option Family) :
    allow (some f) p true g = true ↔ g ≠ f := by
  simp [allow,ne_comm]

theorem excludesAdjacent (f g : Family) :
    allow (some f) (some f) false g = true ↔ g ≠ f := by
  simp [allow,ne_comm]

theorem noGlobalBan (f : Family) :
    allow (some f) (some (other f)) false f = true := by
  cases f <;> simp [allow,other]

def imbalance (i c : Nat) := (i-c)+(c-i)

/-- If this proposal is again numerically wrong and its root is recorded,
    the imbalance decreases. Success, parser and model are separate assumptions. -/
theorem balances (i c : Nat) (f : Family) (h : i ≠ c)
    (a : allow (avoid i c) none true f = true) :
    imbalance (i + if f = infixOp then 1 else 0) (c + if f = call then 1 else 0) + 1 =
    imbalance i c := by
  unfold imbalance
  by_cases hi : c < i
  · cases f <;> simp [allow, avoid, hi] at a ⊢ <;> omega
  · have hc : i < c := by omega
    cases f <;> simp [allow, avoid, hi, hc] at a ⊢ <;> omega

theorem familyCountsLoseIdentity :
    ∃ left right : List Family, left ≠ right ∧
     left.count call = right.count call ∧ left.count infixOp = right.count infixOp :=
  ⟨[infixOp,call],[call,infixOp],by decide⟩

theorem improvingDiversityIsInsufficient :
    let accepts := fun (f : Family) => f = call
    imbalance 1 2 < imbalance 0 2 ∧
    allow (avoid 0 2) none true infixOp = true ∧
    ¬ accepts infixOp ∧ accepts call := by decide

theorem distinctButWrong :
    ∃ rejected : List Nat, rejected.Nodup ∧ rejected.length = 4 ∧
        (∀ x ∈ rejected, x ≠ 4) := by exact ⟨[0,1,2,3],by decide⟩

def tag : Option Family → Nat
  | none => 0
  | some infixOp => 1
  | some call => 2

def parentAt (k : Nat) : Option Family :=
  match k%3 with
  | 0 => none
  | 1 => some infixOp
  | _ => some call

def coded (k : Nat) :=
  let crowded := avoid (k/96) (k/6%16)
  let p := parentAt (k/2)
  let root := decide (k%2 = 1)
  tag crowded + 3*(allow crowded p root infixOp).toNat + 6*(allow crowded p root call).toNat

theorem decodes (n : Nat) (x y : Bool) (hn : n < 3) :
    let code := n + 3*x.toNat + 6*y.toNat
    code % 3 = n ∧ code / 3 % 2 = x.toNat ∧ code / 6 = y.toNat := by
  cases x <;> cases y <;> simp <;> omega

end Portfolio
