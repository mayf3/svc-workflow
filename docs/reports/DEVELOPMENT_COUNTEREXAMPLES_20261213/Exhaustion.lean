import Kits
import Failover

/- Recorded failure DF-1213, using only formulas from the closed trial.
   An observed change of supplier does not imply semantic adequacy. -/
set_option autoImplicit false
namespace Exhaustion

def second (a b c d : Nat) := min (min a d) (min b c)
def fourth (a b c d : Nat) := max ((a + d) * b) c
def wanted (a b c d : Nat) := Kits.total a d b c

theorem under (a b c d : Nat) (hb : 0 < b) (hc : 0 < c) : second a b c d < wanted a b c d := by
  unfold second wanted Kits.total
  omega

theorem lower (a b c d : Nat) (ha : 0 < a) (hb : 0 < b) (hd : 0 < d) :
    a+d + 2*(b-1) ≤ fourth a b c d := by
  have h := Nat.mul_le_mul_right (b-1) (show 2 ≤ a+d by omega)
  have e : (a+d)*(b-1) + (a+d) = (a+d)*b := by
    rw [← Nat.mul_succ, show (b-1).succ = b by omega]
  unfold fourth
  omega

theorem over (a b c d : Nat) (ha : 0 < a) (hb : 0 < b) (hd : 0 < d) :
    wanted a b c d ≤ fourth a b c d := by
  have h := lower a b c d ha hb hd
  unfold wanted Kits.total
  omega

theorem coincidence (a b c d : Nat) (ha : 0 < a) (hb : 0 < b) (hc : 0 < c) (hd : 0 < d) :
    fourth a b c d = wanted a b c d ↔
      a = 1 ∧ b = 1 ∧ (c = 1 ∨ c = 2) ∧ d = 1 := by
  constructor
  · have h := lower a b c d ha hb hd
    have k : c ≤ fourth a b c d  := Nat.le_max_right _ _
    unfold wanted Kits.total
    omega
  · rintro ⟨rfl,rfl,h,rfl⟩
    rcases h with rfl|rfl <;> rfl

theorem notARepair : fourth 1 1 1 1 = wanted 1 1 1 1 ∧
    fourth 2 1 1 1 ≠ wanted 2 1 1 1 := by decide

theorem witnessedSwitchFails :
    Observation.route true true 2 = .alternate ∧
    Failover.success 4 [.reject,.reject,.reject,.reject] = false ∧
    Observation.route true true 4 = .pending := by decide

def coded (i : Nat) :=
  let y := Work.row i wanted
  (decide (Work.row i second = y)).toNat + 2*(decide (Work.row i fourth = y)).toNat

end Exhaustion
