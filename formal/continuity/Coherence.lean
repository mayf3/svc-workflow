import Std
/-! Necessary consistency conditions. Native permission, provenance and atomic
    consumption are separate obligations. An unverified input proves nothing. -/
set_option autoImplicit false

namespace Obligation.Coherence

structure Case where
  managed : Bool
  review : Bool
  linked : Option Bool
  binding : Bool
  accepted : Bool
  closed : Bool
  resolution : Bool
  openRemedy : Bool
  deriving DecidableEq

def coherent (c : Case) : Bool :=
  (c.managed == c.review) &&
  (c.linked == some c.binding) &&
  (!c.managed || c.binding) &&
  (!c.accepted || c.binding) &&
  (c.closed == c.resolution) &&
  (!c.closed || !c.openRemedy)

def ownerGate (c : Case) := coherent c && !c.closed && c.openRemedy
def resumeGate (c : Case) := coherent c && c.closed && (!c.binding || c.accepted)

theorem managed_binding {c : Case} (m : c.managed = true) (ok : ownerGate c = true) :
    c.review = true ∧ c.linked = some true ∧ c.binding = true ∧ c.resolution = false := by
  simp [ownerGate,coherent,m] at ok
  rcases ok with ⟨⟨⟨⟨⟨⟨⟨r,l⟩,b⟩,_⟩,j⟩,_⟩,c⟩,_⟩
  exact ⟨r,l.trans (congrArg some b),b,j.symm.trans c⟩

theorem legacy_possible :
    ownerGate ⟨false,false,some false,false,false,false,false,true⟩ = true := by decide

theorem escalation_before_acceptance :
    ownerGate ⟨true,true,some true,true,false,false,false,true⟩ = true := by decide

theorem resume_no_open {c : Case} (ok : resumeGate c = true) :
    c.resolution = true ∧ c.openRemedy = false ∧ c.closed = true := by
  simp [resumeGate,coherent] at ok
  rcases ok with ⟨⟨⟨⟨_,j⟩,h⟩,closed⟩,_⟩
  exact ⟨j.symm.trans closed,h.resolve_left (by simp [closed]),closed⟩

theorem cannot_both (c : Case) :
    ¬ (ownerGate c = true ∧ resumeGate c = true) := by
  cases h : c.closed <;> simp [ownerGate,resumeGate,h]

theorem inconsistent_legacy {c : Case} (plain : c.managed = false) (extra : c.review = true) :
    ownerGate c = false ∧ resumeGate c = false := by
  simp [ownerGate,resumeGate,coherent,plain,extra]

inductive Effect where
  | applied | denied | absent | unknown
  deriving DecidableEq, Repr

/-- Outer labels are deliberately ignored. The evidence list below contains
    only authenticated current observations in one installation/domain. -/
structure Record where
  outer : Nat
  root : Nat
  op : Nat
  effect : Effect
  deriving DecidableEq

def matchesKey (r o : Nat) (p : Record) := p.root == r && p.op == o

def uniqueApplied (r o : Nat) (xs : List Record) :=
  match xs.filter (matchesKey r o) with
  | [x] => decide (x.effect = Effect.applied)
  | _ => false

theorem no_conflict {r o : Nat} {xs : List Record} (confirmed : uniqueApplied r o xs = true)
    {x : Record} (present : x ∈ xs) (bound : matchesKey r o x = true) :
    x.effect = Effect.applied := by
  have member := List.mem_filter.mpr (And.intro present bound)
  unfold uniqueApplied at confirmed
  split at confirmed
  · rename_i a e
    rw [e] at member
    have eq : x = a := by simpa using member
    exact eq.symm ▸ of_decide_eq_true confirmed
  · contradiction

theorem misplaced_conflict (other : Effect) :
    let a : Record := ⟨1,1,1,.applied⟩
    let b : Record := ⟨2,1,1,other⟩
    uniqueApplied 1 1 [a] = true ∧ uniqueApplied 1 1 [a,b] = false := by
  simp [uniqueApplied,matchesKey]

theorem unrelated_effect (other : Effect) :
    uniqueApplied 1 1 [⟨1,1,1,.applied⟩,⟨2,2,1,other⟩] = true := by
  simp [uniqueApplied,matchesKey]

/-- Multiple copies of one verified fact do not outvote a contradictory one.
    A question is eligible only after the underlying effect is unambiguous. -/
def consistent (xs : List Effect) : Bool :=
  match xs with
  | [] => false
  | v::vs => vs.all (fun x => decide (x=v))

def ask (xs : List Effect) (necessary : Bool) :=
  necessary && consistent xs && !xs.contains .unknown && !xs.contains .applied

theorem alternate_blocks_question (a b : Effect) (rest : List Effect)
    (different : a ≠ b) (sole : Bool) :
    ask (a::b::rest) sole = false := by
  simp [ask,consistent,Ne.symm different]

theorem no_ask_after_effect (xs : List Effect) (h : Effect.applied ∈ xs) (sole : Bool) :
    ask xs sole = false := by
  simp [ask,h]

def assisted (answers traces : List Nat) (root : Nat) :=
  (answers ++ traces).contains root

theorem positive_union (answers traces : List Nat) (root : Nat) :
    assisted answers traces root = true ↔ root ∈ answers ∨ root ∈ traces := by
  simp [assisted]

theorem partial_never_erased (answers traces more : List Nat) (root : Nat)
    (seen : assisted answers traces root = true) :
    assisted answers (traces ++ more) root = true := by
  rw [positive_union] at seen ⊢
  exact seen.imp_right (fun h => List.mem_append_left _ h)

end Obligation.Coherence
