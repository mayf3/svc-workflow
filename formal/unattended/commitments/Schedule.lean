import Duty

/-!
Narrow successful payload changes via the scheduler test interface, with a
supplied expected revision. A scheduler revision and a workflow definition
version are distinct, including on rollback.
-/
set_option autoImplicit false
namespace Schedule

structure Job where
  id : Nat
  owner : Nat
  epoch : Nat
  stamp : Nat
  definition : Nat
  payload : Nat
  deriving DecidableEq, Repr

structure Update where
  key : Nat
  actor : Nat
  authorizedAcrossOwners : Bool
  expectedEpoch : Nat
  expectedStamp : Nat
  definition : Nat
  payload : Nat
  deriving DecidableEq, Repr

inductive Verdict where
  | denied | stale | applied
  deriving DecidableEq, Repr

def verdict (j : Job) (u : Update) : Verdict :=
  if u.key ≠ j.id ∨ (u.actor ≠ j.owner ∧ u.authorizedAcrossOwners = false)
  then .denied
  else if u.expectedEpoch ≠ j.epoch ∨ u.expectedStamp ≠ j.stamp
       then .stale else .applied

def change (j : Job) (u : Update) (stamp : Nat) : Job :=
  if verdict j u = .applied then
    {j with epoch := j.epoch+1, stamp := stamp, definition := u.definition, payload := u.payload}
  else j

theorem authorized_and_current (j : Job) (u : Update) :
    verdict j u = .applied ↔ u.key = j.id ∧ (u.actor = j.owner ∨ u.authorizedAcrossOwners = true) ∧
      u.expectedEpoch = j.epoch ∧ u.expectedStamp = j.stamp := by
  by_cases key : u.key = j.id
  · by_cases actor : u.actor = j.owner
    · by_cases epoch : u.expectedEpoch = j.epoch <;> simp [verdict,key,actor,epoch]
    · cases h : u.authorizedAcrossOwners <;>
        by_cases epoch : u.expectedEpoch = j.epoch <;> simp [verdict,key,actor,h,epoch]
  · simp [verdict,key]

theorem denied_unchanged (j : Job) (u : Update) (t : Nat)
    (rejected : verdict j u ≠ .applied) : change j u t = j := if_neg rejected

theorem no_lost_update (j : Job) (u other : Update) (t : Nat)
    (won : verdict j u = .applied) (same : other.expectedEpoch = j.epoch) :
    verdict (change j u t) other ≠ .applied := by
  intro h
  have clash := ((authorized_and_current _ _).mp h).2.2.1
  simp [same,change,won] at clash

def own (j : Job) (target body : Nat) : Update :=
  ⟨j.id,j.owner,false,j.epoch,j.stamp,target,body⟩

theorem own_applies (j : Job) (target body : Nat) :
    verdict j (own j target body) = .applied := by simp [verdict, own]

def roundTrip (j : Job) (target body t1 t2 : Nat) :=
  let new := change j (own j target body) t1
  change new (own new j.definition j.payload) t2

theorem rollback_fresh (j : Job) (target body t1 t2 : Nat) :
    roundTrip j target body t1 t2 = { j with epoch := j.epoch+2, stamp := t2 } := by
  simp [roundTrip,change,own_applies]
  exact ⟨rfl, rfl⟩

theorem delayed_request_stays_stale (j : Job) (target body t1 t2 : Nat) :
    verdict (roundTrip j target body t1 t2) (own j target body) = .stale := by
  rw [rollback_fresh]
  simp [verdict,own]

/-- Independent checks, all referring to the new execution and its artifact.
A change to a pointer or success from another run is insufficient. -/
structure Run where
  binding : Job
  compatible : Bool
  executionConfirmed : Bool
  persisted : Bool
  notification : Bool
  creations : Nat
  trusted : Bool
  deriving DecidableEq

def verified (j : Job) (r : Run) :=
  decide (r.binding = j) && r.trusted && r.compatible && r.executionConfirmed &&
    r.persisted && r.notification && decide (r.creations = 1)

theorem confirmed_iff (j : Job) (r : Run) :
    verified j r = true ↔ r.binding = j ∧ r.trusted = true ∧ r.compatible = true ∧
      r.executionConfirmed = true ∧ r.persisted = true ∧ r.notification = true ∧ r.creations = 1 := by
  simp [verified,and_assoc]

theorem earlier_run_cannot_validate (j : Job) (r : Run) (target body stamp : Nat)
    (prior : r.binding = j) :
    verified (change j (own j target body) stamp) r = false := by
  have changed : r.binding ≠ change j (own j target body) stamp := by
    intro eq
    have ep := congrArg Job.epoch eq
    simp [change,prior,own_applies] at ep
  simp [verified,changed]

theorem duplicate_or_missing (j : Job) (r : Run) (n : r.creations ≠ 1) :
    verified j r = false := by simp [verified,n]

end Schedule
