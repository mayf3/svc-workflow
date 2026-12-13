import Std

/- Abstract private-directory admission. Each component records whether
   opening it as a directory while refusing symlinks is supported. All
   other errors are excluded. This is not a model of OS race resistance. -/
set_option autoImplicit false
namespace Paths

structure Input where
  components : List Bool
  owned : Bool
  privateMode : Bool

def usable (x : Input) : Bool :=
  x.components.all id && x.owned && x.privateMode

theorem exact (x : Input) : usable x = true ↔
    (∀ c ∈ x.components, c = true) ∧ x.owned = true ∧ x.privateMode = true := by
  simp [usable, List.all_eq_true, and_assoc]

theorem rejectAncestor (a b : List Bool) (owner mode : Bool) :
    usable ⟨a ++ false :: b,owner,mode⟩ = false := by
  simp [usable]

theorem physical (n : Nat) :
    usable ⟨List.replicate n true,true,true⟩ = true := by
  rw [exact]
  refine ⟨?_,rfl,rfl⟩
  intro c h
  exact (List.mem_replicate.mp h).2

/-- Even an unchanged leaf identity, owner and mode do not determine
    admission when the directory spelling may change. -/
theorem leafAlone (guess : Nat → Bool → Bool → Bool) (leaf : Nat) :
    ¬ ∀ a : List Bool, guess leaf true true = usable ⟨a,true,true⟩ := by
  intro h
  have : true = false := (h [true,true]).symm.trans (h [false,true])
  contradiction

theorem ownerRequired (x : Input) (h : x.owned = false) :
    usable x = false := by simp [usable,h]

theorem modeRequired (x : Input) (h : x.privateMode = false) :
    usable x = false := by simp [usable,h]

def coded (m : Nat) :=
  (usable ⟨[m.testBit 0,m.testBit 1],m.testBit 2,m.testBit 3⟩).toNat


/-- Projection with all other checks successful. The binding equality
    test is supplied, never inferred from directory identity or modelled
    as an injective cryptographic function. -/
inductive Result where
  | denied | unknown | enrolled

def classify (bindingMatches : Bool) (x : Input) :=
  if !bindingMatches then Result.denied
  else if usable x then Result.enrolled else Result.unknown

theorem failBeforePath (x : Input) : classify false x = Result.denied := rfl

theorem freshAlias (a b : List Bool) :
    classify true ⟨a ++ false :: b,true,true⟩ = Result.unknown := by
  simp [classify,rejectAncestor]

theorem freshPhysical (n : Nat) :
    classify true ⟨List.replicate n true,true,true⟩ = Result.enrolled := by
  simp [classify,physical]

end Paths
