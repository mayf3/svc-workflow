import Boot

/-!
An empty page of actionable work is compatible with an empty population, a
filtered population, and a missing page. Require a separately obtained,
authoritative prefix of the receipt log, including a high water mark for
new arrivals, before any aggregate can be certified. A projection which
drops an original scope is not admissible, even when the store reports OK.
-/
set_option autoImplicit false
namespace Roster
open Duty Cohort

structure Anchor where
  authority : Nat
  through : Nat
  roots : List Scope
  deriving DecidableEq

def matchesAt (a b : Anchor) : Prop :=
  a.authority = b.authority ∧ a.through = b.through ∧
  a.roots.Nodup ∧ b.roots.Nodup ∧
  (∀ s ∈ a.roots, s ∈ b.roots) ∧ (∀ s ∈ b.roots, s ∈ a.roots)

instance (a b : Anchor) : Decidable (matchesAt a b) := by
  unfold matchesAt
  infer_instance

def report (live : Option Anchor) (listed : Anchor) (epoch : Nat) (sample : Boot.Sample) :=
  match live with
  | none => none
  | some a => if matchesAt a listed then Boot.read a.roots epoch sample else none

theorem certified (a b : Anchor) (epoch : Nat) (sample : Boot.Sample) :
    report (some a) b epoch sample = some 0 ↔ matchesAt a b ∧
      ∃ x, sample = .seen epoch x ∧ ∀ s ∈ a.roots, done s x = true := by
  by_cases ok : matchesAt a b <;> simp [report,ok,Boot.zero_needs_observation]

theorem no_authority (b : Anchor) (e : Nat) (x : Boot.Sample) :
    report none b e x = none := rfl

theorem stale_or_filtered (a b : Anchor) (epoch : Nat) (sample : Boot.Sample)
    (bad : a.through ≠ b.through ∨ a.authority ≠ b.authority ∨
        ¬b.roots.Nodup ∨ ∃ s ∈ a.roots, s ∉ b.roots) :
    report (some a) b epoch sample = none := by
  have no : ¬matchesAt a b := by
    rintro ⟨auth,cursor,_,unique,all,_⟩
    rcases bad with h|h|h|⟨s,ha,hb⟩
    · exact h cursor
    · exact h auth
    · exact h unique
    · exact hb (all s ha)
  simp [report,no]

theorem empty_view_insufficient (s : Scope) (epoch : Nat) :
    let a : Anchor := ⟨1,3,[s]⟩
    let b : Anchor := ⟨1,3,[]⟩
    let x := Boot.Sample.seen epoch (fun _ => none)
    Boot.read b.roots epoch x = some 0 ∧ report (some a) b epoch x = none ∧
      report (some a) a epoch x = some 1 ∧ report (some b) b epoch x = some 0 := by
  simp [Boot.read,report,matchesAt,debt,unitDebt,done]

theorem append_debt (x : Ledger) (original incoming : List Scope) :
    debt x (original ++ incoming) = debt x original + debt x incoming := by
  induction original with
  | nil => simp [debt]
  | cons s ss ih => simp [debt,ih,Nat.add_assoc]

theorem both_batches (x : Ledger) (original incoming : List Scope) :
    debt x (original ++ incoming) = 0 ↔ debt x original = 0 ∧ debt x incoming = 0 := by
  rw [append_debt]
  omega

theorem no_exchange_of_credit (x : Ledger) (original incoming : List Scope)
    (old : 0 < debt x original) : 0 < debt x (original ++ incoming) := by
  rw [append_debt]
  omega

theorem revocation_on_fixed_scope (a b : Anchor) (epoch : Nat)
    (s : Scope) (x : Ledger) (registered : s ∈ a.roots)
    (r : Cohort.Record) (recorded : x s = some r) (withdrawn : r.outcome.revoked = true) :
    report (some a) b epoch (.seen epoch x) ≠ some 0 := by
  intro h
  obtain ⟨_,y,eq,all⟩ := (certified ..).mp h
  cases eq
  have pos := retraction_reopens recorded withdrawn
  have zero := (unit_zero _ _).mpr (all s registered)
  omega

end Roster
