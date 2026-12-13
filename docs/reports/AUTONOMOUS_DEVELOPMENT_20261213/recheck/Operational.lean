import Std

/- Local analysis of the pre-scan for one recurring job. Each valid input
   has a finite, linked history, a unique last terminal record and integral
   millisecond times. Reservation, launch and business evidence are separate.
   The adverse traces allow instantaneous failure, no scheduler overhead and
   no loss of the retry record. Extra delays do not change those witnesses. -/
set_option autoImplicit false
namespace Operational

def waitMs : Nat → Nat
  | 0 => 30000
  | 1 => 60000
  | 2 => 300000
  | 3 => 900000
  | _ => 3600000

structure Preview where
  enabled : Bool
  autoRetry : Bool
  lastFailed : Bool
  sameRevision : Bool
  noActive : Bool
  due : Bool

def allowed (x : Preview) :=
  x.enabled && x.autoRetry && x.lastFailed && x.sameRevision && x.noActive && x.due

theorem previewIff (x : Preview) :
    allowed x = true ↔
    x.enabled = true ∧ x.autoRetry = true ∧ x.lastFailed = true ∧
    x.sameRevision = true ∧ x.noActive = true ∧ x.due = true := by
  simp [allowed,and_assoc]

theorem excludesConcurrent (x : Preview) (h : x.noActive = false) :
    allowed x = false := by simp [allowed,h]

theorem excludesStale (x : Preview) (h : x.sameRevision = false) :
    allowed x = false := by simp [allowed,h]

def coded (i : Nat) : Nat :=
  let p : Preview := ⟨i.testBit 0,i.testBit 1,i.testBit 2,
                      i.testBit 3,i.testBit 4,i.testBit 5⟩
  waitMs (i/64) + (allowed p).toNat

theorem plateau (n : Nat) : waitMs (n+4) = 3600000 := rfl

theorem rangeOfBackoff (n : Nat) : 30000 ≤ waitMs n ∧ waitMs n ≤ 3600000 := by
  match n with
  | 0 | 1 | 2 | 3 | _+4 => simp [waitMs]

def instant : Nat → Nat
  | 0 => 0
  | n+1 => instant n + waitMs n

theorem retryTimes (n : Nat) :
    30000 * n ≤ instant n ∧ instant n ≤ 3600000 * n := by
  induction n with
  | zero => simp [instant]
  | succ n ih =>
    have := rangeOfBackoff n
    rw [instant]
    omega

theorem retryClockAdvances (n : Nat) : instant n < instant (n+1) := by
  have := rangeOfBackoff n
  rw [instant]
  omega

/-- One opportunity is a single original obligation at a fixed version.
    validReceipt means verified independent acceptance for that obligation.
    authority is validity at this opportunity, not a reusable stale bit. -/
structure Evidence where
  prepared : Bool
  delivered : Bool
  authority : Bool
  validReceipt : Bool

def credit (e : Evidence) :=
  e.prepared && e.delivered && e.authority && e.validReceipt

def closed (tape : Nat → Evidence) : Nat → Bool
  | 0 => false
  | n+1 => closed tape n || credit (tape n)

theorem exactAcceptance (tape : Nat → Evidence) (n : Nat) :
    closed tape n = true ↔ ∃ j, j < n ∧ credit (tape j) = true := by
  induction n with
  | zero => simp [closed]
  | succ n ih =>
    rw [closed,Bool.or_eq_true,ih]
    constructor
    · rintro (⟨j,h,accepted⟩|accepted)
      · exact ⟨j,by omega,accepted⟩
      · exact ⟨n,by omega,accepted⟩
    · rintro ⟨j,h,ok⟩
      by_cases hj : j = n
      · exact Or.inr (hj ▸ ok)
      · exact Or.inl ⟨j,by omega,ok⟩

theorem noReceipt (tape : Nat → Evidence)
    (missing : ∀ i, (tape i).validReceipt = false) (n : Nat) :
    closed tape n = false := by
  induction n with
  | zero => rfl
  | succ n ih => simp [closed,ih,credit,missing]

def allEligible : Preview := ⟨true,true,true,true,true,true⟩
def unavailable (_ : Nat) : Evidence := ⟨false,false,false,false⟩

theorem preStartLoop (n : Nat) :
    allowed allEligible = true ∧ instant n < instant (n+1) ∧
    closed unavailable (n+1) = false :=
  ⟨rfl,retryClockAdvances n,noReceipt _ (fun _ => rfl) _⟩

/-- Even an arbitrary finite series of successful routed deliveries
    following a transient outage does not settle the original work. -/
def routedAfter (failures i : Nat) : Evidence :=
  let ok := decide (failures ≤ i)
  ⟨ok,ok,false,false⟩

theorem transportRecovers (failures i : Nat) :
    (routedAfter failures (failures+i)).delivered = true ∧
    closed (routedAfter failures) (failures+i+1) = false := by
  exact ⟨by simp [routedAfter],noReceipt _ (fun _ => rfl) _⟩

/-- Fairness of the process and of expiring authority, considered separately,
    does not even give a simultaneous opportunity. -/
