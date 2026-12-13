import Work

/- Projection of the first two failed, structurally different R3 outputs.
   This file documents the post-run counterexample and is never readable by
   the writer. Public diagnostics neither certify nor identify a program. -/
set_option autoImplicit false
namespace Observation

abbrev Program := Nat → Nat → Nat → Nat → Nat

def first (a b c d : Nat) := max (max (a+c) (b+d)) (b+c+d)
def next (a b c d : Nat) := max (b+c) a + d

def publicView (p : Program) := (p 10 11 12 13,p 9 40 10 11,p 19 12 17 14)

theorem samePublicError :
    publicView first = (36,61,43) ∧ publicView first = publicView next ∧
    publicView Work.finish = (35,51,50) := by decide

theorem differentElsewhere :
    first 3 1 1 2 = 4 ∧ next 3 1 1 2 = 5 ∧ Work.finish 3 1 1 2 = 6 := by decide

theorem distinct : first ≠ next := by
  intro h
  have e := congrArg (fun p : Program => p 3 1 1 2) h
  exact (by decide : first 3 1 1 2 ≠ next 3 1 1 2) e

theorem sameOnRegion (a b c d : Nat) (h : a ≤ b + min c d) :
    first a b c d = next a b c d := by
  unfold first next
  omega

theorem exactRegion (a b c d : Nat) :
    first a b c d = next a b c d ↔ a ≤ b + min c d ∨ c = d := by
  unfold first next
  omega

theorem cannotIdentify :
    ¬ ∃ classify : Nat × Nat × Nat → Bool,
      classify (publicView first) = true ∧ classify (publicView next) = false := by
  rintro ⟨classify,h1,h2⟩
  rw [samePublicError.2.1, h2] at h1
  contradiction

/-- A switch is allowed only with a live common mandate and budget. The
    entitlement cannot be inferred from repeated observations of failure. -/
inductive Action where
  | base | alternate | pending
deriving DecidableEq

def route (active alternate : Bool) (spent : Nat) :=
  if !active || decide (4 ≤ spent) then Action.pending
  else if spent < 2 then Action.base
  else if alternate then Action.alternate else Action.pending

theorem cannotRenew (live alt : Bool) (n : Nat) (h : 4 ≤ n) :
    route live alt n = .pending := by simp [route,h]

theorem revoked (alt : Bool) (n : Nat) :
    route false alt n = .pending := by simp [route]

theorem switchCondition (live alt : Bool) (n : Nat) :
    route live alt n = .alternate ↔ live = true ∧ alt = true ∧ 2 ≤ n ∧ n < 4 := by
  by_cases h : 4 ≤ n
  · rw [cannotRenew live alt n h]
    simp [Nat.not_lt_of_le h]
  · by_cases low : n < 2
    · cases live <;> cases alt <;> simp [route,h,low,Nat.not_le_of_lt low]
    · cases live <;> cases alt <;> simp [route,h,low, Nat.le_of_not_lt low, Nat.lt_of_not_ge h]

theorem progressCosts (active alt : Bool) (n : Nat)
    (h : route active alt n ≠ .pending) :
    4-(n+1) < 4-n := by
  by_cases e : 4 ≤ n
  · exact False.elim (h (cannotRenew active alt n e))
  · omega

/-- The two families are distinct at all points outside the agreement region. -/
def coded (n : Nat) :=
  let u := Work.row n first
  let v := Work.row n next
  let w := Work.row n Work.finish
  (decide (u = v)).toNat + 2*(decide (u = w)).toNat + 4*(decide (v = w)).toNat

def policy (k : Nat) :=
  match route (decide (k%2 = 1)) (decide (k/2%2 = 1)) (k/4) with
  | .pending => 0
  | .base => 1
  | .alternate => 2

end Observation
