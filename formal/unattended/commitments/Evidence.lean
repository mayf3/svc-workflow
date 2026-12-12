import ResponsibilityEvidence
import Cohort

/-!
Adapter for the independently checked single-deliverable model in this service.
The registry is resolved by the authority on the whole scope. It must be total
for a positive verdict, immutable across transfer, and not supplied by a worker.
This particular policy requires different effect and review authorities.
-/
set_option autoImplicit false
namespace Evidence
open Duty Cohort Research.ResponsibilityEvidence

abbrev Registry := Scope → Option Order

structure Audit where
  registry : Registry
  journals : Journals
  effectRef : Ref
  reviewRef : Ref
  artifact : Nat
  permissionAtExecution : Bool
  accounted : Bool
  revoked : Bool
  conflicted : Bool

def view (a : Audit) (s : Scope) (o : Order) : Cohort.Record :=
  let produced := decide (readEffect a.journals o a.effectRef = some a.artifact)
  let checked := decide (o.host ≠ o.reviewer ∧
    accept a.journals o a.effectRef a.reviewRef = some a.artifact)
  ⟨⟨s, ⟨s.operation,produced,true⟩, produced, a.revoked, a.conflicted⟩,
   a.permissionAtExecution, checked, a.accounted, 0⟩

def index (a : Audit) : Ledger := fun s => (a.registry s).map (view a s)

def valid (a : Audit) (s : Scope) (o : Order) : Prop :=
  a.registry s = some o ∧
  a.permissionAtExecution = true ∧ a.accounted = true ∧
  a.revoked = false ∧ a.conflicted = false ∧ o.host ≠ o.reviewer ∧
  a.effectRef.issuer = o.host ∧
  a.journals.effects a.effectRef = some ⟨o.original, .produced a.artifact⟩ ∧
  a.reviewRef.issuer = o.reviewer ∧
  a.journals.reviews a.reviewRef = some
    ⟨o.original, o.criterion, o.beneficiary, a.effectRef, a.artifact, .approved⟩

/-- One joined proof of delivery. Every field of the original operation in
the service model, including its attempt and payload digest, must match. -/
theorem settled_iff (a : Audit) (s : Scope) :
    done s (index a) = true ↔ ∃ o, valid a s o := by
  cases reg : a.registry s with
  | none => simp [done,index,reg,valid]
  | some o =>
    have converted : done s (index a) = accepted s (view a s o) := by
      unfold done index
      rw [reg]
      rfl
    rw [converted,accepted_iff,observation_iff]
    simp only [view,decide_eq_true_eq,valid,reg,Option.some.injEq,
      acceptance_iff,effect_iff,true_and,and_true,exists_eq_left']
    constructor
    · rintro ⟨⟨_,nr,nc,_,_⟩,p,⟨sep,⟨e,h⟩,v,r⟩,acc⟩
      exact ⟨p,acc,nr,nc,sep,e,h,v,r⟩
    · rintro ⟨p,acc,nr,nc,sep,e,h,v,r⟩
      exact ⟨⟨⟨e,h⟩,nr,nc,e,h⟩,p,⟨sep,⟨e,h⟩,v,r⟩,acc⟩

theorem incomplete_review (a : Audit) (s : Scope)
    (noneFound : a.journals.reviews a.reviewRef = none) : done s (index a) = false := by
  cases h : done s (index a) with
  | false => rfl
  | true =>
    obtain ⟨_,_,_,_,_,_,_,_,_,_,review⟩ := (settled_iff a s).mp h
    rw [noneFound] at review
    contradiction

theorem credit_lost (a : Audit) (s : Scope) :
    done s (index {a with revoked := true}) = false := by
  cases h : done s (index {a with revoked := true}) with
  | false => rfl
  | true =>
    obtain ⟨_,_,_,_,bad,_⟩ := (settled_iff _ s).mp h
    contradiction

/-- Distinct roots can have distinct references, recipients and authorities. -/
def joined (xs : Scope → Audit) : Ledger := fun s => index (xs s) s

theorem cohort_zero (xs : Scope → Audit) (ss : List Scope) :
    debt (joined xs) ss = 0 ↔ ∀ s ∈ ss, ∃ o, valid (xs s) s o := by
  rw [zero_iff]
  constructor
  · intro h s hs
    exact (settled_iff _ _).mp (h s hs)
  · intro h s hs
    exact (settled_iff _ _).mpr (h s hs)

end Evidence
