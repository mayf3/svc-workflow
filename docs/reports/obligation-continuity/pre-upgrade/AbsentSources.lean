import Std
/- Scope. The catalog has already been independently validated. A selector
   never creates a new candidate. Selection, generating a source patch,
   independent verification and business acceptance are different claims. -/
set_option autoImplicit false
namespace AbsentSources

def retain (xs : List Nat) (p : Nat → Bool) : List Nat := xs.filter p

def narrow : List Nat → List (Nat → Bool) → List Nat
  | xs, [] => xs
  | xs, p :: ps => narrow (retain xs p) ps

theorem cannotCreate (xs : List Nat) (ps : List (Nat → Bool)) (k : Nat)
    (h : k ∈ narrow xs ps) : k ∈ xs := by
  induction ps generalizing xs with
  | nil => exact h
  | cons p ps ih =>
    have q : k ∈ retain xs p := ih (retain xs p) h
    exact (List.mem_filter.mp q).1

theorem cannotCreateRepair (good : Nat → Prop) (xs : List Nat)
    (none : ∀ k ∈ xs, ¬good k) (ps : List (Nat → Bool)) :
    ¬∃ k ∈ narrow xs ps, good k := by
  rintro ⟨k, hk, g⟩
  exact none k (cannotCreate xs ps k hk) g

/-- Reloading the original catalog each round also cannot create an element. -/
theorem noNewFromRetry (xs : List Nat) (plans : Nat → List (Nat → Bool))
    (k : Nat) (missing : k ∉ xs) : ∀ t, k ∉ narrow xs (plans t) :=
  fun t h => missing (cannotCreate xs (plans t) k h)

def keep (avoid everyone : Bool) (k : Nat) :=
  (!avoid || decide (k ≠ 1)) && (!everyone || decide (k = 3))

theorem localComparison :
    retain [1,2,3] (keep true true) = [3] ∧
    retain [1,2] (keep true true) = [] := by decide

structure Run where
  accepted : Bool
  detached : Bool
  wroteSource : Bool

def observable (s : Run) := (s.accepted, s.detached)

theorem sameResultDifferentOrigins :
    ¬ ∃ f : Bool × Bool → Bool, ∀ s, f (observable s) = s.wroteSource := by
  rintro ⟨f, h⟩
  have a : f (true, true) = true := h ⟨true, true, true⟩
  have b : f (true, true) = false := h ⟨true, true, false⟩
  exact Bool.noConfusion (a.symm.trans b)

def successor (fault task : Nat) (bind : Nat → Nat) (claimed executes : Nat → Bool) :=
  decide (bind fault = task) && claimed fault && executes fault

theorem receiptNotEnough (fault task : Nat) (bind : Nat → Nat) (claimed : Nat → Bool) :
    successor fault task bind claimed (fun _ => false) = false := by simp [successor]

theorem independentProducer (xs : List Nat) (p : Nat → Bool) (k : Nat)
    (verified : p k = true) : k ∈ retain (xs ++ [k]) p := by
  simp [retain, verified]

/-- A separate assessment can cover a gap without making the original run
    a witness to that check. Labels include the scenario and phase. -/
def covers (required reported : List Nat) :=
  ∀ k ∈ required, k ∈ reported

theorem laterEvidence (xs ys : List Nat) (k : Nat) (hx : k ∉ xs) (hy : k ∈ ys) :
    covers [k] (xs ++ ys) ∧ ¬covers [k] xs := by
  constructor
  · intro a ha
    have e : a = k := List.mem_singleton.mp ha
    exact e.symm ▸ List.mem_append_right xs hy
  · exact fun h => hx (h k (by simp))

theorem totalInsufficient :
    [1,2,3].length = [1,2,4].length ∧ ¬covers [1,2,3] [1,2,4] := by
  exact ⟨rfl, fun h => (by simpa using h 3 (by simp))⟩

/-- Snapshot attestation compares both inclusions on the observed file names.
    A transient test directory can invalidate that observation even when all
    expected files are present. Serializing checks can restore the premise. -/
def exactNames (expected seen : List Nat) :=
  covers expected seen ∧ covers seen expected

theorem transientEntry (expected : List Nat) (temp : Nat) (fresh : temp ∉ expected) :
    covers expected (temp :: expected) ∧
    ¬exactNames expected (temp :: expected) ∧ exactNames expected expected := by
  exact ⟨fun k hk => List.mem_cons_of_mem _ hk,
    fun h => fresh (h.2 temp (by simp)), fun _ h => h, fun _ h => h⟩

end AbsentSources
