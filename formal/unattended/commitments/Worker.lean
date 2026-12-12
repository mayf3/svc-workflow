import Duty

/-!
Restricted projection of the worker: the row is selected, its lease expires,
the instance is live and unarchived, and no concurrent writer changes the row.
Evidence is unknown, the original visit has one active owner. The case bit is
for that visit. No conclusion depends on polling at any fixed wall time.
-/
set_option autoImplicit false
namespace Worker

structure Row where
  epoch : Nat
  activeCase : Bool
  ledgerOpen : Bool
  effect : Option Bool
  wakes : Nat
  deriving DecidableEq, Repr

def start (active : Bool) : Row := ⟨0,active,true,none,0⟩

def expired (r : Row) : Row :=
  if r.ledgerOpen && r.effect.isNone then
    {r with epoch := r.epoch + 1, wakes := if r.activeCase then r.wakes + 1 else r.wakes}
  else r

def repeatExpiry (active : Bool) : Nat → Row
  | 0 => start active
  | n+1 => expired (repeatExpiry active n)

theorem lease_trace (active : Bool) (n : Nat) :
    repeatExpiry active n = ⟨n,active,true,none,if active then n else 0⟩ := by
  induction n with
  | zero => simp [repeatExpiry,start]
  | succ n ih =>
    rw [repeatExpiry,ih]
    cases active <;> rfl

theorem churn (n : Nat) :
    (repeatExpiry false n).epoch = n ∧ (repeatExpiry false n).ledgerOpen = true ∧
    (repeatExpiry false n).wakes = 0 ∧ (repeatExpiry false n).effect = none := by
  simp [lease_trace]

theorem wakes_can_also_stall (n : Nat) :
    (repeatExpiry true n).wakes = n ∧ (repeatExpiry true n).effect = none ∧
    (repeatExpiry true n).ledgerOpen = true := by simp [lease_trace]

/-- Separate close-ac operation, after actor and original visit checks. -/
def close (r : Row) (epoch : Nat) (activationClosed : Bool) : Row :=
  if r.ledgerOpen && decide (r.epoch = epoch) && activationClosed then
    {r with ledgerOpen := false}
  else r

theorem close_iff (r : Row) (epoch : Nat) (ac : Bool) (live : r.ledgerOpen = true) :
    (close r epoch ac).ledgerOpen = false ↔ r.epoch = epoch ∧ ac = true := by
  simp [close,live]
  split <;> simp_all

theorem close_preserves_evidence (r : Row) (e : Nat) (ac : Bool) :
    (close r e ac).effect = r.effect := by
  unfold close
  split <;> rfl

theorem close_unknown (n : Nat) :
    let r := repeatExpiry false n
    (close r n true).ledgerOpen = false ∧ (close r n true).effect = none ∧
    close (close r n true) n true = close r n true := by
  simp [lease_trace,close]

theorem stale_after_takeover (n : Nat) :
    close (repeatExpiry false (n+1)) n true = repeatExpiry false (n+1) := by
  simp [lease_trace,close]

/-- Proposed conservation test. A technical ticket can retire one local row,
but cannot discharge an unresolved *original* operation. The successor must
hold the entire binding and the unaffected budget, not merely an owner role. -/
def canTransfer (h : Duty.Holder) (o : Duty.Offer) (now : Nat)
    (u : Duty.Support) : Bool :=
  (Duty.observed h.scope u).isSome || decide (Duty.Valid h o now)

theorem unresolved_requires_ticket (h : Duty.Holder) (o : Duty.Offer) (now : Nat)
    (u : Duty.Support) (unresolved : Duty.observed h.scope u = none)
    (moved : canTransfer h o now u = true) :
    Agent.Progress.retained h.scope.operation now o.ticket = true ∧
    (Duty.shift h o now).scope = h.scope ∧ (Duty.shift h o now).debtor = o.successor ∧
    Duty.observed (Duty.shift h o now).scope u = none := by
  have ok : Duty.Valid h o now := by simpa [canTransfer,unresolved] using moved
  have ack := ok.2.2.2.2.2.1
  exact ⟨ack,(Duty.immutable h o now).1,by simp [Duty.shift,ok],
    by rw [(Duty.immutable h o now).1,unresolved]⟩

theorem no_silent_disposal (h : Duty.Holder) (o : Duty.Offer) (now : Nat)
    (u : Duty.Support) (unresolved : Duty.observed h.scope u = none)
    (noOwner : o.ticket.acceptedBy = none) : canTransfer h o now u = false := by
  have no : ¬ Duty.Valid h o now := by
    intro hv
    have contra := hv.2.2.2.2.2.2.1
    rw [noOwner] at contra
    contradiction
  simp [canTransfer,unresolved,no]

end Worker
