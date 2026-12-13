import Gates
import Transport

/- Diagnostic companion to the merged projection. Exercise the exact reader's
   choice of result. The deployed query functions provide the correlation,
   whose authenticity cannot be proved from a synthetic state alone. -/
set_option autoImplicit false
namespace Resume

inductive Answer
  | absent | settled | evicted | lost | never | pending | recovering
  deriving DecidableEq, Repr

open Answer

def fallbackNeeded : Answer → Bool
  | absent | evicted | lost | never => true
  | _ => false

def select (p q : Answer) :=
  if fallbackNeeded p && q != absent && q != never then q else p

structure Evidence where
  primary : Answer
  alternate : Answer
  review : Bool
  judgment : Bool
  delivered : Bool
  hasHandle : Bool
  hasAlternate : Bool

def first (x : Evidence) := if x.hasHandle then x.primary else absent
def second (x : Evidence) := if x.hasAlternate then x.alternate else absent
def chosen (x : Evidence) :=
  if x.delivered then select (first x) (second x) else absent

def prior (x : Evidence) :=
  x.review && x.judgment && x.delivered && chosen x == settled

theorem selectionCriterion (p q : Answer) :
    select p q = settled ↔
    p = settled ∨ (fallbackNeeded p = true ∧ q = settled) := by
  cases p <;> cases q <;> decide

theorem priorIff (x : Evidence) :
    prior x = true ↔ x.review = true ∧ x.judgment = true ∧ x.delivered = true ∧
    (first x = settled ∨ (fallbackNeeded (first x) = true ∧ second x = settled)) := by
  cases h : x.delivered <;> simp [prior,chosen,h,and_assoc,selectionCriterion]

theorem keepUnknown : select evicted never = evicted ∧ select lost never = lost := by
  decide

theorem noRescueByAbsence (x : Evidence) (p : first x = evicted) (q : second x = never) :
    prior x = false := by
  cases h : prior x
  · rfl
  · have := (priorIff x).mp h
    simp [p,q] at this

theorem settledAlternative :
    select evicted settled = settled ∧ select pending settled = pending ∧
    select recovering settled = recovering := by decide

def answer : Nat → Answer
  | 1 => settled
  | 2 => evicted
  | 3 => lost
  | 4 => never
  | 5 => pending
  | 6 => recovering
  | _ => absent

def number : Answer → Nat
  | absent => 0
  | settled => 1
  | evicted => 2
  | lost => 3
  | never => 4
  | pending => 5
  | recovering => 6

theorem encoding (x : Answer) : answer (number x) = x := by cases x <;> rfl

def fromMask (m : Nat) : Evidence :=
  ⟨answer (m%8), answer ((m/8)%8), m.testBit 6, m.testBit 7, m.testBit 8,
   m.testBit 9, m.testBit 10⟩

def coded (m : Nat) :=
  let x := fromMask m
  number (chosen x) + (prior x).toNat * 8

/-- A positive historical result is one component of the later referral.
    The definition uses the merged gate. The original predicate also checks
    exact attempt, end receipt, activation, current version, consumption,
    generation, delivery and the current executor. -/
def referral (x : Evidence) (f : Gates.CaseFields) : Bool :=
  Gates.resume { f with endOK := prior x }

theorem pendingVeto (x : Evidence) (f : Gates.CaseFields) (h : f.closed = false) :
    referral x f = false := by simp [referral,Gates.resume,h]

theorem priorVeto (x : Evidence) (f : Gates.CaseFields) (h : prior x = false) :
    referral x f = false := by simp [referral,Gates.resume,h]

theorem needsBoth (x : Evidence) (f : Gates.CaseFields) (h : referral x f = true) :
    f.closed = true ∧ prior x = true ∧ f.endReceipt = true ∧ f.sameAttempt = true := by
  simp [referral,Gates.resume,and_assoc] at h
  exact ⟨h.1,h.2.1,h.2.2.2.1,h.2.2.1⟩

def ready : Gates.CaseFields :=
  ⟨true,true,true,true,true,true,true,true,true,true⟩
def settledCase : Evidence := ⟨settled,settled,true,true,true,true,true⟩
def missingCase : Evidence := ⟨evicted,never,true,true,true,true,true⟩

theorem independentBlockers :
    referral settledCase ready = true ∧
    referral settledCase {ready with closed := false} = false ∧
    referral missingCase ready = false ∧
    referral missingCase {ready with closed := false} = false := by decide

theorem caseStateCannotReplaceEnd (f : Bool → Bool) :
    ¬ ∀ x, f ready.closed = referral x ready := by
  intro h
  have : true = false := (h settledCase).symm.trans (h missingCase)
  contradiction

theorem endCannotReplaceCase (f : Bool → Bool) :
    ¬ ∀ c, f (prior settledCase) = referral settledCase c := by
  intro h
  have : true = false := (h ready).symm.trans (h {ready with closed := false})
  contradiction

theorem exactBindingStillInsufficient (v : Transport.Visit) (receipt : Bool) :
    Transport.call v v true receipt = .held ∧
    referral settledCase {ready with closed := false} = false :=
  ⟨Transport.exactStillHeld v receipt,rfl⟩

/-- A later publication approval condition says nothing on its own about
    a prerequisite at the current visit. A trusted current need is checked
    independently by the existing question predicate. -/
def askNow (atRelease readyNow personal sole noAlternative : Bool) :=
  Gates.required atRelease readyNow personal sole noAlternative

theorem laterOnly (a b c d : Bool) : askNow false a b c d = false := rfl

theorem publicationNoticeAlone (classify : Bool → Bool) :
    ¬ ∀ (atRelease : Bool), classify true = askNow atRelease true true true true := by
  intro h
  have : true = false := (h true).symm.trans (h false)
  contradiction

end Resume

namespace Resume

/-- The harness assigns named port roles. Providing two distinct ports
    alone does not provide the fourth role used by the authoring test. -/
def leases (transport : Bool) : List Nat :=
  if transport then [1,2,3,4] else [2,3]

theorem fourthPort (mode : Bool) :
    4 ∈ leases mode ↔ mode = true := by
  cases mode <;> decide

theorem twoDoNotCover : (leases false).length = 2 ∧ 4 ∉ leases false := by decide

/-- An edge hint is independent of the execute scope used for detail.
    The read and write contexts need not be the same. This minimal
    projection fixes the other checks and holds the edge constant. -/
def readHint (edge readExecute : Bool) := (edge,readExecute && edge)
def permittedHere (writeExecute pending edge : Bool) :=
  writeExecute && !pending && edge

theorem hintAmbiguous (predict : Bool × Bool → Bool) :
    ¬ ∀ pending, predict (readHint true false) = permittedHere true pending true := by
  intro h
  have : true = false := (h false).symm.trans (h true)
  contradiction

theorem currentBlock (r e : Bool) : permittedHere r true e = false := by
  simp [permittedHere]

end Resume
