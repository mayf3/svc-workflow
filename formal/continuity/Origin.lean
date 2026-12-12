import Std

/- The host supplies an authenticated observation. Coordinates stand for
   full values (or injective commitments on the finite set under test).
   The checker cannot recover an omitted origin from payload equality. -/
namespace Obligation.Origin

structure Source where
  domain : Nat
  root : Nat
  visit : Nat
  workbench : Nat
  revision : Nat
  object : Nat
  deriving DecidableEq

structure Ticket where
  source : Source
  consumer : Nat
  preflight : Bool
  reread : Bool
  used : Bool
  deriving DecidableEq

def received (s : Source) (who : Nat) (r : Ticket) : Bool :=
  decide (r.source = s ∧ r.consumer = who) && r.preflight && r.reread && r.used

theorem exact_origin (s : Source) (who : Nat) (r : Ticket)
    (h : received s who r = true) : r.source = s ∧ r.consumer = who ∧
    r.preflight = true ∧ r.reread = true ∧ r.used = true := by
  simpa [received,and_assoc] using h

theorem cannot_transfer (s : Source) (who : Nat) (r : Ticket)
    (h : r.source ≠ s ∨ r.consumer ≠ who) : received s who r = false := by
  rcases h with h|h <;> simp [received,h]

def skim (t : Ticket) := (t.source.object, t.consumer, t.used)

theorem same_bytes_no_decoder :
    ∀ f : Nat × Nat × Bool → Bool, ∃ s : Source, ∃ t : Ticket,
      f (skim t) ≠ received s 8 t := by
  intro f
  let a : Source := ⟨1,1,1,1,1,7⟩
  let b : Source := ⟨2,2,1,1,1,7⟩
  let x : Ticket := ⟨a,8,true,true,true⟩
  let y : Ticket := ⟨b,8,true,true,true⟩
  cases e : f (7,8,true) with
  | false =>
    refine ⟨a,x,?_⟩
    change f (7,8,true) ≠ received a 8 x
    rw [e]
    decide +revert
  | true =>
    refine ⟨a,y,?_⟩
    change f (7,8,true) ≠ received a 8 y
    rw [e]
    decide +revert

/-- A content check after read cannot undo an unauthorized retrieval. -/
def reads (permission : Bool) (attempts : Nat) : Nat := if permission then attempts else 0

theorem gate_first (n : Nat) : reads false n = 0 := rfl

theorem gate_late (n : Nat) (positive : 0 < n) : reads false n < n := positive

structure Slot where
  root : Nat
  checkpoint : Nat
  intent : Nat
  target : Nat
  generation : Nat
  deriving DecidableEq

structure Post where
  slot : Slot
  allowed : Bool
  compatible : Bool
  grants : Bool
  high : Nat
  receivers : Nat
  localProof : Bool
  deriving DecidableEq

def ok (p : Post) (floor : Nat) : Bool :=
  p.allowed && p.compatible && p.grants && decide (floor ≤ p.high ∧ p.receivers = 2)
    && p.localProof

def verified (expected : Slot) (p : Post) (floor : Nat) : Bool :=
  decide (expected = p.slot) && ok p floor

theorem full_post (expected : Slot) (p : Post) (floor : Nat) (h : verified expected p floor = true) :
    p.slot = expected ∧ p.allowed = true ∧ p.compatible = true ∧ p.grants = true ∧
    floor ≤ p.high ∧ p.receivers = 2 ∧ p.localProof = true := by
  simp [verified,ok,and_assoc] at h
  exact ⟨h.1.symm,h.2⟩

theorem bound_post (expected : Slot) (p : Post) (floor : Nat)
    (h : expected ≠ p.slot) : verified expected p floor = false := by
  simp [verified,h]

def old (label foreign : Bool) : Bool := label && foreign

theorem hidden_failure :
    let a : Slot := ⟨1,2,3,4,3⟩
    let p : Post := ⟨a,false,false,false,1,0,false⟩
    old true true = true ∧ verified a p 2 = false := by decide

def localCheck (expected : Slot) (p : Post) (floor : Nat) (_other : Post) :=
  verified expected p floor

theorem independent (expected : Slot) (p x y : Post) (floor : Nat) :
    localCheck expected p floor x = localCheck expected p floor y := rfl

theorem separate_debts (a b : Slot) (p q : Post) (floor : Nat)
    (bad : verified a p floor = false) (good : verified b q floor = true) :
    (if verified a p floor then 0 else 1) + (if verified b q floor then 0 else 1) = 1 := by
  simp [bad,good]

inductive Phase where
  | switched | rejected | rolledBack | restored
  deriving DecidableEq

def advance (write recover : Bool) : Phase → Phase
  | .switched => if write then .rejected else .switched
  | .rejected => if recover then .rolledBack else .rejected
  | .rolledBack => if recover then .restored else .rolledBack
  | .restored => .restored

def steps (write recover : Bool) (s : Phase) : Nat → Phase
  | 0 => s
  | n+1 => advance write recover (steps write recover s n)

theorem restore_only_stuck (n : Nat) :
    steps false true .switched n = .switched := by
  induction n with
  | zero => rfl
  | succ _ ih => simp [steps,ih,advance]

theorem can_restore_after_rejection :
    steps false true .rejected 2 = .restored ∧
    steps false true .rolledBack 1 = .restored ∧
    steps true true .switched 3 = .restored := by decide

/-- Count bytes retrieved by the consumer before and after host admission. -/
def approvedReads : List Bool → Nat
  | [] => 0
  | p :: ps => reads p 1 + approvedReads ps

theorem denied_no_fetch (xs ys : List Bool) :
    approvedReads (xs ++ (false :: ys)) = approvedReads (xs ++ ys) := by
  induction xs with
  | nil => simp [approvedReads,reads]
  | cons x xs ih => simp [approvedReads,ih]

theorem precheck_effect :
    approvedReads [false,false,true,true] = 2 ∧
    approvedReads [false,false,true,false] = 1 ∧
    approvedReads [true,true,true,true] = 4 := by decide

end Obligation.Origin
