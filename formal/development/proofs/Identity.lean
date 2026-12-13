import Std

/- A control process can lose access to start time and exit status while
   the writer continues. Equality of two missing facts proves no identity.
   A witness is assumed fresh, faithfully sourced and tied to a single
   attempt. Cryptographic origin and OS behavior are outside this model. -/
set_option autoImplicit false
namespace Identity

structure Record where
  pid : Nat
  birth : Nat
  claim : Nat
  generation : Nat
  deriving DecidableEq

def visible (r : Record) (allowed : Bool) : Nat × Option Nat :=
  (r.pid, if allowed then some r.birth else none)

theorem missingCollision :
    ∃ x y : Record, visible x false = visible y false ∧ x ≠ y ∧
      visible x true ≠ visible y true :=
  ⟨⟨5,1,6,1⟩,⟨5,2,6,1⟩,by decide⟩

theorem cannotKnow (identify : Nat × Option Nat → Record) :
    ¬ ∀ r, identify (visible r false) = r := by
  obtain ⟨x,y,h,e,_⟩ := missingCollision
  intro f
  exact e ((f x).symm.trans ((congrArg identify h).trans (f y)))

def exact {A : Type} [DecidableEq A] (x y : Option A) : Bool :=
  match x, y with
  | some a, some b => decide (a = b)
  | _, _ => false

theorem known {A : Type} [DecidableEq A] (x y : Option A) :
    exact x y = true ↔ ∃ a, x = some a ∧ y = some a := by
  cases x <;> cases y <;> simp [exact, eq_comm]

def accept (old now : Option Record) (nonce : Nat) (answer : Option (Record × Nat)) : Bool :=
  exact old now && exact answer (now.map fun r => (r,nonce))

theorem witnessed (old now : Option Record) (nonce : Nat) (answer : Option (Record × Nat)) :
    accept old now nonce answer = true ↔
    ∃ r, old = some r ∧ now = some r ∧ answer = some (r,nonce) := by
  simp only [accept,Bool.and_eq_true,known]
  constructor
  · rintro ⟨⟨r,rfl,rfl⟩,⟨p,h,eq⟩⟩
    simp at eq
    exact ⟨r,rfl,rfl,eq.symm ▸ h⟩
  · rintro ⟨r,rfl,rfl,rfl⟩
    exact ⟨⟨r,rfl,rfl⟩,⟨(r,nonce),rfl,rfl⟩⟩

theorem late (old now : Option Record) (n m : Nat) (x : Record) (h : m ≠ n) :
    accept old now n (some (x,m)) = false := by
  apply Bool.eq_false_iff.mpr
  intro ok
  obtain ⟨r,_,_,e⟩ := (witnessed _ _ _ _).mp ok
  exact h (congrArg Prod.snd (Option.some.inj e))

theorem hidden (nonce : Nat) (answer : Option (Record × Nat)) :
    accept none none nonce answer = false := by rfl

/- A test runner must distinguish setup errors from an observed rejection.
   A missing dependency of either kind makes the entire attempt inconclusive. -/
inductive Result where
  | setup | reject | delivered
  deriving DecidableEq

def miss (xs : List Result) : Bool := !xs.isEmpty && xs.all (· == .reject)

theorem incomplete (xs : List Result) (h : .setup ∈ xs) : miss xs = false := by
  apply Bool.eq_false_iff.mpr
  intro ok
  have f := List.all_eq_true.mp (Bool.and_eq_true _ _ |>.mp ok).2 .setup h
  contradiction

theorem noCases : miss [] = false := by decide

end Identity
