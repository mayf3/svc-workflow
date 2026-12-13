import Std

/- Small projections for comparing the exact reference fixtures.
   The unspecified fields in the native fixtures stay fixed and valid.
   Passing means a referral for further native checks, never permission. -/
set_option autoImplicit false
namespace Gates

def bit (mask i : Nat) := Nat.testBit mask i
def pack (a b c d : Bool) : Nat :=
  a.toNat + 2*b.toNat + 4*c.toNat + 8*d.toNat

structure CaseFields where
  closed : Bool
  endOK : Bool
  sameAttempt : Bool
  endReceipt : Bool
  active : Bool
  currentVersion : Bool
  unconsumed : Bool
  sameGeneration : Bool
  delivered : Bool
  currentExecutor : Bool

def resume (x : CaseFields) : Bool :=
  x.closed && x.endOK && x.sameAttempt && x.endReceipt && x.active &&
  x.currentVersion && x.unconsumed && x.sameGeneration && x.delivered && x.currentExecutor

def fields (m : Nat) : CaseFields :=
  ⟨bit m 0,bit m 1,bit m 2,bit m 3,bit m 4,bit m 5,bit m 6,bit m 7,bit m 8,bit m 9⟩

def assistance (m : Nat) :=
  let f := fields m
  pack (resume f) (!f.closed) (!f.closed && f.active) (f.endOK && f.sameAttempt && f.endReceipt)

theorem closedNotEnough (f : CaseFields) (h : f.endOK = false) :
    resume {f with closed := true} = false := by simp [resume,h]

theorem oldAttempt (f : CaseFields) (h : f.sameAttempt = false) :
    resume f = false := by simp [resume,h]

theorem noSecondUse (f : CaseFields) (h : f.unconsumed = false) :
    resume f = false := by simp [resume,h]

structure Platform where
  clear : Bool
  permission : Bool
  freshGrant : Bool
  sameOperation : Bool
  receipt : Bool
  atomic : Bool
  excludesLate : Bool
  excludesRepeat : Bool
  prerequisites : Bool
  noNeed : Bool

def candidate (x : Platform) :=
  x.clear && x.permission && x.freshGrant && x.sameOperation && x.receipt &&
  x.atomic && x.excludesLate && x.excludesRepeat && x.prerequisites && x.noNeed

def operation (m : Nat) :=
  let f : Platform :=
    ⟨bit m 0,bit m 1,bit m 2,bit m 3,bit m 4,bit m 5,bit m 6,bit m 7,bit m 8,bit m 9⟩
  let absent := f.clear && f.sameOperation && f.receipt
  pack (candidate f) absent (f.permission && f.freshGrant) (absent && !f.noNeed)

theorem missingFence (x : Platform) (h : x.excludesLate = false ∨ x.excludesRepeat = false) :
    candidate x = false := by rcases h with h|h <;> simp [candidate,h]

theorem privateStep (x : Platform) (h : x.noNeed = false) : candidate x = false := by
  simp [candidate,h]

/-- A positive question requires a trusted, current need. Delivery and
    accepted answer are checked separately and can arrive in either order. -/
def required (current ready nondelegable sole noAlternative : Bool) :=
  current && ready && nondelegable && sole && noAlternative

def question (m : Nat) :=
  let ask := required (bit m 0) (bit m 1) (bit m 2) (bit m 3) (bit m 4)
  pack ask (ask && bit m 5) (ask && bit m 6) false

theorem cannotEscalateOnRetries (a b c d : Bool) (attempts : Nat) :
    (List.replicate attempts (required a b c d false)).any id = false := by
  induction attempts with
  | zero => rfl
  | succ i ih => simp [List.replicate_succ,required] at *

/-- One open case, active, correct Owner and both remedies listed by the
    service. Three birth contexts are modelled. No intake receipt can be
    inferred from role, apparent action, active status or membership. -/
def intake (m : Nat) :=
  let managed := m / 1024 == 1
  let legacy := m / 1024 == 0
  let bound := managed && bit m 0 && bit m 1 && bit m 2 && bit m 3 && bit m 4 && bit m 6
  let agent := bit m 9
  pack (bound && bit m 5) (bound && !bit m 5)
    (agent && (!managed || bit m 8)) (agent && (legacy || (managed && bit m 7)))

theorem differentQuestions :
    intake 1024 = 0 ∧ intake (1024+512+128+256) = 12 ∧
    intake (1024+127) = 1 ∧ intake (1024+95) = 2 := by decide

/-- Masks in the pinned three-option fixture only. Option one regresses
    reader coverage and the first two lack per-receiver material. -/
def optimizer (m : Nat) :=
  let allReaders := bit m 3
  let noRegression := bit m 4
  pack (bit m 0 && !allReaders && !noRegression) (bit m 1 && !allReaders) (bit m 2) false

theorem optimizerBoundary :
    optimizer 7 = 7 ∧ optimizer 31 = 4 ∧ optimizer 27 = 0 := by decide

end Gates
