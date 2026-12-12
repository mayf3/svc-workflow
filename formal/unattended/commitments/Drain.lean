import Agent.Progress

/-!
Discrete windows. New work arrives before useful service. Every quantity has the
same unit. While blocked, possible service for that work may be zero. Neither
process uptime nor an issued API call is counted as useful service.
-/
set_option autoImplicit false
namespace Drain

abbrev Series := Nat → Nat

def total (x : Series) : Nat → Nat
  | 0 => 0
  | n+1 => total x n + x n

def Law (q a s : Series) := ∀ n, q (n+1) = q n + a n - s n
def Busy (q : Series) (n : Nat) := ∀ i, i ≤ n → 0 < q i
def EmptyBy (q : Series) (n : Nat) := ∃ i, i ≤ n ∧ q i = 0

theorem balance_lower {q a s : Series} (law : Law q a s) (n : Nat) :
    q 0 + total a n ≤ q n + total s n := by
  induction n with
  | zero => simp [total]
  | succ i ih =>
    simp only [total]
    have := law i
    omega

theorem busy_balance {q a s : Series} (law : Law q a s)
    {n : Nat} (busy : Busy q n) : q n + total s n = q 0 + total a n := by
  induction n with
  | zero => simp [total]
  | succ i ih =>
    have before := ih (fun j hj => busy j (by omega))
    have positive := busy _ (Nat.le_refl _)
    have step := law i
    simp only [total]
    omega

/-- The first empty window is exactly a crossing of cumulative supply and
demand. Capacity wasted in an earlier idle window is not bankable. -/
theorem empty_iff {q a s : Series} (law : Law q a s) (n : Nat) :
    EmptyBy q n ↔ ∃ t, t ≤ n ∧ q 0 + total a t ≤ total s t := by
  constructor
  · rintro ⟨t, ht, hz⟩
    exact ⟨t, ht, by have := balance_lower law t; omega⟩
  · rintro ⟨t, ht, covers⟩
    apply Classical.byContradiction; intro no
    have busy : Busy q t := by
      intro i hi
      apply Classical.byContradiction; intro h
      exact no ⟨i, by omega, by omega⟩
    have balance := busy_balance law busy
    have := busy t (Nat.le_refl _)
    omega

/-- A burst allowance and service deficit include startup and bounded outages.
The bounds are only required on the branch on which no earlier zero occurred. -/
theorem clearance {q a s : Series} (law : Law q a s)
    (n incoming rate burst loss : Nat)
    (arrivals : Busy q n → total a n ≤ n * incoming + burst)
    (service : Busy q n → n * rate ≤ total s n + loss)
    (funded : q 0 + burst + loss + n * incoming ≤ n * rate) :
    EmptyBy q n := by
  apply Classical.byContradiction; intro h
  have busy : Busy q n := by
    intro i hi
    apply Classical.byContradiction; intro h'
    exact h ⟨i, hi, by omega⟩
  have ha := arrivals busy
  have hs := service busy
  exact h ((empty_iff law n).mpr ⟨n, Nat.le_refl _, by omega⟩)

theorem elapsed {q clock : Series} {n : Nat}
    (hit : EmptyBy q n) (cost : Nat)
    (step : ∀ i, clock (i+1) ≤ clock i + cost) :
    ∃ t, t ≤ n ∧ q t = 0 ∧ clock t ≤ clock 0 + n * cost := by
  obtain ⟨t, ht, hz⟩ := hit
  have clockBound := Agent.Progress.clock_limit clock cost step t
  have := Nat.mul_le_mul_right cost ht
  exact ⟨t, ht, hz, by omega⟩

theorem persistent_iff {q a s : Series} (law : Law q a s)
    {t : Nat} (empty : q t = 0) :
    (∀ i, t ≤ i → q i = 0) ↔ (∀ i, t ≤ i → a i ≤ s i) := by
  constructor
  · intro h i hi
    have zero := h (i+1) (by omega)
    have := law i
    omega
  · intro h i hi
    induction hi with
    | refl => exact empty
    | @step j hj ih =>
      have hjlaw := law j
      have cap := h j hj
      rw [hjlaw,ih,Nat.zero_add]
      exact Nat.sub_eq_zero_of_le cap

theorem positive_forever {q a s : Series} (law : Law q a s)
    (nonempty : 0 < q 0) (load : ∀ i, s i ≤ a i) : ∀ i, 0 < q i := by
  intro i
  induction i with
  | zero => exact nonempty
  | succ j ih =>
    have hjlaw := law j
    have := load j
    omega

theorem observation_only (k : Nat) :
    Law (fun _ => k) (fun _ => 0) (fun _ => 0) := by
  intro n
  simp

theorem full_service_still_busy :
    ∃ q a s, Law q a s ∧ (∀ i, 0 < s i) ∧ (∀ n, ¬ EmptyBy q n) := by
  refine ⟨fun _ => 4, fun _ => 1, fun _ => 1, fun _ => rfl, fun _ => Nat.zero_lt_succ _, ?_⟩
  simp [EmptyBy]

theorem idle_capacity_expires :
    ∃ q a s, Law q a s ∧ q 0 = 1 ∧ q 1 = 0 ∧ 0 < q 2 ∧
      q 0 + total a 2 < total s 2 := by
  let q := fun i : Nat => if i = 0 then 1 else i-1
  let a := fun i : Nat => if i = 0 then 0 else 2
  let s := fun i : Nat => if i = 0 then 5 else 1
  refine ⟨q,a,s,?_,by decide +revert,by decide +revert,by decide +revert,by decide +revert⟩
  intro i
  simp [q,a,s]
  split <;> omega

end Drain
