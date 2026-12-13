import Std

/- Projection of the SQL query next_pending_batch under the assumptions
   of a non-dead-lettered target, one peer, common creation time, distinct
   IDs, untruncated batch, and the two correctness channels. A successful
   selection does not imply any lock, delivery, response or acceptance. -/
set_option autoImplicit false
namespace Projection

structure Target where
  forum : Bool
  queryForum : Bool
  delivered : Bool
  due : Bool

structure Peer where
  sameInstance : Bool
  forum : Bool
  pending : Bool
  earlier : Bool
  due : Bool

def behind (p : Peer) := p.sameInstance && p.forum && p.pending && p.earlier

def candidate (x : Target) (p : Peer) : Bool :=
  x.forum == x.queryForum && !x.delivered && x.due && !(x.forum && behind p)

theorem wakeIndependent (x : Target) (a b : Peer) (wake : x.forum = false) :
    candidate x a = candidate x b := by simp [candidate,wake]

theorem blockedForum (x : Target) (p : Peer)
    (forum : x.forum = true) (waiting : behind p = true) :
    candidate x p = false := by simp [candidate,forum,waiting]

theorem noCrossKind (x : Target) (p : Peer) (diff : x.forum ≠ x.queryForum) :
    candidate x p = false := by simp [candidate,diff]

theorem ignoresPredecessorDue (x : Target) (p : Peer) (due : Bool) :
    candidate x {p with due} = candidate x p := rfl

def queued : Target := ⟨true,true,false,true⟩
def waking : Target := ⟨false,false,false,true⟩
def older (due : Bool) : Peer := ⟨true,true,true,true,due⟩

theorem separatesChannels (due : Bool) :
    candidate queued (older due) = false ∧ candidate waking (older due) = true := by
  exact ⟨rfl,rfl⟩

theorem previousSent (due : Bool) :
    candidate queued {older due with pending := false} = true := rfl

theorem indefinitelyHeld (status : Nat → Peer) (blocked : ∀ n, behind (status n) = true) :
    ¬ ∃ n, candidate queued (status n) = true := by
  rintro ⟨n,h⟩
  have no := blockedForum queued _ rfl (blocked n)
  simp [no] at h

theorem assignmentUnderdetermined (decideProgress : Bool → Bool) :
    ¬ ∀ (accepted : Bool), decideProgress (candidate waking (older false)) = accepted := by
  intro h
  have : false = true := (h false).symm.trans (h true)
  contradiction

def coded (i : Nat) :=
  let x : Target := ⟨i.testBit 0,i.testBit 1,i.testBit 2,i.testBit 3⟩
  let p : Peer := ⟨i.testBit 4,i.testBit 5,i.testBit 6,i.testBit 7,i.testBit 8⟩
  (candidate x p).toNat

end Projection