def phases (i : Nat) : Evidence :=
  let ok := decide (i%2 = 0)
  ⟨ok,ok,!ok,false⟩

theorem disjointFairness (i : Nat) :
    (∃ j, i ≤ j ∧ (phases j).prepared = true) ∧
    (∃ j, i ≤ j ∧ (phases j).authority = true) ∧
    ¬ ((phases i).prepared = true ∧ (phases i).authority = true) := by
  exact ⟨⟨2*i,by omega,by simp [phases]⟩,
         ⟨2*i+1,by omega,by simp [phases,show (2*i+1)%2 = 1 by omega]⟩,
         by simp [phases]⟩

/-- Conditional positive direction. A joint opportunity is still subject to
    service, delivery and acceptance. The bounds apply to a single obligation. -/
def Window (t : Nat → Evidence) (k : Nat) :=
  ∃ j, j < k ∧ (t j).prepared = true ∧ (t j).authority = true

def Service (t : Nat → Evidence) :=
  ∀ j, (t j).prepared = true → (t j).authority = true →
    (t j).delivered = true ∧ (t j).validReceipt = true

theorem serviceIff (t : Nat → Evidence) (k : Nat) (works : Service t) :
    closed t k = true ↔ Window t k := by
  rw [exactAcceptance]
  constructor
  · rintro ⟨j,h,r⟩
    simp [credit] at r
    exact ⟨j,h,r.1.1.1,r.1.2⟩
  · rintro ⟨j,h,p,a⟩
    obtain ⟨d,r⟩ := works j p a
    exact ⟨j,h,by simp [credit,p,d,a,r]⟩

/-- Sender, transport and recipient acceptance are separate observations. -/
def creditCode (mask : Nat) :=
  (credit ⟨mask.testBit 0,mask.testBit 1,mask.testBit 2,mask.testBit 3⟩).toNat

def deniedBranch (i : Nat) := !(i.testBit 0)

theorem wrongUniformCheck : ¬ (∀ i, i < 8 → deniedBranch i = true) := by
  intro h
  have := h 1 (by decide)
  contradiction

def fits (bytes : Nat) := decide (bytes < 104)

theorem boundary : fits 103 = true ∧ fits 104 = false := by decide

theorem longerCannotRestore (n k : Nat) (bad : fits n = false) :
    fits (n+k) = false := by
  simp [fits] at *
  omega

theorem byteCounterexample :
    (102:Nat)+1 < 104 ∧ fits (102+3) = false := by decide

end Operational

namespace Operational

/-- Model the typed coordinate before truncation or hashing. -/
inductive Slot
  | natural (nominal : Nat)
  | retry (predecessor : String)
  | catchup (origin : Nat)
  deriving Repr, DecidableEq

def coordinate : Slot → Nat × String
  | .natural n => (0, toString n)
  | .retry s => (1, s)
  | .catchup n => (2, toString n)

def nominalOnly : Slot → Option Nat
  | .natural n => some n
  | _ => none

theorem omittedRetry (s : String) :
    nominalOnly (.retry s) = none ∧ coordinate (.retry s) = (1,s) :=
  ⟨rfl,rfl⟩

theorem lostParent (s t : String) (h : s ≠ t) :
    nominalOnly (.retry s) = nominalOnly (.retry t) ∧
    coordinate (.retry s) ≠ coordinate (.retry t) := by
  simp [nominalOnly,coordinate,h]

theorem distinctOrigin (s : String) (n : Nat) :
    coordinate (.retry s) ≠ coordinate (.natural n) ∧
    coordinate (.retry s) ≠ coordinate (.catchup n) ∧
    coordinate (.natural n) ≠ coordinate (.catchup n) := by
  simp [coordinate]

def selected (i : Nat) : Nat :=
  let group := i / 8
  if (i%8).testBit group then group + 1 else 0

def threshold (endTime delay : Nat) : Option Nat :=
  some (endTime + delay)

def recoverDelay (ended : Nat) : Option Nat → Option Nat
  | none => none
  | some time => if time < ended then none else some (time-ended)

theorem recoverExact (endTime k : Nat) :
    recoverDelay endTime (threshold endTime (waitMs k)) = some (waitMs k) := by
  simp [recoverDelay,threshold]
  omega

theorem rejectAbsent (endTime : Nat) :
    recoverDelay endTime none = none := rfl

theorem beforeDue (endTime k : Nat) :
    endTime + waitMs k - 1 < endTime + waitMs k := by
  have := rangeOfBackoff k
  omega

theorem boundIsNotEquality (ended delay slack : Nat) (positive : 0 < slack) :
    ended + delay ≤ ended + delay + slack ∧
    ended + delay ≠ ended + delay + slack := by omega

/-- A harness missing its scheduler import must not count as a policy denial. -/
inductive Verdict | unavailable | yes | no deriving DecidableEq

def lookup (loaded grant : Bool) : Verdict :=
  if loaded then (if grant then .yes else .no) else .unavailable

theorem missingDependency : (lookup false true = lookup false false) ∧
    (lookup true false ≠ lookup false false) ∧ (lookup true true ≠ lookup false true) := by
  decide

end Operational
