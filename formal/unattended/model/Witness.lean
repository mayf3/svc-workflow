import Agent.Information

/- Abstract observations are the actual objects/identities. Instantiating
   them with digests needs faithful reads and collision-free comparisons
   on the measured sample. No hash is a proof of who ran a process. -/
set_option autoImplicit false
namespace Unattended.Witness

structure Turn where
  enter : Nat
  leave : Nat

def Linked (trace : Nat → Turn) (n : Nat) : Prop :=
  ∀ i, i < n → (trace (i+1)).enter = (trace i).leave

def Stays (trace : Nat → Turn) (n : Nat) : Prop :=
  ∀ i, i ≤ n → (trace i).leave = (trace i).enter

def shifted (i : Nat) : Turn :=
  if i = 0 then ⟨7,8⟩ else ⟨8,8⟩

theorem linked_alone_changes_root :
    Linked shifted 1 ∧ (shifted 1).leave ≠ (shifted 0).enter := by
  refine ⟨?_, by decide⟩
  intro i hi
  have e : i = 0 := by omega
  subst i
  rfl

theorem linked_and_stable (trace : Nat → Turn) (n : Nat)
    (links : Linked trace n) (same : Stays trace n) :
    ∀ k, k ≤ n → (trace k).enter = (trace 0).enter ∧ (trace k).leave = (trace 0).enter := by
  intro k
  induction k with
  | zero => exact fun le => ⟨rfl, same 0 le⟩
  | succ k ih =>
    intro le
    have start := (links k le).trans (ih (by omega)).2
    exact ⟨start, (same _ le).trans start⟩

structure Statement where
  root : Nat
  delivery : Nat
  seed : Nat
  progress : Nat
  image : Nat
  deriving DecidableEq

def agrees (worker external : Statement) : Bool := decide (worker = external)

theorem anchored_readback (worker external truth : Statement)
    (trusted : external = truth) :
    agrees worker external = true ↔ worker = truth := by
  simp [agrees, trusted]

theorem any_mismatch_rejects (x y : Statement)
    (mismatch : x.root ≠ y.root ∨ x.delivery ≠ y.delivery ∨ x.seed ≠ y.seed ∨
      x.progress ≠ y.progress ∨ x.image ≠ y.image) :
    agrees x y = false := by
  suffices x ≠ y by simp [agrees, this]
  intro e
  subst y
  simp at mismatch

theorem same_source_is_insufficient :
    ∃ worker outside truth : Statement,
      agrees worker outside = true ∧ worker ≠ truth :=
  ⟨⟨7,3,11,2,9⟩, ⟨7,3,11,2,9⟩, ⟨7,8,11,2,9⟩, rfl, by decide⟩

-- A mutation reverted before the next snapshot is invisible at both ends.
def interior (changed : Bool) (t : Nat) : Nat :=
  if changed && decide (t = 1) then 8 else 7

def endpoints (changed : Bool) := (interior changed 0, interior changed 2)

theorem no_continuous_attribution (judge : Nat × Nat → Bool) :
    ¬ (judge (endpoints true) = true ∧ judge (endpoints false) = false) :=
  Agent.Information.indistinguishable endpoints (fun truth choice => choice = truth)
    true false rfl (by simp) judge

end Unattended.Witness

#print axioms Unattended.Witness.linked_alone_changes_root
#print axioms Unattended.Witness.linked_and_stable
#print axioms Unattended.Witness.anchored_readback
#print axioms Unattended.Witness.any_mismatch_rejects
#print axioms Unattended.Witness.same_source_is_insufficient
#print axioms Unattended.Witness.no_continuous_attribution
