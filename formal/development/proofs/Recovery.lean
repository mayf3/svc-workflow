import Ranking

/- Abstract host contract, not a new service endpoint. Each tick is one
   fully checked return. An independent writer can be a specialist with a
   verified coverage guarantee on this task class. A weak proposal alone
   may always fail. Each failed upgrade spends one *persistent* failure
   allowance. Each successor preserves the same original obligation. -/
set_option autoImplicit false
namespace Recovery
open Strategy Ranking

inductive State where
  | requested (faults : Nat)
  | assigned (faults : Nat)
  | built (faults : Nat)
  | checked (faults : Nat)
  | restoring (faults : Nat)
  | loaded
  | resumed
  | delivered
  deriving DecidableEq, Repr

inductive Move where
  | checkedStep | advice
  deriving DecidableEq, Repr

def finish : State → Bool
  | .delivered => true
  | _ => false

def post : State → List State
  | .requested k => [.assigned k]
  | .assigned k => [.built k]
  | .built k => [.checked k]
  | .checked 0 => [.loaded]
  | .checked (k+1) => [.loaded,.restoring k]
  | .restoring k => [.assigned k]
  | .loaded => [.resumed]
  | .resumed => [.delivered]
  | .delivered => []

def cost : State → Nat
  | .requested k | .restoring k => 6 + 4*k
  | .assigned k => 5 + 4*k
  | .built k => 4 + 4*k
  | .checked k => 3 + 4*k
  | .loaded => 2
  | .resumed => 1
  | .delivered => 0

/-- Advice carries no new authority. The environment can decline to
    produce a result. The independent operation has its own eligibility. -/
def host (usable : State → Bool) : Game State Move where
  done := finish
  choices s := if usable s then [.advice,.checkedStep] else [.advice]
  after s a := match a with
    | .advice => if usable s then s :: post s else [s]
    | .checkedStep => post s

def full := host (fun _ => true)

theorem postNonempty (s : State) (h : finish s = false) : post s ≠ [] := by
  cases s <;> simp_all [finish,post]
  split <;> simp_all

theorem drop (s t : State) (h : t ∈ post s) : cost t < cost s := by
  cases s with
  | checked k =>
    cases k with
    | zero => simp [post] at h; subst t; decide
    | succ k =>
      simp [post] at h
      rcases h with rfl|rfl <;> simp [cost] <;> omega
  | _ => simp [post] at h <;> subst t <;> simp [cost] <;> omega

theorem witness (s : State) (h : post s ≠ []) :
    ∃ t ∈ post s, cost s ≤ cost t + 1 := by
  cases s with
  | checked k =>
    cases k with
    | zero => exact ⟨.loaded,by simp [post],by decide⟩
    | succ k => exact ⟨.restoring k,by simp [post],by simp [cost]; omega⟩
  | _ => simp_all [post,cost] <;> omega

theorem upper : decreases full cost := by
  intro s hs
  exact ⟨.checkedStep,⟨by simp [full,host],postNonempty s hs⟩,fun t ht => drop s t ht⟩

theorem lower : slow full cost := by
  constructor
  · intro s hs
    cases s <;> simp_all [finish,cost,full,host]
  intro s a h
  cases a with
  | checkedStep => exact witness s h.2
  | advice => exact ⟨s,by simp [full,host],by omega⟩

theorem exactCost (k n : Nat) :
    (∃ p, follows full p n (.requested k)) ↔ 6 + 4*k ≤ n :=
  exactBudget full cost upper lower _ _

theorem robustToWrongFirstSuggestion (k : Nat) :
    choose full (5+4*k) (.assigned k) = some .checkedStep := by
  have bad : good full (solve full (4+4*k)) (.assigned k) .advice ≠ true := by
    intro h
    have u := (good_iff full _ _ _).mp h
    have v := u.2 (.assigned k) (by simp [full,host])
    have z := necessary full cost lower _ _ ((solve_iff _ _ _).mp v)
    simp [cost] at z
  have ok : good full (solve full (4+4*k)) (.assigned k) .checkedStep = true := by
    apply (good_iff full _ _ _).mpr
    refine ⟨by simp [full,host,post],?_⟩
    intro t ht
    have b := drop (.assigned k) t ht
    change cost t < 5+4*k at b
    exact (solve_iff _ _ _).mpr (bounded full cost upper _ t (by omega))
  have step : 5+4*k = (4+4*k)+1 := by omega
  rw [step,choose]
  have ng := Bool.eq_false_iff.mpr bad
  change [Move.advice, Move.checkedStep].find?
    (good full (solve full (4+4*k)) (.assigned k)) = some .checkedStep
  simp [List.find?,ng,ok]

/-- When no dependable producer is available at an unresolved stage,
    retrying or asking the same weak proposer again gives no guarantee. -/
theorem missingProducer (enabled : State → Bool) (s : State)
    (pending : finish s = false) (off : enabled s = false) (n : Nat) :
    ¬ win (host enabled) n s := by
  have lock : trap (host enabled) (fun x => x = s) := by
    intro x hx
    subst x
    refine ⟨pending,?_⟩
    intro a h
    have only : a = .advice := by simpa [host,off] using h.1
    subst a
    exact ⟨s,by simp [host,off],rfl⟩
  exact excluded _ lock n s rfl

/-- Automatically reissuing a *fresh* failure allowance on restore lets
    an adversary take the failed branch arbitrarily often. -/
def reset : Game State Move :=
  { full with after := fun s a =>
      if s = .restoring 0 then [.assigned 1] else full.after s a }

def cycle (s : State) : Prop :=
  s = .assigned 1 ∨ s = .built 1 ∨ s = .checked 1 ∨ s = .restoring 0

theorem resetTrap : trap reset cycle := by
  intro s hs
  rcases hs with rfl|rfl|rfl|rfl
  all_goals
    refine ⟨rfl,?_⟩
    intro a _
    cases a <;> simp [cycle,reset,full,host,post]

theorem recoveryContrast :
    solve full 10 (.requested 1) = true ∧
    solve full 9 (.requested 1) = false ∧
    ∀ n, ¬ win reset n (.assigned 1) := by
  refine ⟨(realizable _ _ _).mpr ((exactCost _ _).mpr (by decide)),?_,
    fun n => excluded reset resetTrap n _ (Or.inl rfl)⟩
  apply Bool.eq_false_iff.mpr
  intro h
  have bad := (exactCost _ _).mp ((realizable _ _ _).mp h)
  omega

end Recovery
