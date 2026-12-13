import Std

/- The workload generator is deliberately many-to-one. A receipt binds
   the visit separately. This is label equality, not collision resistance. -/
set_option autoImplicit false
namespace Subject

def input (xs : List Nat) := xs.map fun n => n%8+1

theorem sameInput (front rest : List Nat) :
    input (front ++ 1::rest) = input (front ++ 9::rest) := by
  simp [input]

theorem distinctSubject (front rest : List Nat) :
    front ++ 1::rest ≠ front ++ 9::rest := by simp

theorem answersNotIdentity {R : Type} (f : List Nat → R)
    (front rest : List Nat) :
    f (input (front ++ 1::rest)) = f (input (front ++ 9::rest)) := by
  rw [sameInput]

def bind (k : Nat) (xs : List Nat) := (k,xs,input xs)

theorem exact (k l : Nat) (xs ys : List Nat) :
    bind k xs = bind l ys ↔ k = l ∧ xs = ys := by
  constructor
  · intro h
    exact ⟨congrArg Prod.fst h,congrArg (fun x => x.2.1) h⟩
  · rintro ⟨rfl,rfl⟩
    rfl

theorem collisionRejected (k : Nat) (front rest : List Nat) :
    bind k (front ++ 1::rest) ≠ bind k (front ++ 9::rest) := by
  intro h
  exact distinctSubject front rest ((exact ..).mp h).2

theorem noReuseAcrossContracts (k l : Nat) (xs ys : List Nat) (h : k ≠ l) :
    bind k xs ≠ bind l ys := fun he => h ((exact ..).mp he).1

def pair (i : Nat) :=
  let x := [i/256]
  let y := [i%256]
  (decide (input x = input y)).toNat + 2*(decide (bind 0 x = bind 0 y)).toNat


/-- Split output into 16 chunks of 4096. Each original pair is addressed
    exactly once, even when adjacent values in the table are equal. -/
def offset (block inner : Nat) := 4096*block+inner

theorem coverage (i : Nat) (inside : i < 65536) :
    i/4096 < 16 ∧ i%4096 < 4096 ∧ offset (i/4096) (i%4096) = i := by
  unfold offset
  omega

theorem unique (b j c k : Nat) (hj : j < 4096) (hk : k < 4096) :
    offset b j = offset c k ↔ b = c ∧ j = k := by
  unfold offset
  omega

theorem inBounds (b j : Nat) (hb : b < 16) (hj : j < 4096) :
    offset b j < 65536 := by unfold offset; omega

def chunk (b : Nat) := (List.range 4096).map fun j =>
  let i := offset b j
  4*i + pair i

theorem unpack (i : Nat) : (4*i + pair i)/4 = i ∧ (4*i + pair i)%4 = pair i := by
  have small : pair i < 4 := by
    unfold pair
    dsimp only
    have h : ∀ a b : Bool, a.toNat + 2*b.toNat < 4 := by
      intro a b
      cases a <;> cases b <;> decide
    exact h _ _
  omega

end Subject
