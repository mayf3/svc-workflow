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


/- Independent diagnostic. Only the four counts identified in
   Entry.encoded and a two-valued reason are compressed. Row identity,
   source, status, submission count, types and controls are separate
   obligations. No claim that a digest by itself proves row identity. -/
structure Counts where
  wake : Nat
  intake : Nat
  active : Nat
  stopped : Nat
  reason : Nat

def binary (x : Counts) : Bool :=
  decide (x.wake ≤ 1 ∧ x.intake ≤ 1 ∧ x.active ≤ 1 ∧ x.stopped ≤ 1 ∧
    1 ≤ x.reason ∧ x.reason ≤ 2)

def raw (x : Counts) :=
  x.wake + 2*x.intake + 4*x.active + 8*x.stopped + 16*x.reason

def validated (x : Counts) := if binary x then raw x else 0

theorem carryCollision (r : Nat) :
    raw ⟨0,1,2,0,r⟩ = raw ⟨0,1,0,1,r⟩ ∧
    (⟨0,1,2,0,r⟩ : Counts) ≠ ⟨0,1,0,1,r⟩ := by
  exact ⟨rfl,by simp⟩

theorem rejectsCarry (r : Nat) :
    validated ⟨0,1,2,0,r⟩ = 0 := by simp [validated,binary]

theorem positiveIff (x : Counts) :
    0 < validated x ↔ binary x = true := by
  by_cases h : binary x = true
  · simp [validated,h,raw]
    simp only [binary,decide_eq_true_eq] at h
    omega
  · simp [validated,h]

theorem decode (a b : Counts) (ha : binary a = true) (hb : binary b = true)
    (same : raw a = raw b) : a = b := by
  cases a
  cases b
  simp only [binary,decide_eq_true_eq] at ha hb
  simp only [raw] at same
  simp only [Counts.mk.injEq]
  omega

theorem noAcceptedCollision (a b : Counts)
    (ha : 0 < validated a) (same : validated a = validated b) : a = b := by
  have hb := ha
  rw [same] at hb
  have va := (positiveIff a).mp ha
  have vb := (positiveIff b).mp hb
  exact decode a b va vb (by simpa only [validated,va,vb,if_true] using same)

def checkCounts (i : Nat) :=
  validated ⟨i%4,(i/4)%4,(i/16)%4,(i/64)%4,i/256+1⟩

end Projection
