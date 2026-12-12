import Std

/- This is the restricted, no-timeout-override run in the test fixture.
   All history entries occur at the same simulated tick. The duration is
   derived from the pinned admission rule, never from either captured row. -/
set_option autoImplicit false
namespace Obligation.Timing

structure Evidence where
  schema : Nat
  deadline : Nat
  reserved : Nat
  history : List Nat
  deriving DecidableEq

def expected (tick budget : Nat) : Evidence :=
  ⟨3, tick + budget, tick + budget, [tick, tick, tick]⟩

def valid (tick budget : Nat) (e : Evidence) :=
  decide (0 < budget ∧ e = expected tick budget)

def paired (tick : Nat) (e : Evidence) :=
  decide (e.schema = 3 ∧ e.deadline = e.reserved ∧ tick < e.deadline)

theorem unique (t b : Nat) (x y : Evidence)
    (hx : valid t b x) (hy : valid t b y) : x = y := by
  simp only [valid, decide_eq_true_eq] at hx hy
  exact hx.2.trans hy.2.symm

theorem schema {t b : Nat} {r : Evidence} (h : valid t b r) : r.schema = 3 := by
  simp [valid] at h
  rw [h.2]
  rfl

theorem history {t b : Nat} {r : Evidence} (h : valid t b r) :
    r.history.length = 3 ∧ ∀ k ∈ r.history, k = t := by
  simp only [valid, decide_eq_true_eq] at h
  simp [h.2, expected]

theorem deadline {t b : Nat} {r : Evidence} (h : valid t b r) :
    r.deadline = t + b ∧ r.reserved = t + b ∧ t < r.deadline := by
  simp only [valid, decide_eq_true_eq] at h
  simp [h.2, expected, h.1]

theorem forward {t b : Nat} {r : Evidence} (h : valid t b r) :
    paired t r = true := by
  obtain ⟨d, a, f⟩ := deadline h
  exact decide_eq_true ⟨schema h, d.trans a.symm, f⟩

theorem two_fields_can_drift (t b : Nat) :
    ∃ e, paired t e = true ∧ valid t b e = false ∧
      e.history = (expected t b).history := by
  refine ⟨expected t (b + 1), ?_⟩
  simp [valid, paired, expected]

theorem history_only_change (t b : Nat) (p : b > 0) :
    ∃ e, paired t e = true ∧ valid t b e = false ∧
      e.deadline = t + b ∧ e.history.length = 3 := by
  refine ⟨⟨3, t + b, t + b, [t,t+1,t]⟩, ?_⟩
  simp [valid, paired, expected, p]

theorem budget_identified {t a b : Nat} {r : Evidence} (x : valid t a r)
    (y : valid t b r) : a = b :=
  Nat.add_left_cancel ((deadline x).1.symm.trans (deadline y).1)

theorem tick_identified {t u a b : Nat} {r : Evidence} (x : valid t a r)
    (y : valid u b r) : t = u := by
  simp only [valid, decide_eq_true_eq] at x y
  have e := x.2.symm.trans y.2
  simpa [expected] using congrArg (fun z => z.history.head?) e

theorem zero_budget (t : Nat) (e : Evidence) : valid t 0 e = false := by
  simp [valid]

end Obligation.Timing
