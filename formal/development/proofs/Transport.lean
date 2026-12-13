import Std

/- Projection of two observed failures. An opaque, already bound selection
   can eliminate a transcription error. It cannot give the selected operation
   permission. A verified receipt remains distinct from an error-free wrapper. -/
set_option autoImplicit false
namespace Transport

structure Visit where
  root : Nat
  visit : Nat
  generation : Nat
  deriving DecidableEq

inductive Result where
  | missing | held | unchecked | submitted
  deriving DecidableEq

def call (expected chosen : Visit) (pending receipt : Bool) :=
  if expected ≠ chosen then Result.missing
  else if pending then .held
  else if receipt then .submitted else .unchecked

theorem exactStillHeld (v : Visit) (receipt : Bool) :
    call v v true receipt = .held := by simp [call]

theorem drift (v w : Visit) (pending receipt : Bool) (h : v ≠ w) :
    call v w pending receipt = .missing := by simp [call,h]

theorem completed (v w : Visit) (pending receipt : Bool) :
    call v w pending receipt = .submitted ↔ v = w ∧ pending = false ∧ receipt = true := by
  by_cases h : v = w
  · cases pending <;> cases receipt <;> simp [call,h]
  · simp [call,h]

/-- Fixture for a transport with a normal envelope around a business
    denial. The envelope does not encode every business failure. -/
def isError : Result → Bool
  | .missing => true
  | _ => false

theorem insufficient (classify : Bool → Bool) :
    ¬ ∀ r, classify (isError r) = decide (r = .submitted) := by
  intro h
  have : false = true := (h .held).symm.trans (h .submitted)
  contradiction

theorem lostByPrefix (name : Nat) :
    ∃ x y : Visit, x.root = y.root ∧ x.visit = y.visit ∧
      call x y false true = .missing ∧ call x x false true = .submitted := by
  exact ⟨⟨name,0,1⟩,⟨name,0,2⟩,rfl,rfl,by simp [call],by simp [call]⟩

end Transport
