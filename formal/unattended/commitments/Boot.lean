import Horizon
import Patrol

/-!
An unavailable read and an empty authoritative set differ. On boot the list
of original obligations and their operation keys must come from durable
storage. Observations for another runtime generation are not fresh snapshots.
A still-current visit does not prove any causal effect.
-/
set_option autoImplicit false
namespace Boot
open Duty Cohort

inductive Sample where
  | unavailable
  | seen (epoch : Nat) (index : Ledger)

def read (ss : List Scope) (epoch : Nat) : Sample → Option Nat
  | .unavailable => none
  | .seen generation data => if generation = epoch then some (debt data ss) else none

theorem outage_unknown (ss : List Scope) (epoch : Nat) : read ss epoch .unavailable = none := rfl

theorem old_snapshot (ss : List Scope) (epoch old : Nat) (x : Ledger) (ne : old ≠ epoch) :
    read ss epoch (.seen old x) = none := by simp [read,ne]

theorem zero_needs_observation (ss : List Scope) (epoch : Nat) (sample : Sample) :
    read ss epoch sample = some 0 ↔
      ∃ index, sample = .seen epoch index ∧ ∀ s ∈ ss, done s index = true := by
  cases sample with
  | unavailable => simp [read]
  | seen gen x =>
    by_cases h : gen = epoch
    · simp [read,h,zero_iff]
    · simp [read,h]

/-- Even a successful supervisor turn gives no information about business debt
if it did not obtain the original observations. -/
theorem job_signal_insufficient (judge : Bool → Option Nat)
    (reported : Bool) (epoch : Nat) (ss : List Scope) (index : Ledger) :
    ¬ ∀ x : Sample, judge reported = read ss epoch x := by
  intro eq
  have h := (eq .unavailable).symm.trans (eq (.seen epoch index))
  simp [read] at h

/-- A fixed process restart is just a delay. No special progress credit. -/
def shift (delay : Nat) (q : Drain.Series) : Drain.Series := fun n => q (delay+n)

theorem delayed_law {q a s : Drain.Series} (h : Drain.Law q a s) (delay : Nat) :
    Drain.Law (shift delay q) (shift delay a) (shift delay s) := by
  intro n
  exact h (delay+n)

theorem no_clear_before_service {q a s : Drain.Series} (h : Drain.Law q a s)
    (unpaid : 0 < q 0) (delay : Nat) (offline : ∀ t, t < delay → s t = 0) :
    ∀ t, t ≤ delay → q 0 ≤ q t ∧ 0 < q t := by
  intro t
  induction t with
  | zero => intro _; omega
  | succ i ih =>
    intro limit
    have before := ih (by omega)
    have empty := offline i (by omega)
    have step := h i
    omega

theorem interruption_budget {q a s : Drain.Series} (h : Drain.Law q a s)
    (delay period arrival rate burst loss : Nat)
    (load : Drain.Busy (shift delay q) period →
        Drain.total (shift delay a) period ≤ period * arrival + burst)
    (capacity : Drain.Busy (shift delay q) period →
        period * rate ≤ Drain.total (shift delay s) period + loss)
    (enough : q delay + burst + loss + period * arrival ≤ period * rate) :
    ∃ i, delay ≤ i ∧ i ≤ delay+period ∧ q i = 0 := by
  obtain ⟨n,bound,zero⟩ := Drain.clearance (delayed_law h delay) period arrival rate burst loss
    load capacity enough
  exact ⟨delay+n,by omega,by omega,zero⟩

/-- For arbitrary restart frequency, even perfect one-step service on the
first *uninterrupted* pair of ticks gives no deadline without a stable window. -/
def usable (reset : Nat → Bool) (t : Nat) :=
  if reset t || reset (t+1) then 0 else 1

theorem restart_starvation (k : Nat) (pos : 0 < k) :
    ∃ q : Drain.Series, Drain.Law q (fun _ => 0) (usable (fun _ => true)) ∧
      q 0 = k ∧ ∀ t, 0 < q t := by
  exact ⟨fun _ => k, Drain.observation_only k, rfl, fun _ => pos⟩

/-- After a successful boot the same visit can stay visible forever. -/
theorem stable_unchanged (ss : List Scope) (index : Ledger) (epoch : Nat)
    (openGoal : 0 < debt index ss) (n : Nat) :
    (∀ k, k ≤ n → read ss epoch (.seen epoch index) = some (debt index ss)) ∧
    read ss epoch (.seen epoch index) ≠ some 0 := by
  simp [read, Nat.ne_of_gt openGoal]

end Boot
