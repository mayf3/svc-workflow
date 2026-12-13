import Std
/-!
Historical owners and a prefix of committed schema migrations. This file
describes observable gates. It does not supply proof of origin, authorize
a command, or verify PostgreSQL. The native experiment checks the premises.
-/
set_option autoImplicit false
namespace Obligation.History

/-- none = unproven, some false = recorded legacy, some true = managed.
    A current opt-in is a separate observation. No previous status is inferred. -/
structure Offer where
  birth : Option Bool
  enrolledNow : Bool
  currentOwner : Bool
  active : Bool
  resolveListed : Bool
  escalateListed : Bool
  attested : Bool

/-- Other scope and binding checks are fixed positive here. -/
def resolve (x : Offer) := x.currentOwner && x.active && x.resolveListed
def escalate (x : Offer) :=
  x.currentOwner && x.active && x.escalateListed &&
    (x.birth == some false || (x.birth == some true && x.attested))

theorem noLaterEnrollment (x : Offer) (b : Bool) :
    resolve {x with enrolledNow := b} = resolve x ∧
    escalate {x with enrolledNow := b} = escalate x := by
  exact ⟨rfl, rfl⟩

theorem noBirth (x : Offer) (h : x.birth = none) : escalate x = false := by
  simp [escalate, h]

theorem preserveExit (x : Offer) (h : x.birth = none) :
    resolve x = true ∧ escalate x = false ↔
      x.currentOwner = true ∧ x.active = true ∧ x.resolveListed = true := by
  simp [resolve, noBirth x h, and_assoc]

theorem managedGuard (x : Offer) (h : x.birth = some true)
    (shown : escalate x = true) : x.attested = true := by
  simp [escalate, h] at shown
  exact shown.2

theorem advertised (x : Offer) (shown : escalate x = true) :
    x.currentOwner = true ∧ x.active = true ∧ x.escalateListed = true := by
  simp only [escalate, Bool.and_eq_true] at shown
  exact ⟨shown.1.1.1, shown.1.1.2, shown.1.2⟩

/-- Even knowing the current membership, role, activity and claimed
    actions cannot replace the original evidence. -/
def partialView (x : Offer) :=
  (x.enrolledNow, x.currentOwner, x.active, x.resolveListed, x.escalateListed, x.attested)

theorem ambiguous :
    ¬ ∃ f : (Bool × Bool × Bool × Bool × Bool × Bool) → Bool,
       ∀ x, f (partialView x) = escalate x := by
  rintro ⟨f, hf⟩
  have a := hf ⟨none, true, true, true, true, true, false⟩
  have b := hf ⟨some false, true, true, true, true, true, false⟩
  have bad : false = true := a.symm.trans b
  contradiction

/-- A listed legacy action still has to pass the original T7 check.
    A managed action needs valid evidence at execution, even if it was
    listed earlier. A monitored call does not prove human receipt. -/
def atWrite (x : Offer) (legacyPass stillAttested : Bool) :=
  escalate x && if x.birth == some false then legacyPass else stillAttested

theorem noImplicitWrite :
    ∃ x, escalate x = true ∧ atWrite x false true = false := by
  exact ⟨⟨some false, true, true, true, true, true, false⟩, rfl, rfl⟩

theorem lostGuard (x : Offer) (h : x.birth = some true) (t7 : Bool) :
    atWrite x t7 false = false := by simp [atWrite, h]

def reached (executed delivered : Bool) := executed && delivered

theorem noReceipt (executed : Bool) : reached executed false = false := by simp [reached]

/-- These coordinates are abstract, independent identities. A token
    represents the whole frozen ordered list of original bindings. -/
structure Prefix where
  db : Nat
  originals : Nat
  tip : Nat
  deriving DecidableEq

/-- Only the immediate successor may become durable. Failure of that
    transaction leaves the committed prefix in place. -/
def applyStep (s : Prefix) (migration : Nat) (committed : Bool) : Prefix :=
  if migration = s.tip + 1 ∧ committed = true then {s with tip := migration} else s

theorem failed (s : Prefix) (v : Nat) : applyStep s v false = s := by
  simp [applyStep]

theorem noJump (s : Prefix) (v : Nat) (out : Bool) (h : v ≠ s.tip + 1) :
    applyStep s v out = s := by simp [applyStep, h]

theorem monotone (s : Prefix) (v : Nat) (ok : Bool) :
    s.tip ≤ (applyStep s v ok).tip ∧ (applyStep s v ok).tip ≤ s.tip + 1 := by
  unfold applyStep
  split <;> simp_all

def run (s : Prefix) : List Bool → Prefix
  | [] => s
  | ok :: xs => run (applyStep s (s.tip + 1) ok) xs

theorem prefixCount (s : Prefix) (xs : List Bool) :
    run s xs = {s with tip := s.tip + xs.count true} := by
  induction xs generalizing s with
  | nil => simp [run]
  | cons b xs ih =>
    cases b <;> simp [run, ih, applyStep, List.count_cons, Nat.add_assoc, Nat.add_comm, Nat.add_left_comm]

