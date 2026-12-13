import Transfer

/- A finite test interface. The two needed advances may each be blocked,
   stale or have a stuttering branch. A missing edge never counts as progress.
   Each bit is an observation, not a substitute for real authority. -/
set_option autoImplicit false
namespace Countermodels
open Strategy Replanning Transfer

def testGame (n : Nat) : Game Nat Bool where
  done s := decide (s = 2) && n.testBit 3
  choices s := if s < 2 then
    (if n.testBit 2 then [true,false] else [false,true]).filter (fun a => n.testBit a.toNat)
    else []
  after s a :=
    let i := 4 + 4*s + 2*a.toNat
    (if n.testBit i then [s+1] else []) ++ (if n.testBit (i+1) then [s] else [])

def action : Option Bool → Nat
  | none => 0
  | some false => 1
  | some true => 2

def code (g : Game Nat Bool) :=
  let first := (solve g 2 0).toNat + 2 * action (replan g 2 2 0)
  let second := (solve g 2 1).toNat + 2 * action (replan g 2 1 1)
  first + 8 * second

def tagAction (m : Nat) (tag : Nat) :=
  let game := decorate (testGame m) (fun t _ a s => t + s + a.toNat)
  action (replan game 2 2 (0,tag))

theorem scalarView (m tag : Nat) :
    tagAction m tag = action (replan (testGame m) 2 2 0) := by
  simp only [tagAction]
  rw [sameReplan _ _ _ (arbitraryLabels _ _)]

-- 1 + 8 + 16 + 256. Only the first action, two good transitions.
def base : Nat := 281

theorem twoAdvances :
    solve (testGame base) 2 0 = true ∧ solve (testGame base) 1 0 = false := by decide

theorem authorityMatters :
    solve (testGame base) 2 0 = true ∧ solve (testGame (base-1)) 2 0 = false := by decide

theorem receiptMatters :
    solve (testGame base) 2 0 = true ∧ solve (testGame (base-8)) 2 0 = false := by decide

theorem stutterMatters :
    solve (testGame base) 2 0 = true ∧ solve (testGame (base+32)) 2 0 = false := by decide

theorem omittedService :
    solve (testGame (base-16)) 2 0 = false ∧ choose (testGame (base-16)) 2 0 = none := by decide

def both : Nat := base + 2 + 64

theorem orderMatters :
    solve (testGame both) 2 0 = solve (testGame (both+4)) 2 0 ∧
    choose (testGame both) 2 0 = some false ∧
    choose (testGame (both+4)) 2 0 = some true := by decide

/-- A specialist can win either problem individually. With the contract
    hidden there is no single first action that can serve both. -/
def inverse : Nat := base - 16 + 2 + 64

theorem differentNeeds :
    solve (testGame base) 2 0 = true ∧ solve (testGame inverse) 2 0 = true ∧
    ¬ ∃ a, good (testGame base) (solve (testGame base) 1) 0 a = true ∧
           good (testGame inverse) (solve (testGame inverse) 1) 0 a = true := by
  decide

theorem noBlindPolicy (p : Nat → Nat → Option Bool) :
    ¬ (follows (testGame base) p 2 0 ∧ follows (testGame inverse) p 2 0) := by
  rintro ⟨l,r⟩
  rw [follows] at l r
  rcases l with done|⟨a,called,ha,h⟩
  · contradiction
  rcases r with done|⟨b,also,hb,h'⟩
  · contradiction
  have same := Option.some.inj (called.symm.trans also)
  subst b
  apply differentNeeds.2.2
  refine ⟨a,?_,?_⟩
  · exact (good_iff ..).mpr ⟨ha.2,fun t ht =>
      (solve_iff ..).mpr (sound _ p _ _ (h t ht))⟩
  · exact (good_iff ..).mpr ⟨hb.2,fun t ht =>
      (solve_iff ..).mpr (sound _ p _ _ (h' t ht))⟩

/-- A finite evaluation alone can never identify a policy on fresh labels
    ranging over all naturals. This is why we prove the structural theorem. -/
theorem finiteTestsInsufficient (labels : List Nat) :
    ∃ f : Nat → Bool, (∀ x ∈ labels, f x = false) ∧ ∃ z, f z = true := by
  refine ⟨fun x => decide (labels.sum < x), ?_,labels.sum+1,by simp⟩
  intro x hx
  have le : x ≤ labels.sum := by
    induction labels with
    | nil => simp at hx
    | cons y ys ih =>
      rw [List.sum_cons]
      rcases List.mem_cons.mp hx with eq|tail
      · omega
      · have h := ih tail
        omega
  simp [Nat.not_lt.mpr le]

end Countermodels
