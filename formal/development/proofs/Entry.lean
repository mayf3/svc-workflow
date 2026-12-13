import Strategy

/- Projection of the ordinary, non-nested assistance path in the private
   experiment. All other prerequisites (including a usable origin) are
   fixed. Stock adoption is tested by the effective owner on a pending
   case. 'processor' denotes the actor in a later reconciliation sweep.
   A remedy by the actual owner, if available, is outside the restricted
   action set. An intent never counts as a completed original visit. -/
set_option autoImplicit false
namespace Entry
open Strategy

inductive Stage where
  | onlyWake | waiting | stopped | managed | resolved | original
  deriving DecidableEq, Repr

def initial (approved : Bool) : Stage := if approved then .waiting else .onlyWake

def reconcile (processor : Bool) : Stage → Stage
  | .waiting => if processor then .managed else .stopped
  | x => x

theorem fixed (p : Bool) (x : Stage) (k : Nat) :
    Nat.repeat (reconcile p) (k+1) x = reconcile p x := by
  induction k with
  | zero => rfl
  | succ k ih =>
    rw [Nat.repeat,ih]
    cases x <;> cases p <;> rfl

def pendingCode (versionMatches : Bool) : Nat :=
  if versionMatches then 1 else 2

/-- Code bits are approval at request, exact processing actor, and
    current command version. Output packs wake, intent, active managed,
    stopped and reason (1 status or 2 version). -/
def encoded (mask : Nat) :=
  let start := initial (mask.testBit 0)
  let finish := Nat.repeat (reconcile (mask.testBit 1)) 3 start
  (decide (start = .onlyWake)).toNat + 2 * (decide (start = .waiting)).toNat +
    4 * (decide (finish = .managed)).toNat + 8 * (decide (finish = .stopped)).toNat +
    16 * pendingCode (mask.testBit 2)

theorem threeOutcomes (approved p : Bool) :
    (reconcile p (initial approved) = .managed ↔ approved = true ∧ p = true) ∧
    (reconcile p (initial approved) = .stopped ↔ approved = true ∧ p = false) ∧
    (reconcile p (initial approved) = .onlyWake ↔ approved = false) := by
  cases approved <;> cases p <;> decide

inductive Move where
  | read | stock | scan | attempt
  deriving DecidableEq

def openCase (x : Stage) := x ≠ .original ∧ x ≠ .resolved

def retry (processor : Bool) : Game Stage Move where
  done x := x == .original
  choices _ := [.read,.stock,.scan,.attempt]
  after x a := match a with
    | .scan => [reconcile processor x]
    | .attempt => [if x = .resolved then .original else x]
    | .read | .stock => [x]

theorem restrictedTrap (p : Bool) : trap (retry p) openCase := by
  intro x hx
  refine ⟨by cases x <;> simp_all [retry,openCase],?_⟩
  intro a _
  cases x <;> cases a <;> cases p <;> simp_all [retry,reconcile,openCase]

theorem repeatDoesNotDeliver (approved processor : Bool) (k : Nat) :
    ¬ win (retry processor) k (initial approved) :=
  excluded _ (restrictedTrap processor) _ _ (by cases approved <;> simp [openCase,initial])

theorem existingResolutionMatters (p : Bool) :
    solve (retry p) 1 .resolved = true := by
  cases p <;> decide

/-- Local environment selection. A permitted working directory and the
    Git root discovered above it may be different. The sandbox in the
    experiment denies reservation of an inherited outside checkout. -/
inductive Found where
  | plain | owned | inherited
  deriving DecidableEq

def discover (localRepo enclosing limit : Bool) :=
  if localRepo then Found.owned else if enclosing && !limit then .inherited else .plain

def admissible (r : Found) := decide (r ≠ .inherited)

theorem nested :
    admissible (discover false true false) = false ∧
    admissible (discover false true true) = true ∧
    discover true true true = .owned := by decide

theorem noPathOnlyDecision (f : Bool → Bool) :
    ¬ ∀ enclosing, f false = admissible (discover false enclosing false) := by
  intro h
  have : true = false := (h false).symm.trans (h true)
  contradiction

/-- Count fields must have a checked domain before bit packing.
    The final coordinate contains the status/version reason. -/
def counts (wake intent managed stopped code : Nat) :=
  wake + 2*intent + 4*managed + 8*stopped + 16*code

theorem nonBinaryCollision :
    counts 0 1 2 0 1 = counts 0 1 0 1 1 ∧
    counts 0 3 0 0 2 = counts 0 1 1 0 2 := by decide

theorem boundedEncoding (a b c d x y z w r s : Nat)
    (ha : a < 2) (hb : b < 2) (hc : c < 2) (hd : d < 2)
    (hx : x < 2) (hy : y < 2) (hz : z < 2) (hw : w < 2)
    (same : counts a b c d r = counts x y z w s) :
    a = x ∧ b = y ∧ c = z ∧ d = w ∧ r = s := by
  unfold counts at same
  have er : r = s := by omega
  have ed : d = w := by omega
  have ec : c = z := by omega
  have eb : b = y := by omega
  exact ⟨by omega,eb,ec,ed,er⟩

end Entry
