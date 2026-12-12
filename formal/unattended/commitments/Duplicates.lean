import Agent.Readback

/-!
A restricted response can hide whether an order is still in flight.
An authorized answer here is a scoped fact, not a grant to create.
-/
set_option autoImplicit false
namespace Duplicates
open Agent.Readback

structure Row where
  scope : Nat
  root : Nat
  version : Nat
  terminal : Bool
  cancelled : Bool
  archived : Bool
  deriving DecidableEq

def live (r : Row) : Bool := !r.terminal && !r.cancelled && !r.archived

def matching (key : Nat) (r : Row) : Bool := decide (r.scope = key) && live r

-- Other visible fields, including node, definition and creation time,
-- are equal by construction in the frozen three-way application fork.
def restricted (r : Row) := (r.root, r.version, r.terminal)

def world (version : Nat) (existsLive : Bool) : Row :=
  ⟨1,1,version,false,!existsLive,false⟩

theorem indistinguishable (v : Nat) :
    restricted (world v true) = restricted (world v false) ∧
    live (world v true) ≠ live (world v false) := by
  simp [world,restricted,live]

theorem staleSkip (v : Nat) :
    (!(world v false).terminal) = true ∧ matching 1 (world v false) = false := by
  simp [world,matching,live]

inductive Query where
  | participant | assignments | authorized
  deriving DecidableEq

-- In these worlds, a historical participant is assigned neither task.
def obs (v : Nat) (w : Bool) : Query → Nat × Nat × Bool
  | .participant => restricted (world v w)
  | .assignments => (0,0,false)
  | .authorized => (1,v,matching 1 (world v w))

def model (v : Nat) (canRead : Bool) : Model Bool Query (Nat × Nat × Bool) Bool :=
  ⟨fun _ q => q ≠ .authorized ∨ canRead = true,
   fun w q r => r = obs v w q, fun w decision => decision = w⟩

def both (_ : Bool) := True

theorem noBound (v n : Nat) : ¬ Solves (model v false) both n := by
  have shared : ∀ q, Usable (model v false) both q →
      ∃ r, ∀ w, both w → (model v false).reply w q r := by
    intro q may
    cases q with
    | participant => exact ⟨(1,v,false),fun _ _ => rfl⟩
    | assignments => exact ⟨(0,0,false),fun _ _ => rfl⟩
    | authorized =>
      obtain ⟨legal,_⟩ := may true trivial
      simp [model] at legal
  rw [shared_iff _ _ _ shared]
  rintro ⟨a,correct⟩
  have h : true = false := (correct true trivial).symm.trans (correct false trivial)
  contradiction

theorem oneAnswer (v n : Nat) : Solves (model v true) both (n+1) := by
  refine ⟨.ask .authorized (fun r => .stop r.2.2), fun w _ => ?_⟩
  rw [Wins]
  refine ⟨Or.inr rfl,⟨obs v w .authorized,rfl⟩,fun r h => ?_⟩
  change r = obs v w .authorized at h
  rw [h]
  cases w <;> rfl

-- Within one fresh snapshot of a defined duplicate key, a positive
-- witness suffices. Negatives require coverage of every candidate.
def decideAt (key : Nat) (fresh complete : Bool) (seen : List Row) : Option Bool :=
  if !fresh then none else if seen.any (matching key) then some true
    else if complete then some false else none

theorem sound (key : Nat) (fresh complete : Bool) (seen allRows : List Row)
    (genuine : fresh = true → ∀ r ∈ seen, r ∈ allRows)
    (coverage : fresh = true → complete = true → ∀ r ∈ allRows, r ∈ seen)
    (b : Bool) (obtained : decideAt key fresh complete seen = some b) :
    allRows.any (matching key) = b := by
  cases fresh with
  | false => simp [decideAt] at obtained
  | true =>
    by_cases h : seen.any (matching key) = true
    · simp [decideAt,h] at obtained
      obtain ⟨r,hit,yes⟩ := List.any_eq_true.mp h
      exact (List.any_eq_true.mpr ⟨r,genuine rfl r hit,yes⟩).trans obtained.symm
    · cases complete with
      | false => simp [decideAt,h] at obtained
      | true =>
        simp [decideAt,h] at obtained
        suffices no : allRows.any (matching key) ≠ true by
          cases b <;> simp_all
        intro bad
        obtain ⟨r,hit,yes⟩ := List.any_eq_true.mp bad
        exact h (List.any_eq_true.mpr ⟨r,coverage rfl rfl r hit,yes⟩)

theorem missingNegative (key : Nat) (seen : List Row) (h : seen.any (matching key) = false) :
    decideAt key true false seen = none := by simp [decideAt,h]

theorem wrongScope (key : Nat) (r : Row) (h : key ≠ r.scope) :
    matching key r = false := by simp [matching,Ne.symm h]

theorem expired (key : Nat) (rows : List Row) (c : Bool) :
    decideAt key false c rows = none := by rfl

-- A negative read alone races with another creator. This operation
-- represents an authorized commit-time test in a single serial order.
def candidate (key root : Nat) : Row := ⟨key,root,1,false,false,false⟩

def insert (key root : Nat) (rows : List Row) : List Row :=
  if rows.any (matching key) then rows else candidate key root :: rows

theorem atMostOneNew (key a b : Nat) (rows : List Row) :
    insert key b (insert key a rows) = insert key a rows := by
  cases h : rows.any (matching key) with
  | true => simp [insert,h]
  | false =>
    have yes : matching key (candidate key a) = true := by simp [candidate,matching,live]
    simp [insert,h,yes]

theorem readRace (key a b : Nat) :
    decideAt key true true [] = some false ∧
    ([candidate key a,candidate key b].filter (matching key)).length = 2 ∧
    (insert key b (insert key a [])).length = 1 := by
  rw [atMostOneNew]
  simp [decideAt,insert,candidate,matching,live]

end Duplicates
