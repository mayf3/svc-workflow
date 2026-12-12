import Std
/-!
Disposition of an original execution dependency across an isolated
upgrade. A transfer is counted only after checking every unreleased
attempt against an independent current answer from the original source.
The classifier does not read files or trust an archive as an answer.
-/
set_option autoImplicit false
namespace Obligation.Disposition

structure Evidence where
  valid : Bool            -- existing restart, identity and continuity checks
  dependent : Bool        -- at least one original reference
  risk : Option Bool      -- independent reader's loss classification
  reported : Bool         -- another positive observation of risk
  released : Bool         -- all original dependencies positively discharged
  transferred : Bool      -- independent recheck for all remaining dependencies

def preserved (p : Evidence) :=
  (p.risk == some false && !p.reported) || p.released || p.transferred

def allowed (p : Evidence) := p.valid && (!p.dependent || preserved p)

theorem necessity (p : Evidence) (live : p.dependent = true)
    (accept : allowed p = true) (outstanding : p.released = false)
    (noProof : p.transferred = false) :
    p.risk = some false ∧ p.reported = false := by
  simp [allowed,live,preserved,outstanding,noProof] at accept
  exact accept.2

theorem unknown (p : Evidence) (live : p.dependent = true)
    (risk : p.risk = none) :
    allowed p = true ↔ p.valid = true ∧ (p.released = true ∨ p.transferred = true) := by
  simp [allowed,live,preserved,risk]

theorem override (p : Evidence) (live : p.dependent = true)
    (seen : p.reported = true) :
    allowed p = true ↔ p.valid = true ∧ (p.released = true ∨ p.transferred = true) := by
  simp [allowed,live,preserved,seen]

theorem noReferences (p : Evidence) (empty : p.dependent = false) :
    allowed p = p.valid := by simp [allowed,empty]

theorem discharge (p : Evidence) (finished : p.released = true ∨ p.transferred = true) :
    allowed p = p.valid := by
  rcases finished with h | h <;> simp [allowed,preserved,h]

/-- Former projection on the checked input space. -/
def defaultLossFree (p : Evidence) :=
  allowed { p with risk := some (p.risk.getD false) }

theorem lostDefault :
    let p : Evidence := ⟨true,true,none,false,false,false⟩
    defaultLossFree p = true ∧ allowed p = false := by decide

theorem explicitLegacy (p : Evidence) (b : Bool) (h : p.risk = some b) :
    defaultLossFree p = allowed p := by
  cases p
  simp_all [defaultLossFree]

/- Separate homogeneous controls, all records settled and evictable.
   count: one generation, one agent and just the per-agent cap binding.
   generations: one receipt per consecutive generation, no earlier eviction.
   No inference about an arbitrary live stream, wall clock or release. -/
def retained (later : Nat) : Bool := decide (later < 256)

def restart (groups newer : Nat) (compacts : Bool) : Bool :=
  !(compacts && decide (16 < groups) && decide (8 ≤ newer))

theorem pressure (age n : Nat) :
    retained (age + n) = true ↔ n < 256 - age := by
  simp [retained]; omega

theorem retirement (groups newer n : Nat) :
    restart (groups+n) (newer+n) true = true ↔
      n < max (17-groups) (8-newer) := by
  simp [restart]
  omega

theorem lostAfterReopen :
    restart 16 7 true = true ∧ restart 17 8 true = false ∧
    restart 17 8 false = true := by decide

/-- A reader which does not compact at startup still needs the original
    query to be usable on the input left by its predecessor. -/
def reopen (prior : Bool) (groups newer : Nat) (compacts : Bool) :=
  prior && restart groups newer compacts

theorem noReconstruction (g n : Nat) (c : Bool) :
    reopen false g n c = false := by rfl

theorem orderMatters :
    reopen (restart 17 8 true) 17 8 false = false ∧
    reopen true 17 8 false = true := by decide

/-- A trustworthy host cannot infer absence of disposal from issuance alone. -/
structure Reader where
  high : Nat
  exact : Bool
  payload : Bool

theorem highAlone (h : Nat) :
    ¬ ∃ f : Nat → Bool, ∀ r : Reader, r.high = h → f r.high = r.exact := by
  rintro ⟨f, ok⟩
  have a : f h = true := ok ⟨h,true,true⟩ rfl
  have b : f h = false := ok ⟨h,false,true⟩ rfl
  simp [a] at b

theorem missingAnswer (h : Nat) :
    ¬ ∃ f : Nat → Bool → Bool, ∀ r : Reader,
      r.high = h → f r.high r.exact = r.payload := by
  rintro ⟨f, ok⟩
  have a : f h false = true := ok ⟨h,false,true⟩ rfl
  have b : f h false = false := ok ⟨h,false,false⟩ rfl
  simp [a] at b

end Obligation.Disposition