theorem retained (s : Prefix) (xs : List Bool) :
    (run s xs).db = s.db ∧ (run s xs).originals = s.originals ∧
    s.tip ≤ (run s xs).tip := by
  simp [prefixCount]

theorem catchUp (s : Prefix) (target : Nat) (h : s.tip ≤ target) :
    run s (List.replicate (target - s.tip) true) = {s with tip := target} := by
  rw [prefixCount]
  simp [Nat.add_sub_of_le h]

/-- A successful retry commits the missing prefix. A rolled back
    migration is never itself counted as a success. -/
theorem retryAfterFailure (s : Prefix) (xs : List Bool) (v target : Nat)
    (room : s.tip + xs.count true ≤ target) :
    run (applyStep (run s xs) v false)
        (List.replicate (target - (run s xs).tip) true) = {s with tip := target} := by
  rw [failed, catchUp (run s xs) target (by simpa [prefixCount] using room)]
  rw [prefixCount]

def same (s t : Prefix) := s.db == t.db && s.originals == t.originals
def usable (first latest : Prefix) (target : Nat) (intact : Bool) :=
  same first latest && intact && latest.tip == target && decide (first.tip ≤ target)

theorem noSubstitution (s t : Prefix) (v : Nat) (b : Bool)
    (ok : usable s t v b = true) :
    t.db = s.db ∧ t.originals = s.originals ∧ t.tip = v ∧ b = true := by
  simp [usable, same] at ok
  exact ⟨ok.1.1.1.1.symm, ok.1.1.1.2.symm, ok.1.2, ok.1.1.2⟩

theorem noDowngrade (s t : Prefix) (v : Nat) (below : v < t.tip) (b : Bool) :
    usable s t v b = false := by simp [usable, Nat.ne_of_gt below]

theorem tipAlone (s : Prefix) :
    usable s s s.tip true = true ∧ usable s s s.tip false = false := by
  simp [usable, same]

theorem measuredSequence (db roots : Nat) :
    let start : Prefix := ⟨db, roots, 35⟩
    let interrupted := run start (List.replicate 6 true ++ [false])
    let final := run interrupted [true, true, true]
    interrupted.tip = 41 ∧ usable start interrupted 44 true = false ∧
    usable start interrupted 35 true = false ∧ usable start final 44 true = true ∧
    usable start final 35 true = false ∧ run final [] = final := by
  simp [prefixCount, usable, same]

/-- Scope: one normal request, one current visit with all other
    authorization, linkage and generation tests positive. -/
def review (closed delivered settled consumed : Bool) :=
  closed && delivered && settled && !consumed

theorem resolutionAlone (sent paid : Bool) :
    review true false paid false = false ∧ review true sent false false = false := by
  simp [review]

theorem consumedOnce (a b c : Bool) : review a b c true = false := by simp [review]

/-- One original visit, successful resolution only. Counters are
    restricted to this visit and exclude fixture initialization. -/
structure Visit where
  pending : Bool
  version : Nat
  events : Nat
  originSubmissions : Nat
  delivered : Bool
  settled : Bool
  consumed : Bool
  deriving DecidableEq

def resolveStep (v : Visit) : Visit :=
  if v.pending then
    {v with pending := false, version := v.version + 1, events := v.events + 1}
  else v

def ready (v : Visit) := review (!v.pending) v.delivered v.settled v.consumed

theorem resolutionEffect (v : Visit) (p : v.pending = true) :
    (resolveStep v).pending = false ∧
    (resolveStep v).version = v.version + 1 ∧
    (resolveStep v).events = v.events + 1 := by
  simp [resolveStep, p]

theorem noAddedCredit (v : Visit) :
    (resolveStep v).originSubmissions = v.originSubmissions ∧
    (resolveStep v).delivered = v.delivered ∧ (resolveStep v).settled = v.settled ∧
    (resolveStep v).consumed = v.consumed := by
  unfold resolveStep
  split <;> simp

theorem replayResolution (v : Visit) : resolveStep (resolveStep v) = resolveStep v := by
  by_cases h : v.pending = true <;> simp [resolveStep, h]

theorem reentryIff (v : Visit) :
    ready (resolveStep v) = true ↔
      v.delivered = true ∧ v.settled = true ∧ v.consumed = false := by
  cases h : v.pending <;> simp [ready, review, resolveStep, h, and_assoc]

/-- A server version increase and a new event may leave an originally
    undelivered visit without progress for any number of rechecks. -/
def checkAgain (v : Visit) : Nat → Visit
  | 0 => v
  | n + 1 => resolveStep (checkAgain v n)

theorem stable (v : Visit) (n : Nat) :
    checkAgain v (n+1) = resolveStep v := by
  induction n with
  | zero => rfl
  | succ n ih => rw [checkAgain, ih, replayResolution]

theorem stillUnfinished (v : Visit) (n : Nat) (unsent : v.delivered = false)
    (original : v.originSubmissions = 0) :
    let later := checkAgain v (n+1)
    later.pending = false ∧ ready later = false ∧ later.originSubmissions = 0 := by
  simp only [stable]
  cases h : v.pending <;> simp [ready, review, resolveStep, h, unsent, original]

end Obligation.History
