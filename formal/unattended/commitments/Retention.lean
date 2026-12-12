import Resume

/-!
Retention of termination evidence must follow the lifetime of dependent
attempts. The FIFO projection below is for a single, all-settled stream,
with only the per-agent record count binding. Byte, generation and global
pressure can evict earlier. The second model is a design obligation only.
-/
set_option autoImplicit false
namespace Retention

def slots (capacity : Nat) : Nat → Nat
  | 0 => capacity
  | n+1 => slots capacity n - 1

theorem remaining (capacity n : Nat) : slots capacity n = capacity - n := by
  induction n with
  | zero => rfl
  | succ n ih => simp only [slots,ih]; omega

def hot (capacity n : Nat) (same : Bool) : Bool :=
  decide (0 < slots capacity (if same then n else 0))

theorem count_iff (capacity n : Nat) :
    hot capacity n true = true ↔ n < capacity := by
  simp only [hot,remaining,decide_eq_true_eq,if_true]
  omega

theorem independent (capacity n : Nat) (h : 0 < capacity) :
    hot capacity n false = true := by simp [hot,slots,h]

-- In this projection the alternate index points into the same table.
def query (retained : Bool) : Bool :=
  Resume.reconciled (if retained then .settled else .evicted) retained

theorem sharedLoss (b : Bool) : query b = b := by cases b <;> rfl

theorem budget_iff (capacity bound : Nat) :
    (∀ n, n ≤ bound → query (hot capacity n true) = true) ↔ bound < capacity := by
  simp only [sharedLoss,count_iff]
  constructor
  · intro h
    exact h bound (Nat.le_refl bound)
  · intro h n hn
    omega

theorem finiteFailure (capacity minWait : Nat) :
    ∃ n, minWait ≤ n ∧ query (hot capacity n true) = false := by
  refine ⟨minWait+capacity,by omega,?_⟩
  rw [sharedLoss]
  simp only [hot,remaining,if_true,decide_eq_false_iff_not]
  omega

-- Compact proof of the exact previous turn, not proof of delivery.
structure Key where
  root : Nat
  visit : Nat
  dispatch : Nat
  attempt : Nat
  version : Nat
  writerEpoch : Nat
  deriving DecidableEq

structure Record where
  bound : Key
  authentic : Bool
  ended : Bool
  conflict : Bool
  deriving DecidableEq

def exactProof (key : Key) (r : Record) : Bool :=
  decide (r.bound = key) && r.authentic && r.ended && !r.conflict

theorem binds {key : Key} {r : Record} (h : exactProof key r = true) :
    r.bound = key ∧ r.authentic = true ∧ r.ended = true ∧ r.conflict = false := by
  simpa [exactProof,and_assoc] using h

theorem incompatible {k j : Key} (n : k ≠ j) (r : Record)
    (h : exactProof k r = true) : exactProof j r = false := by
  have eq := (binds h).1
  simp [exactProof,eq,n]

-- pending counts outstanding durable references to one matched turn.
-- A new reference must re-establish coverage, never silently appear.
structure Store where
  pending : Nat
  cached : Bool
  independent : Option Record
  deriving DecidableEq

def covered (k : Key) (s : Store) : Prop :=
  0 < s.pending → s.cached = true ∨ ∃ r, s.independent = some r ∧ exactProof k r = true

inductive Step (k : Key) : Store → Store → Prop where
  | copy (s : Store) (r : Record) (good : exactProof k r = true) :
      Step k s {s with independent := some r}
  | evict (s : Store) (safe : s.pending = 0 ∨
      ∃ r, s.independent = some r ∧ exactProof k r = true) :
      Step k s {s with cached := false}
  | release (s : Store) (paid : 0 < s.pending) :
      Step k s {s with pending := s.pending - 1}
  | collect (s : Store) (clear : s.pending = 0) :
      Step k s {s with independent := none}
  | restart (s : Store) : Step k s s

theorem preserve {k : Key} {s t : Store} (initial : covered k s) (op : Step k s t) :
    covered k t := by
  intro outstanding
  cases op with
  | copy r good => exact Or.inr ⟨r,rfl,good⟩
  | evict safe =>
    change 0 < s.pending at outstanding
    exact Or.inr (safe.resolve_left (Nat.ne_of_gt outstanding))
  | release paid => exact initial paid
  | collect clear =>
    change 0 < s.pending at outstanding
    omega
  | restart => exact initial outstanding

theorem anyRun {k : Key} (history : Nat → Store)
    (initial : covered k (history 0))
    (next : ∀ i, Step k (history i) (history (i+1))) (n : Nat) :
    covered k (history n) := by
  induction n with
  | zero => exact initial
  | succ i ih => exact preserve ih (next i)

theorem neededToEvict (k : Key) (s : Store) (h : 0 < s.pending) :
    covered k {s with cached := false} ↔
      ∃ r, s.independent = some r ∧ exactProof k r = true := by
  simp [covered,h]

theorem dropFirstFails (k : Key) :
    covered k ⟨1,true,none⟩ ∧ ¬ covered k ⟨1,false,none⟩ := by simp [covered]

end Retention
