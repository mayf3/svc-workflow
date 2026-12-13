import Std

/- One indivisible active version, a frozen nonempty set of affected
   readers, and no previously discharged work included in the demand.
   The simultaneous requirement is material and cannot be extrapolated
   to serial, fully settled work or to unrelated domains. -/
set_option autoImplicit false
namespace SharedVersion

variable {R V : Type} (ok : R → V → Bool)

def fits (roots : List R) (v : V) : Bool :=
  !roots.isEmpty && roots.all (fun r => ok r v)

def common (roots : List R) (catalog : List V) :=
  catalog.find? (fits ok roots)

theorem fits_iff (roots : List R) (v : V) :
    fits ok roots v = true ↔ roots ≠ [] ∧ ∀ r ∈ roots, ok r v = true := by
  simp [fits,List.isEmpty_eq_false_iff]

theorem sound (roots : List R) (catalog : List V) (v : V)
    (result : common ok roots catalog = some v) :
    v ∈ catalog ∧ roots ≠ [] ∧ ∀ r ∈ roots, ok r v = true :=
  ⟨List.mem_of_find?_eq_some result,(fits_iff ok roots v).mp (List.find?_some result)⟩

theorem existence (roots : List R) (catalog : List V) :
    (common ok roots catalog).isSome = true ↔
    ∃ v ∈ catalog, roots ≠ [] ∧ ∀ r ∈ roots, ok r v = true := by
  simp only [common,List.find?_isSome,fits_iff]

theorem noSource (roots : List R) (catalog : List V)
    (noneOK : ∀ v ∈ catalog, ∃ r ∈ roots, ok r v = false) :
    common ok roots catalog = none := by
  apply List.find?_eq_none.mpr
  intro v hv pass
  obtain ⟨r,hr,bad⟩ := noneOK v hv
  exact Bool.noConfusion (bad.symm.trans (((fits_iff _ _ _).mp pass).2 r hr))

theorem removal (roots fewer : List R) (v : V)
    (sub : ∀ x ∈ fewer, x ∈ roots) (ne : fewer ≠ []) (good : fits ok roots v = true) :
    fits ok fewer v = true := by
  have all := ((fits_iff _ _ _).mp good).2
  exact (fits_iff _ _ _).mpr ⟨ne,fun r h => all r (sub _ h)⟩

/-- Independent per-root checks can be satisfied by incompatible versions. -/
theorem pointwiseFailure :
    (∀ r : Bool, ∃ v ∈ [true,false], decide (r = v) = true) ∧
    common (fun r v : Bool => decide (r = v)) [true,false] [true,false] = none := by
  exact ⟨fun r => ⟨r,by cases r <;> simp,by simp⟩,by decide⟩

def acceptedBy (r mask : Nat) := mask.testBit r
def readers : List Nat := [0,1,2,3]

def first (joint : Bool) (xs : List Nat) : Option Nat :=
  common acceptedBy (if joint then readers else [0]) xs

theorem canMissPresentSolution :
    first false [1,2,15] = some 1 ∧ first true [1,2,15] = some 15 ∧
    fits acceptedBy readers 1 = false ∧ fits acceptedBy readers 15 = true := by decide

theorem absenceAndPartial :
    first false [1,14,0] = some 1 ∧ first true [1,14,0] = none ∧
    first false [0,0,0] = none ∧ first true [0,0,0] = none := by decide

/-- Observe each candidate once in a fixed order. 0 denotes failure.
    The returned index, not only the content mask, distinguishes equal masks. -/
def scan (joint : Bool) (a b c : Nat) :=
  let p := fits acceptedBy (if joint then readers else [0])
  if p a then 1 else if p b then 2 else if p c then 3 else 0

theorem indexMeaning (joint : Bool) (a b c : Nat) :
    ([a,b,c][scan joint a b c - 1]? = first joint [a,b,c] ∧
      scan joint a b c ≠ 0) ∨
    (scan joint a b c = 0 ∧ first joint [a,b,c] = none) := by
  generalize defRoots : (if joint then readers else [0]) = rs
  unfold first common scan
  rw [defRoots]
  cases ha : fits acceptedBy rs a <;> cases hb : fits acceptedBy rs b <;>
    cases hc : fits acceptedBy rs c <;> simp [ha,hb,hc,List.find?]

def encoded (code : Nat) :=
  let a := code % 16
  let b := code / 16 % 16
  let c := code / 256 % 16
  scan false a b c + 4 * scan true a b c

end SharedVersion
