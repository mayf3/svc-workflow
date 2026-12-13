import Strategy

/- Static dependency check for an initiating session that has gone away.
   Each route is a nonempty conjunction of prerequisites. Independent
   capabilities with no prerequisites are seeds. The challenge checks
   each dependency chain. Its depth does not count actual service work,
   and passing it does not imply schedulability, delivery or freshness. -/
set_option autoImplicit false
namespace Bootstrap
open Strategy

structure Supply (C : Type) where
  seed : C → Bool
  routes : C → List (List C)

variable {C : Type} (r : Supply C)

def check : Game C (List C) where
  done := r.seed
  choices := r.routes
  after _ route := route

inductive Supported : C → Prop where
  | base (x : C) : r.seed x = true → Supported x
  | via (x : C) (route : List C) : route ∈ r.routes x → route ≠ [] →
      (∀ y ∈ route, Supported y) → Supported x

theorem sound (n : Nat) (x : C) : win (check r) n x → Supported r x := by
  induction n generalizing x with
  | zero => exact Supported.base x
  | succ n ih =>
    rw [win]
    rintro (h|⟨a,v,hs⟩)
    · exact Supported.base _ h
    · exact Supported.via _ a v.1 v.2 fun y mem => ih y (hs y mem)

theorem complete (x : C) (ok : Supported r x) : ∃ n, win (check r) n x := by
  induction ok with
  | base _ h => exact ⟨0,h⟩
  | via x a mem nz _ ih =>
    obtain ⟨n,all⟩ := uniform (check r) a ih
    exact ⟨n+1,by rw [win]; exact Or.inr ⟨a,⟨mem,nz⟩,all⟩⟩

theorem decidesAtSomeDepth (x : C) :
    Supported r x ↔ ∃ n, solve (check r) n x = true := by
  simp only [solve_iff]
  exact ⟨complete r x,fun ⟨n,w⟩ => sound r n x w⟩

theorem dependencyCut (x : C) :
    ¬ Supported r x ↔ ∃ bad, trap (check r) bad ∧ bad x := by
  rw [← dichotomy,decidesAtSomeDepth]
  simp only [realizable]

inductive Need where
  | obligation | dispatcher | writer | restart | durableInput | review | boot
  deriving DecidableEq, Repr

/-- There is just one development writer. An independent restart path
    can restore its availability. It does not authorize another writer. -/
def system (canBoot hasInput checked : Bool) : Supply Need where
  seed x := match x with
    | .boot => canBoot
    | .durableInput => hasInput
    | .review => checked
    | _ => false
  routes x := match x with
    | .obligation => [[.dispatcher,.writer,.review]]
    | .dispatcher => [[.durableInput,.restart]]
    | .writer => [[.dispatcher]]
    | .restart => [[.writer],[.boot]]
    | _ => []

def cut (boot input review : Bool) : Need → Prop
  | .obligation => True
  | .dispatcher | .writer => boot = false ∨ input = false
  | .restart | .boot => boot = false
  | .durableInput => input = false
  | .review => review = false

theorem failure (b i v : Bool) (off : b = false ∨ i = false ∨ v = false) :
    trap (check (system b i v)) (cut b i v) := by
  intro x hx
  cases x <;> simp_all [check,system,cut,valid] <;>
    cases b <;> cases i <;> cases v <;> simp_all

theorem rootCondition (b i v : Bool) :
    Supported (system b i v) .obligation ↔ b && i && v := by
  constructor
  · intro h
    by_cases all : (b && i && v) = true
    · exact all
    have off : b = false ∨ i = false ∨ v = false := by
      cases b <;> cases i <;> cases v <;> simp_all
    exact ((dependencyCut (system b i v) .obligation).mpr ⟨_,failure _ _ _ off,trivial⟩ h).elim
  · intro h
    simp only [Bool.and_eq_true] at h
    rcases h with ⟨⟨rfl,rfl⟩,rfl⟩
    exact (decidesAtSomeDepth _ _).mpr ⟨4,by decide⟩

end Bootstrap
