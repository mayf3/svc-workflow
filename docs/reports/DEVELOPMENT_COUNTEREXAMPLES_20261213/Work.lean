import Std

/- Synthetic contract semantics. Mathematical obligations are independent
   of the native identity. An authorized delivery needs both. This file
   is never visible in the writer process. -/
set_option autoImplicit false
namespace Work

def sites (width : Nat) : Nat → Nat
  | 0 => 0
  | h+1 => sites width h + width

theorem countByRows (h w : Nat) : sites w h = h*w := by
  induction h with
  | zero => simp [sites]
  | succ h ih => simp [sites,ih,Nat.succ_mul]

def cells (a b c d : Nat) := sites b a + sites d c

theorem independentSum (a b c d : Nat) :
    cells a b c d = a*b+c*d := by simp [cells,countByRows]

/-- Two tasks start immediately. C and D may be deliberately delayed.
    No contention between ready operations. -/
def feasible (a b c d t : Nat) : Prop :=
  ∃ startC startD, a ≤ startC ∧ startC+c ≤ startD ∧ b ≤ startD ∧ startD+d ≤ t

def finish (a b c d : Nat) := max (a+c) b + d

theorem earliest (a b c d t : Nat) :
    feasible a b c d t ↔ finish a b c d ≤ t := by
  unfold finish
  constructor
  · rintro ⟨s,u,h1,h2,h3,h4⟩
    omega
  · intro h
    exact ⟨a,max (a+c) b,by omega,by omega,by omega,h⟩

theorem attained (a b c d : Nat) :
    feasible a b c d (finish a b c d) := (earliest ..).mpr (Nat.le_refl _)

theorem unsoundSerial (a b c d : Nat) (ha : 0 < a) (hb : 0 < b) :
    finish a b c d < a+b+c+d := by unfold finish; omega

theorem ignoresPrecedence (a b c d : Nat) (ha : 0 < a) (hb : b ≤ c) :
    ¬ feasible a b c d (max b c + d) := by
  rw [earliest]
  unfold finish
  omega

def accepted (f : Nat → Nat → Nat → Nat → Nat) (a b c d result : Nat) :=
  decide (f a b c d = result)

theorem incompatibleResults :
    ¬ ∃ result, accepted cells 2 2 2 2 result = true ∧
                accepted finish 2 2 2 2 result = true := by
  rintro ⟨r,h,k⟩
  have a : 8 = r := of_decide_eq_true h
  have b : 6 = r := of_decide_eq_true k
  omega

/-- One coincidentally matching receipt does not identify which task was solved. -/
theorem accidentalAgreement :
    cells 1 1 1 1 ≠ finish 1 1 1 1 ∧ cells 1 2 2 1 = finish 1 2 2 1 := by decide

theorem missingWork {I P : Type} (legacy : P → List (I × Option Nat))
    (h : ∀ p item, item ∈ legacy p → item.2 = none)
    (id : I) (result : Nat) (p : P) :
    legacy p ≠ [(id,some result)] := by
  intro e
  have absent := h p (id,some result) (by simp [e])
  contradiction

def row (i : Nat) (f : Nat → Nat → Nat → Nat → Nat) :=
  f (i/512%8+1) (i/64%8+1) (i/8%8+1) (i%8+1)

def answers (i : Nat) := row i cells * 100 + row i finish

theorem boundedFinish (a b c d : Nat) (ha : a ≤ 8) (hb : b ≤ 8) (hc : c ≤ 8)
    (hd : d ≤ 8) : finish a b c d ≤ 24 := by unfold finish; omega

theorem noCarry (x y : Nat) (h : y < 100) :
    (100*x+y)/100 = x ∧ (100*x+y)%100 = y := by omega

end Work
