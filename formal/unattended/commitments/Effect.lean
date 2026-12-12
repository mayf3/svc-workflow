import Routing

/-!
One slot in the external receiver, indexed by a stable original operation.
This is a conditional contract for an effectful endpoint. A local receipt
table cannot make its writes atomic with the external effect. At the receiver
the fence and insert, the effect, and recording the binding must linearize
together. The old immutable slot outlives a change of writer or local code.
-/
set_option autoImplicit false
namespace Effect
open Duty

/-- No progress deadline can repair missing observations. Up to that deadline
the blind writer has the same observations in both possible histories. -/
theorem blind_impossible (sends : Nat) :
    ¬ ((0 + sends = 1) ∧ (1 + sends = 1)) := by omega

theorem blind_at_every_deadline (attempts : Nat → Nat) (n : Nat) :
    ∃ initial : Nat, initial ≤ 1 ∧ initial + attempts n ≠ 1 := by
  by_cases h : attempts n = 1
  · exact ⟨1,Nat.le_refl _,by omega⟩
  · exact ⟨0,by omega,by omega⟩

/-- Two old negative snapshots are compatible with a late successful delivery. -/
theorem two_negatives_allow_duplicate :
    let negative := fun count : Nat => decide (count = 0)
    let send := fun snap count => if negative snap then count+1 else count
    negative 0 = true ∧ send 0 (send 0 0) = 2 := ⟨rfl,rfl⟩

structure Slot where
  applied : Option Scope
  count : Nat
  deriving DecidableEq, Repr

def empty : Slot := ⟨none,0⟩

structure Request where
  expected : Holder
  live : Holder
  atTime : Nat
  permission : Mandate
  negative : Support
  /-- Receiver validates that the other writer cannot apply under a stale epoch. -/
  fenced : Bool

def ready (key : Nat) (a : Request) :=
  decide (a.expected = a.live ∧ a.live.scope.operation = key) &&
    retry a.live.scope a.atTime a.permission a.negative a.fenced

def commit (key : Nat) (x : Slot) (a : Request) :=
  if ready key a && x.applied.isNone then ⟨some a.live.scope,x.count+1⟩ else x

theorem stale_fails (key : Nat) (x : Slot) (a : Request)
    (stale : a.expected.epoch ≠ a.live.epoch) : commit key x a = x := by
  have ne : a.expected ≠ a.live := fun e => stale (congrArg Holder.epoch e)
  simp [commit,ready,ne]

theorem current_authority (key : Nat) (x : Slot) (a : Request)
    (changed : commit key x a ≠ x) :
    x.applied = none ∧ a.expected = a.live ∧ a.live.scope.operation = key ∧
    allowed a.live.scope a.atTime a.permission = true ∧ a.fenced = true ∧
    observed a.live.scope a.negative = some false := by
  unfold commit at changed
  split at changed
  · rename_i ok
    simp [ready,retry] at ok
    exact ⟨ok.2,ok.1.1.1,ok.1.1.2,ok.1.2.1.1,ok.1.2.1.2,ok.1.2.2⟩
  · contradiction

def execute (key : Nat) (x : Slot) (xs : List Request) := xs.foldl (commit key) x

theorem preserved (key : Nat) (x : Slot) (s : Scope) (xs : List Request)
    (full : x.applied = some s) : execute key x xs = x := by
  induction xs with
  | nil => rfl
  | cons a l ih =>
    have h : commit key x a = x := by simp [commit,full]
    unfold execute at *
    rw [List.foldl_cons,h,ih]

theorem first_success (key : Nat) (a : Request) (xs : List Request)
    (ok : ready key a = true) :
    execute key empty (a :: xs) = ⟨some a.live.scope,1⟩ := by
  have h : commit key empty a = ⟨some a.live.scope,1⟩ := by simp [commit,ok,empty]
  unfold execute
  rw [List.foldl_cons,h]
  exact preserved key _ a.live.scope xs rfl

/-- Sufficient as well as necessary. A message lost before arrival is not
part of xs. readbacks and lost responses cannot erase an external effect. -/
theorem exact_count (key : Nat) (xs : List Request) :
    (execute key empty xs).count = if xs.any (ready key) then 1 else 0 := by
  induction xs with
  | nil => rfl
  | cons a l ih =>
    cases h : ready key a with
    | true => rw [first_success key a l h]; simp [h]
    | false =>
      have no : commit key empty a = empty := by simp [commit,h]
      unfold execute at *
      rw [List.foldl_cons,no,ih]
      simp [h]

theorem at_most_once (key : Nat) (xs : List Request) :
    (execute key empty xs).count ≤ 1 := by
  rw [exact_count]
  split <;> omega

/-- A different revision reusing a key cannot inherit this receipt. -/
def lookup (s : Scope) (available : Bool) (x : Slot) : Option Bool :=
  if !available then none else
    match x.applied with
    | none => some false
    | some t => if s = t then some true else none

theorem loss_or_collision (s t : Scope) (ne : s ≠ t) :
    lookup s false empty = none ∧ lookup s true ⟨some t,1⟩ = none := by
  simp [lookup,ne]

theorem recovered_after_loss (key : Nat) (a : Request) (xs : List Request)
    (ok : ready key a = true) :
    let x := execute key empty (a::xs)
    lookup a.live.scope false x = none ∧ lookup a.live.scope true x = some true ∧
    x.count = 1 := by
  rw [first_success key a xs ok]
  simp [lookup]

/-- Rotating the external operation key for the same goal discards the bound. -/
theorem separate_slots (i j : Nat) (a b : Request)
    (one : ready i a = true) (two : ready j b = true)
    (distinct : i ≠ j) :
    i ≠ j ∧ (execute i empty [a]).count + (execute j empty [b]).count = 2 := by
  rw [first_success i _ _ one, first_success j _ _ two]
  exact ⟨distinct,rfl⟩

end Effect
