import Std

/- A delivery status describes the scheduler's observation. Only an
   independent, exact receipt can witness what the private consumer stored.
   The model assumes stable, authentic keyed reads and serial commits. -/
namespace Obligation.Dispatch

inductive Point where
  | beforeStore | afterStore | afterAck
  deriving DecidableEq, Repr

def stored : Point → Bool
  | .beforeStore => false
  | _ => true

def ack : Point → Bool
  | .afterAck => true
  | _ => false

theorem indistinguishable :
    ack .beforeStore = ack .afterStore ∧ stored .beforeStore ≠ stored .afterStore := by decide

theorem no_ack_decoder : ¬ ∃ f : Bool → Bool, ∀ x, f (ack x) = stored x := by
  rintro ⟨f,h⟩
  exact indistinguishable.2 ((h _).symm.trans ((congrArg f indistinguishable.1).trans (h _)))

structure Key where
  original : Nat
  run : Nat
  destination : Nat
  digest : Nat
  deriving DecidableEq

def arrived (k : Key) (inbox : List Key) := decide (inbox = [k])

def evidence (k : Key) (phase : Point) : List Key :=
  if stored phase then [k] else []

theorem received_iff (k : Key) (xs : List Key) :
    arrived k xs = true ↔ xs = [k] := by simp [arrived]

theorem before_is_empty (k : Key) : arrived k (evidence k .beforeStore) = false := by
  simp [arrived,evidence,stored]

theorem after_is_final (k : Key) :
    arrived k (evidence k .afterStore) = true ∧ ack .afterStore = false := by
  simp [arrived,evidence,stored,ack]

theorem reject_duplicate (k a b : Key) (rest : List Key) :
    arrived k (a :: b :: rest) = false := by simp [arrived]

theorem reject_other_run (k x : Key) (wrong : k.run ≠ x.run) :
    arrived k [x] = false := by
  have ne : x ≠ k := fun eq => wrong (congrArg Key.run eq.symm)
  simp [arrived,ne]

structure Validation where
  call : Key
  version : Nat
  copies : Nat
  persisted : Bool
  execution : Bool
  delivered : Bool
  deriving DecidableEq

def canClose (k : Key) (v : Validation) :=
  decide (v.call = k ∧ v.version = 10 ∧ v.copies = 1)
    && v.persisted && v.execution && v.delivered

theorem sound (k : Key) (v : Validation) :
    canClose k v = true ↔ (v.call = k ∧ v.version = 10 ∧ v.copies = 1 ∧
    v.persisted = true ∧ v.execution = true ∧ v.delivered = true) := by
  simp [canClose,and_assoc]

theorem old_definition (k : Key) (v : Validation) (h : v.version = 9) :
    canClose k v = false := by simp [canClose,h]

theorem trigger_insufficient (k : Key) :
    canClose k ⟨k,10,1,true,true,false⟩ = false := by simp [canClose]

theorem persistence_insufficient (k : Key) :
    canClose k ⟨k,10,1,true,false,true⟩ = false := by simp [canClose]

/-- The wrapper records at most one attempt per original occurrence before
    the external outcome is observed. A new callback cannot manufacture data. -/
inductive State where
  | fresh
  | attempted (step : Point)
  deriving DecidableEq

def invoke (p : Point) : State → State
  | .fresh => .attempted p
  | .attempted x => .attempted x

theorem no_retry_on_restart (x : Point) (ys : List Point) :
    ys.foldl (fun s p => invoke p s) (.attempted x) = State.attempted x := by
  induction ys with
  | nil => rfl
  | cons y ys ih => simpa [invoke] using ih

def firstCommit (key : Nat) (db : Option Nat) := if db.isSome then db else some key

theorem repeat_create (original : Nat) (keys : List Nat) :
    keys.foldl (fun db k => firstCommit k db) (some original) = some original := by
  induction keys with
  | nil => rfl
  | cons k ks ih => simpa [firstCommit] using ih

def steps (gate : Bool) (remaining : Nat) :=
  if gate then remaining - 1 else remaining

theorem receipt_precedes_resolution (k : Key) (v : Validation) (n : Nat)
    (advance : steps (canClose k v) n < n) :
    v.call = k ∧ v.delivered = true ∧ v.persisted = true := by
  cases h : canClose k v with
  | false => simp [steps,h] at advance
  | true =>
    obtain ⟨a,_,_,d,_,f⟩ := (sound k v).mp h
    exact ⟨a,f,d⟩

def consume (origin : Nat) (openRoots : List Nat) :=
  openRoots.filter (fun root => decide (root ≠ origin))

theorem fixture_not_the_original (fixture : Nat) (roots : List Nat) (separate : fixture ∉ roots) :
    consume fixture roots = roots := by
  induction roots with
  | nil => rfl
  | cons x xs ih =>
    simp at separate
    have h : x ≠ fixture := Ne.symm separate.1
    simp [consume] at ih ⊢
    simp [h]
    exact ih separate.2

theorem exact_goal_only (a b c d : Nat) (remaining : a ≠ b ∧ a ≠ c ∧ a ≠ d) :
    consume a [a,b,c,d] = [b,c,d] := by
  simp [consume,Ne.symm remaining.1,Ne.symm remaining.2.1,Ne.symm remaining.2.2]

structure Outbox where
  queued : Nat
  attempted : Nat
  delivered : Nat
  business : Bool
  deriving DecidableEq

def valid (b : Outbox) := b.delivered ≤ b.attempted
def due (b : Outbox) (eligible : Bool) := b.business && eligible

theorem queued_not_delivered :
    ∃ b : Outbox, valid b ∧ b.queued = 2 ∧ b.delivered = 0 ∧ due b true = false := by
  exact ⟨⟨2,0,0,false⟩,Nat.le_refl _,rfl,rfl,rfl⟩

theorem no_attempt_no_delivery (b : Outbox) (ok : valid b) (none : b.attempted = 0) :
    b.delivered = 0 := Nat.eq_zero_of_le_zero (none ▸ ok)

theorem no_business_due (b : Outbox) (test : b.business = false) (eligible : Bool) :
    due b eligible = false := by simp [due,test]

def visible (canRead applied : Bool) : Option Bool := if canRead then some applied else none
def permitted (canRead canWrite applied : Bool) :=
  canWrite && (visible canRead applied == some false)

theorem authority_loss_not_absence (applied : Bool) :
    visible false applied = none ∧ permitted false true applied = false := by
  simp [permitted,visible]

theorem old_effect_after_write_loss :
    visible true true = some true ∧ permitted true false true = false := by decide

theorem operation_iff (r w p : Bool) :
    permitted r w p = true ↔ r = true ∧ w = true ∧ p = false := by
  cases r <;> cases w <;> cases p <;> decide

end Obligation.Dispatch
