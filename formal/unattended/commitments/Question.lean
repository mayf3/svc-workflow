import Agent.Readback

/-!
Which observation would actually distinguish the possible histories?
We fix one original operation and model just the question "already applied?".
Permission to act and a fence still have to be checked separately. A clock,
a worker renewal and a local terminal state can agree in both histories.
-/
set_option autoImplicit false
namespace Question
open Agent.Readback

inductive Channel where
  | timer | lease | localClose | receiver
  deriving DecidableEq, Repr

inductive Access where
  | denied | ambiguous | decisive | incomplete
  deriving DecidableEq, Repr

def answer (a : Access) (applied : Bool) (q : Channel) (r : Option Bool) : Prop :=
  match q with
  | .receiver =>
    match a with
    | .denied => False
    | .ambiguous => r = none ∨ r = some applied
    | .decisive => r = some applied
    | .incomplete => applied = true ∧ r = some true
  | _ => r = none

def model (a : Access) : Model Bool Channel (Option Bool) Bool :=
  ⟨fun _ q => q ≠ .receiver ∨ a ≠ .denied,answer a, fun w decision => decision = w⟩

def both : Bool → Prop := fun _ => True

theorem first_need (a : Access) : ¬ Common (model a) both := by
  rintro ⟨action,win⟩
  have impossible : true = false := (win true trivial).symm.trans (win false trivial)
  contradiction

theorem shared_reply (a : Access) (h : a ≠ .decisive) (q : Channel)
    (can : Usable (model a) both q) : ∃ r, ∀ w, both w → (model a).reply w q r := by
  cases q with
  | timer | lease | localClose => exact ⟨none,fun _ _ => rfl⟩
  | receiver =>
    obtain ⟨legal,r,ok⟩ := can false trivial
    cases a with
    | decisive => contradiction
    | denied => simp [model] at legal
    | ambiguous => exact ⟨none,fun _ _ => Or.inl rfl⟩
    | incomplete => simp [model,answer] at ok

theorem no_amount_of_polling (a : Access) (h : a ≠ .decisive) (budget : Nat) :
    ¬ Solves (model a) both budget := by
  rw [shared_iff _ _ _ (shared_reply a h)]
  exact first_need _

theorem one_receipt (n : Nat) : Solves (model .decisive) both (n+1) := by
  refine ⟨.ask .receiver (fun r => .stop (r.getD false)), fun w _ => ?_⟩
  rw [Wins]
  refine ⟨Or.inr (by decide), ⟨some w,rfl⟩,fun r hr => ?_⟩
  change r = some w at hr
  rw [hr]
  rfl

theorem decision_iff (a : Access) (budget : Nat) :
    Solves (model a) both budget ↔ a = .decisive ∧ 0 < budget := by
  constructor
  · intro win
    have pos : 0 < budget := by
      cases budget with
      | zero => exact (first_need a ((zero_iff ..).mp win)).elim
      | succ _ => omega
    exact ⟨Classical.byContradiction fun h => no_amount_of_polling a h _ win,pos⟩
  · rintro ⟨rfl,pos⟩
    cases budget with
    | zero => omega
    | succ n => exact one_receipt n

/-- Alternative service contract. At most k timeouts in a fixed window,
then a response, with no world change, stale data, collision or revocation.
This additional assumption does not follow from the memoryless model. -/
def first : List (Option Bool) → Option Bool
  | [] => none
  | none::tail => first tail
  | some b::_ => some b

theorem timeout_prefix (n : Nat) (rest : List (Option Bool)) :
    first (List.replicate n none ++ rest) = first rest := by
  induction n with
  | zero => rfl
  | succ n ih => simp [List.replicate_succ,first,ih]

theorem bounded_read (k n : Nat) (bound : n ≤ k) (applied : Bool)
    (tail : List (Option Bool)) :
    let reads := List.replicate n (none : Option Bool) ++ some applied::tail
    first (reads.take (k+1)) = some applied ∧ first (reads.take n) = none := by
  dsimp
  induction n generalizing k with
  | zero => simp [first]
  | succ n ih =>
    cases k with
    | zero => omega
    | succ k =>
      simp only [List.replicate_succ,List.cons_append,List.take_succ_cons,first]
      exact ih k (by omega)

end Question
