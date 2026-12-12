import Cohort
import Worker
import Routes

/-!
Two ways to establish a deadline. The first uses independently bounded
per-step search and commitment for a fixed cohort. The second allows bursts
and lost capacity. Neither derives a rate from throughput of observations.
-/
set_option autoImplicit false
namespace Horizon
open Cohort Duty Agent.Progress

/-- The monitor persists the frontier. The proposal order is arbitrary.
The last clause is an external executor contract for committing a tested
action including the time to recheck and account for newly discovered work. -/
def Coverage (q : Drain.Series) (size gap settle : Nat) : Prop :=
  ∀ i, 0 < q i →
    ∃ (ok : Nat → Bool) (x : Nat → Scan Nat),
      (x 0).pending.length ≤ size ∧ Run ok x ∧ BoundedService ok x gap ∧
      (x 0).found = false ∧ (∃ c ∈ (x 0).pending, ok c = true) ∧
      ∀ j, (x j).pending = [] → (x j).found = true →
        ∃ t, i < t ∧ t ≤ i+j+settle ∧ q t < q i

theorem search_to_drop {q : Drain.Series} {size gap settle : Nat}
    (cover : Coverage q size gap settle) :
    Agent.Stopping.BoundedDrop q (size*gap + settle) := by
  intro i positive
  obtain ⟨ok,x,count,run,fair,fresh,hit,effect⟩ := cover i positive
  obtain ⟨j,bound,empty,seen⟩ := bounded_search run fair fresh
  obtain ⟨t,lo,hi,drop⟩ := effect j empty (seen.mpr hit)
  have cost := Nat.mul_le_mul_right gap count
  exact ⟨t,lo,by omega,drop⟩

theorem fixed_cohort {ss : List Scope} {x : Nat → Ledger} {size gap settle : Nat}
    (cover : Coverage (series ss x) size gap settle)
    (clock : Drain.Series) (cost : Nat) (step : ∀ i, clock (i+1) ≤ clock i + cost) :
    let bound := debt (x 0) ss * (size * gap + settle)
    ∃ t, t ≤ bound ∧ AllAt ss x t ∧ clock t ≤ clock 0 + bound * cost := by
  let q := series ss x
  let b := q 0 * (size * gap + settle)
  have hit : Drain.EmptyBy q b :=
    Agent.Stopping.deadline q _ (search_to_drop cover) b (Nat.le_refl _)
  obtain ⟨t,lim,z,wall⟩ := Drain.elapsed hit cost step
  exact ⟨t,lim,(zero_iff _ _).mp z,wall⟩

theorem burst_cohort {ss : List Scope} {x : Nat → Ledger}
    {a s clock : Drain.Series} (law : Drain.Law (series ss x) a s)
    (n incoming rate burst loss cost : Nat)
    (arrivals : Drain.Busy (series ss x) n → Drain.total a n ≤ n * incoming + burst)
    (capacity : Drain.Busy (series ss x) n → n * rate ≤ Drain.total s n + loss)
    (funded : debt (x 0) ss + burst + loss + n * incoming ≤ n * rate)
    (step : ∀ i, clock (i+1) ≤ clock i + cost) :
    ∃ t, t ≤ n ∧ AllAt ss x t ∧ clock t ≤ clock 0 + n * cost := by
  have hit := Drain.clearance law n incoming rate burst loss arrivals capacity funded
  obtain ⟨t,lim,z,wall⟩ := Drain.elapsed hit cost step
  exact ⟨t,lim,(zero_iff _ _).mp z,wall⟩

theorem blocked_refutes_coverage (ss : List Scope) (x : Nat → Ledger)
    (k : Scope) (registered : k ∈ ss) (blocked : ∀ t, done k (x t) = false)
    (size gap settle : Nat) : ¬ Coverage (series ss x) size gap settle := by
  intro cover
  obtain ⟨t,_,all,_⟩ := fixed_cohort cover (fun i => i) 1 (fun _ => Nat.le_refl _)
  exact cannot_clear_blocked ss x k registered blocked t all

/-- Arrival and service counts are required in the same units as the debt
function. A parity observation such as an increasing epoch alone cannot
certify either the accounting equation or an effective capacity. -/
theorem constant_debt_with_activity (k : Nat) (nonzero : 0 < k) :
    ∃ (q : Drain.Series) (x : Nat → Worker.Row),
      Drain.Law q (fun _ => 0) (fun _ => 0) ∧
      (∀ i, q i = k ∧ (x i).epoch = i ∧ (x i).effect = none) ∧
      ∀ n, ¬ Drain.EmptyBy q n := by
  refine ⟨fun _ => k, Worker.repeatExpiry false, Drain.observation_only k, ?_, ?_⟩
  · intro i
    have h := Worker.churn i
    exact ⟨rfl,h.1,h.2.2.2⟩
  · rintro n ⟨i,_,hi⟩
    exact Nat.ne_of_gt nonzero hi

/-- Four distinct, open cases. The optional publication suffix of the article
is outside the goal of merely reaching its draft-review boundary. -/
theorem before_review {a b c d u v w x : Nat}
    (ha : Route.Ordinary Routes.repairG 1 3 a u)
    (hb : Route.Ordinary Routes.reviewG 2 6 b v)
    (hc : Route.Ordinary Routes.distributionG 1 5 c w)
    (hd : Route.Ordinary Routes.distributionG 1 5 d x) :
    12 ≤ a+b+c+d ∧ 16 ≤ a+b+c+d+u+v+w+x := by
  have pa := Route.resolved_bound Routes.repair_distance ha
  have pb := Route.resolved_bound Routes.review_distance hb
  have pc := Route.resolved_bound Routes.distribution_distance hc
  have pd := Route.resolved_bound Routes.distribution_distance hd
  omega

/-- If throughput is measured per window, both the total work and the
longest serial chain constrain any completion time. These are lower bounds. -/
theorem throughput_floor {a b c d u v w x : Nat}
    (ha : Route.Ordinary Routes.repairG 1 3 a u)
    (hb : Route.Ordinary Routes.articleG 2 10 b v)
    (hc : Route.Ordinary Routes.distributionG 1 5 c w)
    (hd : Route.Ordinary Routes.distributionG 1 5 d x)
    (windows parallelism : Nat)
    (totalCap : a+b+c+d+u+v+w+x ≤ windows*parallelism)
    (serial : b+v ≤ windows) :
    20 ≤ windows*parallelism ∧ 9 ≤ windows := by
  have h := Routes.cohort_lower ha hb hc hd
  have critical := Route.resolved_bound Routes.article_distance hb
  omega

end Horizon
