import Std
set_option autoImplicit false
namespace TimingEvidence

/- Relative to the preceding observed end, in the first eligible grid
   window of an enabled interval schedule with no retry and no blocking
   occurrence. "first" is the next grid mark. The prior activation and
   minimum gap must already be strictly behind this mark. In this window
   the current implementation rounds to a grid at or after now. -/
def projected (first period t : Nat) :=
  let rounded := if t ≤ first then first else first + period
  if t < period then max rounded period else rounded

def eligible (first period t : Nat) :=
  decide (first ≤ t ∧ period ≤ t)

theorem divergent (first period t : Nat)
    (short : first < period) (lo : period ≤ t) (hi : t < first+period) :
    eligible first period t = true ∧ t < projected first period t := by
  have a : ¬ t ≤ first := by omega
  have b : first ≤ t := by omega
  simp [eligible,projected,a,b,lo,Nat.not_lt.mpr lo,hi]

theorem earlyHold (first period t : Nat) (early : t < period) :
    eligible first period t = false := by simp [eligible,Nat.not_le.mpr early]

theorem equalCacheDifferentVerdict (first period : Nat) (p : 0 < first)
    (gap : first+1 < period) :
    projected first period (period-1) = projected first period period ∧
    eligible first period (period-1) = false ∧ eligible first period period = true := by
  have a : ¬ period-1 ≤ first := by omega
  have b : ¬ period ≤ first := by omega
  have c : period-1 < period := by omega
  have d : period ≤ first + period := by omega
  exact ⟨by simp [projected,a,b,c,Nat.max_eq_left d],
    earlyHold _ _ _ c,(divergent first period period (by omega) (by omega) (by omega)).1⟩

theorem observedParameters :
    projected 523384 1800000 0 = 1800000 ∧
    projected 523384 1800000 1294385 = 2323384 ∧
    eligible 523384 1800000 1294385 = false ∧
    projected 523384 1800000 1800000 = 2323384 ∧
    eligible 523384 1800000 1800000 = true := by decide

end TimingEvidence
