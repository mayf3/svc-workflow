import Observation

/- A single claim with a bounded series of proposals. An engine error or
   downstream refusal after public acceptance is outside the retry branch. -/
set_option autoImplicit false
namespace Failover

inductive Result where
  | reject | deliver | blocked | unknown
deriving DecidableEq

open Result

def success : Nat → List Result → Bool
  | _, [] => false
  | 0, _ => false
  | _+1, deliver::_ => true
  | n+1, reject::rest => success n rest
  | _+1, _::_ => false

def reachable (fuel : Nat) (stream : List Result) : Prop :=
  ∃ k, k < fuel ∧ stream[k]? = some deliver ∧
        ∀ j, j < k → stream[j]? = some reject

theorem condition (fuel : Nat) (stream : List Result) :
    success fuel stream = true ↔ reachable fuel stream := by
  induction fuel generalizing stream with
  | zero =>
      cases stream <;> simp [success, reachable]
  | succ n ih =>
      cases stream with
      | nil => simp [success,reachable]
      | cons x xs =>
          constructor
          · intro h
            cases x with
            | deliver => exact ⟨0,Nat.zero_lt_succ n,rfl,by intro; omega⟩
            | reject =>
                obtain ⟨k,lt,hit,prior⟩ := (ih xs).mp (by simpa [success] using h)
                refine ⟨k+1,by omega,hit,?_⟩
                rintro (_|j) hj
                · rfl
                · exact prior j (by omega)
            | blocked | unknown => simp [success] at h
          · rintro ⟨(_|k),lt,hit,prior⟩
            · simp at hit
              simp [hit,success]
            · have h := prior 0 (by omega)
              simp at h
              rw [h,success]
              exact (ih xs).mpr ⟨k,by omega,hit,fun j hj => prior (j+1) (by omega)⟩

theorem hit_after_two (rest : List Result) :
    success 4 (reject::reject::deliver::rest) = true := rfl

theorem second_chance (rest : List Result) :
    success 4 (reject::reject::reject::deliver::rest) = true := rfl

theorem no_extra_fuel (rest : List Result) :
    success 4 (reject::reject::reject::reject::rest) = false := by cases rest <;> rfl

theorem no_progress_from_weakness (n : Nat) :
    success n (List.replicate n reject) = false := by
  induction n with
  | zero => rfl
  | succ n ih => simpa [List.replicate_succ, success] using ih

theorem apparent_success_can_block :
    success 4 [reject,blocked,deliver,deliver] = false ∧
    success 4 [reject,unknown,deliver,deliver] = false ∧
    success 4 [reject,reject,deliver,deliver] = true := by decide

structure Owner where
  writer : Nat
  intent : Nat
  command : Nat
  scope : Nat
deriving DecidableEq

structure Event where
  owner : Owner
  idx : Nat
  supplier : Observation.Action
  paid : Nat
  left : Nat
deriving DecidableEq

def allowed (o : Owner) (spent : Nat) (e : Event) : Prop :=
  spent < 4 ∧ e = ⟨o,spent,Observation.route true true spent,spent+1,3-spent⟩

theorem budget (o : Owner) (spent : Nat) (e : Event) (h : allowed o spent e) :
    e.paid = spent+1 ∧ e.left + e.paid = 4 ∧ e.left < 4-spent := by
  rcases h with ⟨h,rfl⟩
  dsimp
  omega

theorem unique (o : Owner) (n : Nat) (x y : Event) (hx : allowed o n x) (hy : allowed o n y) :
    x = y := hx.2.trans hy.2.symm

theorem handoff (o : Owner) (a b : Event) (x : allowed o 1 a) (y : allowed o 2 b) :
    a.owner = b.owner ∧ a.supplier = .base ∧ b.supplier = .alternate ∧
    a.left = b.left + 1 ∧ a.paid = b.idx := by
  rw [x.2,y.2]
  exact ⟨rfl,rfl,rfl,rfl,rfl⟩

theorem rejectsForeign (o t : Owner) (n : Nat) (e : Event) (a : allowed o n e)
    (diff : t ≠ o) : ¬ allowed t n e := by
  intro b
  have h := congrArg Event.owner (b.2.symm.trans a.2)
  exact diff h

theorem rejectsReplay (o : Owner) (n : Nat) (e : Event) (a : allowed o n e) :
    ¬ allowed o (n+1) e := by
  intro b
  have h := congrArg Event.idx (a.2.symm.trans b.2)
  simp at h

theorem exhaustion (o : Owner) (n : Nat) (e : Event) (stop : 4 ≤ n) :
    ¬ allowed o n e := fun h => (Nat.not_lt.mpr stop) h.1

def result (x : Nat) : Result :=
  match x%4 with
  | 0 => reject
  | 1 => deliver
  | 2 => blocked
  | _ => unknown

def schedule (k : Nat) := [result k,result (k/4),result (k/16),result (k/64)]
def observedSwitch (k : Nat) : Bool := decide (result k = reject ∧ result (k/4) = reject)
def coded (k : Nat) := (success 4 (schedule k)).toNat + 2*(observedSwitch k).toNat

end Failover
