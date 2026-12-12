import Std
/-! The canonical tagged payload identifier, retry lineage, graph identity,
    and exact authority coordinates. We make no hash collision claim. -/
set_option autoImplicit false

namespace Obligation.Lineage

abbrev Text := List Char
def marker : Text := "sha256:".toList

def rawOK (xs : Text) : Bool :=
  xs.length == 64 &&
    xs.all (fun c => "0123456789abcdef".toList.contains c) &&
    xs.any (· != '0')

def parse (wire : Text) : Option Text :=
  if wire.take marker.length = marker ∧ rawOK (wire.drop marker.length) = true then
    some (wire.drop marker.length)
  else none

theorem parse_iff (value wire : Text) :
    parse wire = some value ↔ wire = marker ++ value ∧ rawOK value = true := by
  constructor
  · intro h
    unfold parse at h
    split at h
    · rename_i hp
      have e := Option.some.inj h
      rw [←e, ←hp.1] -- replace the marker only in the reconstructed wire below
      simpa [hp.1] using And.intro (List.take_append_drop marker.length wire).symm hp.2
    · contradiction
  · rintro ⟨rfl,h⟩
    simp only [parse, List.take_left, List.drop_left, h, and_self, if_true]

theorem distinct_wire {w₁ w₂ d : Text}
    (a : parse w₁ = some d) (b : parse w₂ = some d) : w₁ = w₂ :=
  ((parse_iff d w₁).1 a).1.trans ((parse_iff d w₂).1 b).1.symm

theorem take_without_check_loses_algorithm (d : Text) :
    let other := "broken:".toList ++ d
    other.drop marker.length = (marker ++ d).drop marker.length ∧
    parse other = none := by
  have k : marker.length = "broken:".toList.length := by decide
  have bad : "broken:".toList ≠ marker := by decide
  dsimp only
  constructor
  · rw [List.drop_left, k, List.drop_left]
  · unfold parse
    rw [k,List.take_left,if_neg (fun h => bad h.1)]

theorem tagged_not_bare (d : Text) (ok : rawOK d = true) :
    rawOK (marker ++ d) = false := by
  have h : d.length = 64 := by
    simp [rawOK] at ok
    exact ok.1.1
  have l : marker.length = 7 := by decide
  simp [rawOK, List.length_append, l, h]

structure Native where
  job : Nat
  revision : Nat
  occurrence : Nat
  run : Nat
  request : Nat
  idempotency : Nat
  payload : Nat
  parent : Option Nat
  slot : Option Nat
  deriving DecidableEq, Repr

def root (r : Native) : Prop :=
  r.parent = none ∧ r.slot ≠ none ∧ r.request = r.idempotency

def retry (r s : Native) : Prop :=
  s.job = r.job ∧ s.revision = r.revision ∧ s.payload = r.payload ∧
  s.parent = some r.occurrence ∧ s.slot = none ∧
  s.request = s.idempotency ∧ s.run ≠ r.run ∧ s.request ≠ r.request ∧
  s.occurrence ≠ r.occurrence

inductive Line (first : Native) : Native → Prop
  | start : root first → Line first first
  | next {a b} : Line first a → retry a b → Line first b

theorem retry_invariant {a b : Native} (l : Line a b) :
    b.job = a.job ∧ b.revision = a.revision ∧ b.payload = a.payload ∧
    b.request = b.idempotency := by
  induction l with
  | start r => exact ⟨rfl,rfl,rfl,r.2.2⟩
  | next _ edge ih =>
    rcases edge with ⟨j,v,h,_,_,q,_⟩
    exact ⟨j.trans ih.1,v.trans ih.2.1,h.trans ih.2.2.1,q⟩

theorem wrong_parent {a b : Native} (h : a.run ≠ a.occurrence)
    (bad : b.parent = some a.run) : ¬ retry a b :=
  fun r => h (Option.some.inj (bad.symm.trans r.2.2.2.1))

theorem retry_not_slot {a b : Native} (e : retry a b) : ¬ root b :=
  fun r => (Option.noConfusion (e.2.2.2.1.symm.trans r.1))

structure Definition where
  family : Nat
  version : Nat
  graph : Nat
  rules : Nat
  deriving DecidableEq

theorem graph_alone_not_definition :
    ∃ a b : Definition, a.family = b.family ∧ a.graph = b.graph ∧
    a.rules ≠ b.rules ∧ a.version ≠ b.version :=
  ⟨⟨1,9,2,3⟩,⟨1,10,2,4⟩,by decide⟩

structure Source where
  expected : Nat
  tree : Nat
  tested : Nat
  verified : Bool
  passes : Bool
  deriving DecidableEq

def arrived (r : Source) : Bool :=
  r.verified && r.passes && r.expected == r.tested

theorem other_test_not_bound {r : Source} (bad : r.tested ≠ r.expected) :
    arrived r = false := by
  simp [arrived,Ne.symm bad]

theorem passing_tree_alone :
    ∃ x y : Source, x.tree = y.tree ∧ x.passes = true ∧ y.passes = true ∧
      arrived x = true ∧ arrived y = false :=
  ⟨⟨1,7,1,true,true⟩,⟨1,7,2,true,true⟩,by decide⟩

end Obligation.Lineage
