import Std
/-! Frozen-batch accounting. "Unattended" requires a positive independent
    observation covering the full end of the batch. Evidence about accepted
    personal input survives changes of issue, version and later outcome. -/
set_option autoImplicit false

namespace Obligation.Assurance

structure Ticket where
  membership : Nat
  acceptedAt : Nat
  settledAt : Nat
  delivered : Bool
  settled : Bool
  answer : Bool
  deriving DecidableEq

def endAt (p : Ticket) := max p.membership (max p.acceptedAt p.settledAt)
def earned (p : Ticket) := p.delivered && p.settled
def debt (ps : List Ticket) := (ps.filter (fun p => !earned p)).length
def covered (ps : List Ticket) (t : Nat) := ps.all (fun p => decide (endAt p ≤ t))
def clear (ps : List Ticket) := !ps.isEmpty && ps.all earned
def alone (ps : List Ticket) (t : Nat) (authentic help : Bool) :=
  clear ps && authentic && covered ps t && !help && !(ps.any Ticket.answer)

theorem nonempty : clear [] = false ∧ debt [] = 0 := by decide

theorem debt_zero (ps : List Ticket) :
    debt ps = 0 ↔ ∀ p ∈ ps, earned p = true := by
  induction ps with
  | nil => simp [debt]
  | cons x xs ih =>
    cases h : earned x <;> simp [debt,h] at ih ⊢

theorem clear_iff (ps : List Ticket) :
    clear ps = true ↔ ps ≠ [] ∧ debt ps = 0 := by
  cases ps <;> simp [clear,List.all_eq_true,debt_zero]

theorem complete_at (ps : List Ticket) (t : Nat) :
    covered ps t = true ↔ ∀ p ∈ ps,
      p.membership ≤ t ∧ p.acceptedAt ≤ t ∧ p.settledAt ≤ t := by
  simp [covered, List.all_eq_true,endAt, Nat.max_le]

theorem stale_not_closed {ps : List Ticket} {p : Ticket} {t : Nat}
    (m : p ∈ ps) (early : t < p.settledAt) (authentic help : Bool) :
    alone ps t authentic help = false := by
  have gap : covered ps t ≠ true := by
    intro h
    exact (Nat.not_le_of_gt early) (((complete_at ps t).1 h p m).2.2)
  simp [alone,Bool.not_eq_true _ |>.mp gap]

theorem past_help_survives {ps : List Ticket} {p : Ticket} (m : p ∈ ps)
    (a : p.answer = true) (t : Nat) (authentic help : Bool) :
    alone ps t authentic help = false := by
  have witnessed : ps.any Ticket.answer = true := List.any_eq_true.mpr ⟨p,m,a⟩
  simp [alone,witnessed]

theorem receipt_needed (ps : List Ticket) (t : Nat) :
    alone ps t false false = false := by simp [alone]

theorem debt_append (xs ys : List Ticket) :
    debt (xs ++ ys) = debt xs + debt ys := by simp [debt,List.filter_append]

theorem cannot_pay_with_another (xs ys : List Ticket) (missing : 0 < debt xs) :
    clear (xs ++ ys) = false := by
  have nz : debt (xs ++ ys) ≠ 0 := by rw [debt_append]; omega
  cases e : clear (xs ++ ys) with
  | false => rfl
  | true => exact False.elim (nz ((clear_iff _).mp e).2)

def hr (life active agent : Bool) := life && active && agent
theorem hr_fields_independent :
    hr true true true = true ∧ hr false true true = false ∧
    hr true false true = false ∧ hr true true false = false := by decide

theorem human_not_absent : hr true true false = false ∧ (true && true) = true := by decide

/-- Closing a case is allowed before rejoining. Old attempts with no
    positive end never become eligible by repeatedly polling the same state. -/
def rejoin (closed exactEnd current unused : Bool) :=
  closed && exactEnd && current && unused

theorem no_timer_recovery (t : Nat) (closed current unused : Bool) :
    (List.replicate t (rejoin closed false current unused)).any id = false := by
  induction t with
  | zero => rfl
  | succ n ih => simp [List.replicate_succ, rejoin] at ih ⊢

theorem consumed_once (ended live : Bool) :
    rejoin true ended live false = false := by simp [rejoin]

def question (sole blocked known alternative : Bool) :=
  sole && blocked && known && !alternative

theorem alternative_suppresses (sole blocked known : Bool) :
    question sole blocked known true = false := by simp [question]

theorem unknown_not_question (sole blocked alternative : Bool) :
    question sole blocked false alternative = false := by simp [question]

/-- A wire sequence carries order, multiplicity and value. The host's container
    kind (tuple or JSON array) is a representation detail. -/
inductive Container where
  | tuple : List Nat → Container
  | array : List Nat → Container
  deriving DecidableEq

def wire : Container → List Nat
  | .tuple xs | .array xs => xs

theorem carrier_not_semantic (xs : List Nat) :
    Container.tuple xs ≠ Container.array xs ∧
      wire (.tuple xs) = wire (.array xs) := by simp [wire]

theorem exact_elements (xs ys : List Nat) :
    wire (.tuple xs) = wire (.array ys) ↔ xs = ys := Iff.rfl

end Obligation.Assurance
