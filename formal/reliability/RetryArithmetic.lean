import Std

namespace SvcWorkflow.Reliability.RetryArithmetic

def i32Min : Int := -2147483648
def i32Max : Int := 2147483647
def i64Min : Int := -9223372036854775808
def i64Max : Int := 9223372036854775807
def InI32 (a : Int) : Prop := i32Min ≤ a ∧ a ≤ i32Max
def widenedIncrement (a : Int) : Int := a + 1
def nextCounter (a : Int) : Int := min (widenedIncrement a) i32Max
def clampedExponent (a : Int) : Int := min (max (widenedIncrement a) 0) 10
def exponent (a : Int) : Nat := (clampedExponent a).toNat
def delay (a : Int) : Nat := min (2 ^ exponent a) 600
def capReached (a cap : Int) : Prop := cap ≤ widenedIncrement a

theorem full_i32_increment_fits_i64 (a : Int) (h : InI32 a) :
    i64Min ≤ widenedIncrement a ∧ widenedIncrement a ≤ i64Max := by
  simp only [InI32, i32Min, i32Max, i64Min, i64Max, widenedIncrement] at *
  omega

theorem full_i32_counter_remains_representable (a : Int) (h : InI32 a) :
    InI32 (nextCounter a) := by
  simp only [InI32, nextCounter, widenedIncrement, i32Min, i32Max, Int.min_def] at *
  split <;> omega

theorem counter_is_monotone (a : Int) (h : InI32 a) : a ≤ nextCounter a := by
  simp only [InI32, nextCounter, widenedIncrement, i32Max, Int.min_def] at *
  split <;> omega

theorem unsaturated_increment_is_exact (a : Int) (h : a < i32Max) :
    nextCounter a = a + 1 := by
  simp only [nextCounter, widenedIncrement, i32Max, Int.min_def] at *
  split <;> omega

theorem maximum_counter_saturates : nextCounter i32Max = i32Max := by decide

theorem maximum_counter_is_not_exact_unbounded_count :
    nextCounter i32Max < widenedIncrement i32Max := by decide

theorem clamped_exponent_is_nonnegative_and_at_most_ten (a : Int) :
    0 ≤ clampedExponent a ∧ clampedExponent a ≤ 10 := by
  simp only [clampedExponent, widenedIncrement, Int.min_def, Int.max_def]
  split <;> split <;> omega

theorem exponent_is_bounded_for_all_integers (a : Int) : exponent a ≤ 10 := by
  simp only [exponent, clampedExponent, widenedIncrement, Int.min_def, Int.max_def]
  split <;> split <;> omega

theorem power_is_bounded_before_delay_clamp (a : Int) :
    1 ≤ 2 ^ exponent a ∧ 2 ^ exponent a ≤ 1024 := by
  constructor
  · have h := Nat.pow_le_pow_right (n := 2) (by decide) (Nat.zero_le (exponent a))
    simpa using h
  · have h := Nat.pow_le_pow_right (n := 2) (by decide) (exponent_is_bounded_for_all_integers a)
    simpa using h

theorem delay_is_positive_and_capped (a : Int) : 1 ≤ delay a ∧ delay a ≤ 600 := by
  have h := power_is_bounded_before_delay_clamp a
  simp only [delay]
  omega

theorem negative_legacy_counter_uses_one_second (a : Int) (h : a < 0) : delay a = 1 := by
  have he : exponent a = 0 := by
    simp only [exponent, clampedExponent, widenedIncrement, Int.min_def, Int.max_def]
    split <;> split <;> omega
  simp [delay, he]
  decide

theorem capped_from_ninth_prior_attempt (a : Int) (h : 9 ≤ a) : delay a = 600 := by
  have he : exponent a = 10 := by
    simp only [exponent, clampedExponent, widenedIncrement, Int.min_def, Int.max_def]
    split <;> split <;> omega
  simp [delay, he]
  decide

theorem below_cap_exponent_is_exact (a : Int) (lo : 0 ≤ a) (hi : a ≤ 8) :
    exponent a = (a + 1).toNat := by
  simp only [exponent, clampedExponent, widenedIncrement, Int.min_def, Int.max_def]
  split <;> split <;> omega

theorem nonnegative_delay_matches_capped_exponential (a : Int) (h : 0 ≤ a) :
    delay a = min (2 ^ (a + 1).toNat) 600 := by
  by_cases small : a ≤ 8
  · rw [delay, below_cap_exponent_is_exact a h small]
  · have big : 9 ≤ a := by omega
    have hexp : 10 ≤ (a + 1).toNat := by omega
    have hp := Nat.pow_le_pow_right (n := 2) (by decide) hexp
    have h600 : 600 ≤ 2 ^ (a + 1).toNat := by
      have h1024 : 1024 ≤ 2 ^ (a + 1).toNat := by simpa using hp
      omega
    rw [capped_from_ninth_prior_attempt a big, Nat.min_eq_right h600]

theorem saturation_preserves_every_representable_cap (a cap : Int) (hcap : cap ≤ i32Max) :
    capReached a cap ↔ cap ≤ nextCounter a := by
  simp only [capReached, nextCounter, widenedIncrement, Int.min_def] at *
  split <;> omega

theorem maximum_counter_reaches_every_representable_cap (cap : Int) (h : cap ≤ i32Max) :
    capReached i32Max cap := by
  simp only [capReached, widenedIncrement, i32Max] at *
  omega

theorem full_domain_boundary_vectors :
    (nextCounter i32Min, delay i32Min) = (-2147483647, 1) ∧
    (nextCounter (-2), delay (-2)) = (-1, 1) ∧
    (nextCounter (-1), delay (-1)) = (0, 1) ∧
    (nextCounter 0, delay 0) = (1, 2) ∧
    (nextCounter 8, delay 8) = (9, 512) ∧
    (nextCounter 9, delay 9) = (10, 600) ∧
    (nextCounter 1023, delay 1023) = (1024, 600) ∧
    (nextCounter (i32Max - 1), delay (i32Max - 1)) = (i32Max, 600) ∧
    (nextCounter i32Max, delay i32Max) = (i32Max, 600) := by decide

end SvcWorkflow.Reliability.RetryArithmetic
