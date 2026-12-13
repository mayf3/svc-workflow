import Std

/- Observation quality under delayed writes. Only identity plus a bound receipt
   attests the event. File timestamps can be used to order optional searches,
   never to assert absence or to infer application success. -/
set_option autoImplicit false
namespace EventBinding

structure Entry where
  request : Nat
  run : Nat
  session : Nat
  event : Nat
  endReceipt : Bool
  modified : Nat

structure Wanted where
  request : Nat
  run : Nat
  session : Nat
  event : Nat
  ended : Nat

def bound (w : Wanted) (e : Entry) : Bool :=
  w.request == e.request && w.run == e.run && w.session == e.session &&
    w.event == e.event && e.endReceipt

def recent (w : Wanted) (tolerance : Nat) (e : Entry) :=
  decide (e.modified ≤ w.ended + tolerance)

def exact (w : Wanted) (delay : Nat) : Entry :=
  ⟨w.request,w.run,w.session,w.event,true,w.ended+delay⟩

theorem noFixedWindow (w : Wanted) (k : Nat) :
    ∃ e, bound w e = true ∧ recent w k e = false := by
  exact ⟨exact w (k+1),by simp [bound,exact],by simp [recent,exact]⟩

theorem lateAppend (w : Wanted) :
    bound w (exact w 99753) = true ∧ recent w 2000 (exact w 99753) = false := by
  simp [bound,recent,exact]

theorem metadataInsufficient (w : Wanted) (f : Nat → Bool) :
    ¬ ∀ e, f e.modified = bound w e := by
  intro h
  have eq := (h (exact w 0)).symm.trans (h {exact w 0 with endReceipt := false})
  simp [bound,exact] at eq

theorem orthogonal (w : Wanted) (e : Entry) (ts : Nat) :
    bound w {e with modified := ts} = bound w e := rfl

theorem wrongSession (w : Wanted) (e : Entry) (ne : w.session ≠ e.session) :
    bound w e = false := by simp [bound,ne]

theorem sameKeyDifferentRun (w : Wanted) (run : Nat) (ne : w.run ≠ run) :
    bound w {exact w 0 with run} = false := by simp [bound,exact,ne]

theorem noTerminalProof (w : Wanted) (e : Entry) (no : e.endReceipt = false) :
    bound w e = false := by simp [bound,no]

def coded (i : Nat) :=
  let w : Wanted := ⟨0,0,0,0,101⟩
  let lag := if i.testBit 5 then 99753 else 2000
  let e : Entry := ⟨(i.testBit 0).toNat,(i.testBit 1).toNat,(i.testBit 2).toNat,
                    (i.testBit 3).toNat,i.testBit 4,101+lag⟩
  (bound w e).toNat + 2*(recent w 2000 e).toNat

end EventBinding
