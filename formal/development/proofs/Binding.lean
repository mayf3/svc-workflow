import Std

/- An incomplete receipt can agree with every checked field. The
   expected vector must be independently reconstructed. This abstracts the
   representations, not the collision resistance of a particular digest. -/
set_option autoImplicit false
namespace Binding

inductive Cell where
  | count (n : Nat)
  | bit (b : Bool)
  deriving DecidableEq

def loose : Cell → Nat
  | .count n => n
  | .bit true => 1
  | .bit false => 0

theorem zeroExit : loose (.count 0) = loose (.bit false) ∧ Cell.count 0 ≠ .bit false := by
  decide

structure Trace where
  address : Nat
  members : List Nat
  mode : Nat
  actual : Nat
  ablation : Nat
  audit : Nat
  pid : Nat
  tick : Nat
  status : Cell
  deriving DecidableEq

def partialCheck (r : Trace) : Bool := r.actual != r.ablation && loose r.status == 0

theorem differentIsInsufficient :
    ∃ real fake : Trace, partialCheck real = true ∧ partialCheck fake = true ∧
      real.address ≠ fake.address ∧ real.members ≠ fake.members ∧ real.actual ≠ fake.actual ∧
      real.audit ≠ fake.audit ∧ real.pid ≠ fake.pid ∧ real.status ≠ fake.status :=
  ⟨⟨3,[5,7,8],2,5,7,4,3,4,.count 0⟩,⟨0,[],0,0,1,0,0,0,.bit false⟩,by decide⟩

def wellFormed (r : Trace) : Prop :=
  r.pid > 1 ∧ r.tick > 0 ∧ r.actual ≠ r.ablation ∧ r.members ≠ [] ∧ r.status = .count 0

def check (expected got : Trace) : Bool := decide (got = expected)

theorem tied (expected got : Trace) (ok : check expected got = true) :
    got.address = expected.address ∧ got.members = expected.members ∧
    got.mode = expected.mode ∧ got.actual = expected.actual ∧ got.ablation = expected.ablation ∧
    got.audit = expected.audit ∧ got.pid = expected.pid ∧ got.tick = expected.tick ∧
    got.status = expected.status := by
  have : got = expected := of_decide_eq_true ok
  simp [this]

theorem grounded {expected got : Trace} (independent : wellFormed expected)
    (ok : check expected got = true) : wellFormed got :=
  (of_decide_eq_true ok : got = expected).symm ▸ independent

theorem selfReportIsInsufficient :
    ∃ got, check got got = true ∧ ¬ wellFormed got := by
  refine ⟨⟨0,[],0,0,0,0,0,0,.bit false⟩,by decide,?_⟩
  simp [wellFormed]

/- Exactness of the whole accepted set precludes a component that has
   been dropped, replaced or re-ordered. -/
def inspect (expected got : List Trace) : Bool :=
  match expected, got with
  | [], [] => true
  | r::rs, t::ts => check r t && inspect rs ts
  | _, _ => false

theorem complete (expected got : List Trace) : inspect expected got = true ↔ got = expected := by
  induction expected generalizing got with
  | nil => cases got <;> simp [inspect]
  | cons e es ih => cases got <;> simp [inspect, check, ih]

theorem omitted {xs ys : List Trace} (different : xs.length ≠ ys.length) :
    inspect xs ys = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  exact different (congrArg List.length ((complete xs ys).mp h).symm)

theorem timeline {x y z : Nat} (a : x < y) (b : y < z) :
    x < z ∧ x ≠ y ∧ y ≠ z ∧ z ≠ x := by omega

end Binding
