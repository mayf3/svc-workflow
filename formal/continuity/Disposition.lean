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
  consistent : Bool       -- all supplied results for live keys match
  released : Bool         -- all original dependencies positively discharged
  transferred : Bool      -- independent recheck for all remaining dependencies

def preserved (p : Evidence) :=
  p.released || (p.consistent && ((p.risk == some false && !p.reported) || p.transferred))

def allowed (p : Evidence) := p.valid && (!p.dependent || preserved p)

theorem necessity (p : Evidence) (live : p.dependent = true)
    (accept : allowed p = true) (outstanding : p.released = false)
    (noProof : p.transferred = false) :
    p.risk = some false ∧ p.reported = false := by
  simp [allowed,live,preserved,outstanding,noProof] at accept
  exact accept.2.2

theorem unknown (p : Evidence) (live : p.dependent = true)
    (risk : p.risk = none) :
    allowed p = true ↔ p.valid = true ∧ (p.released = true ∨ (p.consistent = true ∧ p.transferred = true)) := by
  simp [allowed,live,preserved,risk]

theorem override (p : Evidence) (live : p.dependent = true)
    (seen : p.reported = true) :
    allowed p = true ↔ p.valid = true ∧ (p.released = true ∨ (p.consistent = true ∧ p.transferred = true)) := by
  simp [allowed,live,preserved,seen]

theorem noReferences (p : Evidence) (empty : p.dependent = false) :
    allowed p = p.valid := by simp [allowed,empty]

theorem discharge (p : Evidence)
    (finished : p.released = true ∨ (p.consistent = true ∧ p.transferred = true)) :
    allowed p = p.valid := by
  rcases finished with h | ⟨a,b⟩
  · simp [allowed,preserved,h]
  · simp [allowed,preserved,a,b]

theorem contradictionBlocks (p : Evidence) (live : p.dependent = true)
    (outstanding : p.released = false) (bad : p.consistent = false) :
    allowed p = false := by simp [allowed,live,preserved,outstanding,bad]

theorem lastUnreleased (p : Evidence) (live : p.dependent = true)
    (outstanding : p.released = false) (ok : allowed p = true) :
    p.consistent = true := by
  by_cases h : p.consistent = false
  · simp [contradictionBlocks p live outstanding h] at ok
  · simpa using h

/-- Compare defaults while fixing all consistency checks. -/
def defaultLossFree (p : Evidence) :=
  allowed { p with risk := some (p.risk.getD false) }

theorem lostDefault :
    let p : Evidence := ⟨true,true,none,false,true,false,false⟩
    defaultLossFree p = true ∧ allowed p = false := by decide

theorem explicitLegacy (p : Evidence) (b : Bool) (h : p.risk = some b) :
    defaultLossFree p = allowed p := by
  cases p
  simp_all [defaultLossFree]

/-- Earlier checks could overrule an explicit contrary native result. -/
theorem lostDespiteClearance :
    let p : Evidence := ⟨true,true,some false,false,false,false,false⟩
    allowed { p with consistent := true } = true ∧ allowed p = false := by decide

structure Reboot where
  candidate : Nat
  token : Nat
  atTime : Nat
  deriving DecidableEq

structure Return where
  epoch : Reboot
  observed : Nat
  attempt : Nat
  receipt : Nat
  settled : Bool
  deriving DecidableEq

/-- Single post-restart check. Other premises such as issuer, scope,
    freshness, uniqueness and a nonempty receipt are checked separately. -/
def joins (expected : Reboot) (target : Nat) (checker : Reboot) (checked : Nat)
    (key value : Nat) (closed : Bool) (post : Return) :=
  decide (expected.candidate = target ∧ checker = expected ∧ expected.atTime ≤ checked ∧
    post.epoch = expected ∧ expected.atTime ≤ post.observed ∧
    post.attempt = key ∧ post.receipt = value ∧ post.settled = closed)

theorem freshRead (e c : Reboot) (t k v target : Nat) (b : Bool) (r : Return)
    (ok : joins e target c t k v b r = true) :
    c = e ∧ r.epoch = e ∧ e.atTime ≤ t ∧ e.atTime ≤ r.observed := by
  simp [joins] at ok
  exact ⟨ok.2.1,ok.2.2.2.1,ok.2.2.1,ok.2.2.2.2.1⟩

theorem noReplay (e c f d : Reboot) (t u k v m w target other : Nat)
    (b h : Bool) (r : Return)
    (a : joins e target c t k v b r = true)
    (x : joins f other d u m w h r = true) :
    e = f ∧ target = other ∧ k = m ∧ v = w ∧ b = h := by
  simp [joins] at a x
  rcases a with ⟨a1,_,_,a4,_,a6,a7,a8⟩
  rcases x with ⟨x1,_,_,x4,_,x6,x7,x8⟩
  have eq := a4.symm.trans x4
  rw [← eq] at x1
  exact ⟨eq,a1.symm.trans x1,a6.symm.trans x6,a7.symm.trans x7,a8.symm.trans x8⟩

theorem oldProof :
    let e : Reboot := ⟨5,1,8⟩
    let r : Return := ⟨e,7,42,17,true⟩
    r.receipt = 17 ∧ r.settled = true ∧ joins e 5 e 9 42 17 true r = false := by decide

theorem tiedClocks :
    let e : Reboot := ⟨5,1,8⟩
    let f : Reboot := ⟨5,2,8⟩
    let r : Return := ⟨e,8,42,17,true⟩
    joins e 5 e 8 42 17 true r = true ∧ joins f 5 f 8 42 17 true r = false := by decide

theorem queryIsNotResult :
    let e : Reboot := ⟨5,1,8⟩
    let r : Return := ⟨e,10,42,33,true⟩
    joins e 5 e 9 42 17 true r = false ∧ joins e 5 e 9 42 33 true r = true := by decide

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
