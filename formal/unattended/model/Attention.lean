import Agent.Information
import Joint.Readiness
import T7ClassificationComposition

/- The classification and personal-necessity witness are independent source
   facts. A model's diagnosis, a timeout and a round count supply none of them.
   This file models a question a user can answer, not the 24-hour reminder. -/
set_option autoImplicit false
namespace Unattended
open Joint.Review Joint.Readiness

inductive Kind
  | technical | unknownEffect | thirdParty | priorDecision | insufficient | personal
  deriving BEq, DecidableEq, Repr

structure Need where
  kind : Kind
  exclusive : Bool       -- independent person-only requirement, no valid substitute
  prepared : Bool        -- scoped, authenticated, options and consequences available
  due : Bool             -- the owner must act at this stage
  deriving Repr

structure Visibility where
  humanRequired : Bool
  sameVisit : Bool
  enabled : Bool
  currentOwner : Bool
  designated : Bool
  revisionActive : Bool
  answered : Bool
  deriving Repr

def visible (v : Visibility) :=
  v.humanRequired && v.sameVisit && v.enabled && v.currentOwner &&
    v.designated && v.revisionActive && !v.answered

-- Do not map every "unknown" to J1's owner-private answer. A service
-- problem has no available binary human decision in the first place.
def stage (n : Need) (v : Visibility) : Stage :=
  ⟨decide (n.kind = .personal) && n.exclusive && n.due, n.prepared, visible v⟩

def personalRequest (cost : Nat) : Request := ⟨"decision", none, true, cost⟩

theorem interrupt_iff (n : Need) (v : Visibility) (a : Route) (cost : Nat)
    (lawful : Valid (personalRequest cost) (stage n v) a) :
    a = .ask ↔ n.kind = .personal ∧ n.exclusive = true ∧ n.due = true ∧
      n.prepared = true ∧ visible v = true := by
  rw [ask_iff_ready (Or.inl rfl) lawful]
  simp [stage, ready, and_assoc]

inductive Move
  | repair | readOriginal | wait | reuse | collect | prompt | checkResolution
  deriving DecidableEq, Repr

/-- Advice (even always "ask") can prioritize local diagnostics but cannot
    change what is permitted, manufacture evidence, or select a human. -/
def direct (n : Need) (v : Visibility) (_hint : Move) : Move :=
  match n.kind with
  | .technical => .repair
  | .unknownEffect => .readOriginal
  | .thirdParty => .wait
  | .priorDecision => .reuse
  | .insufficient => .collect
  | .personal =>
    if v.answered then .checkResolution
    else if route (personalRequest 0) (stage n v) = .ask then .prompt else .collect

theorem prompt_iff (n : Need) (v : Visibility) (hint : Move) :
    direct n v hint = .prompt ↔
      n.kind = .personal ∧ n.exclusive = true ∧ n.due = true ∧ n.prepared = true ∧
      visible v = true := by
  have h := interrupt_iff n v _ 0 (valid (personalRequest 0) (stage n v))
  cases k : n.kind <;> simp [direct, k]
  by_cases ha : v.answered = true
  · simp [ha, visible]
  · simp [ha, h, k]

theorem answer_withdraws_only (n : Need) (v : Visibility) (hint : Move)
    (hp : n.kind = .personal) (ha : v.answered = true) :
    visible v = false ∧ direct n v hint = .checkResolution := by
  simp [visible, direct, hp, ha]

theorem unknown_only_reads (n : Need) (v : Visibility) (hint : Move)
    (hu : n.kind = .unknownEffect) : direct n v hint = .readOriginal := by
  simp [direct, hu]

-- Two runs emit the same login-like error. Only one actually needs a
-- person's presence. Observation of the raw error cannot separate them.
def loginError (_requiresPresence : Bool) : Nat := 401

theorem error_alone_impossible (policy : Nat → Bool) :
    ¬ (policy (loginError true) = true ∧ policy (loginError false) = false) :=
  Agent.Information.indistinguishable loginError (fun truth choice => choice = truth)
    true false rfl (by simp) policy

theorem randomized_bound (mass : Nat → Nat) (total : Nat)
    (pos : 0 < total) (bound : ∀ n, mass n ≤ total) :
    2 * mass (loginError true) ≤ total ∨ 2 * (total - mass (loginError false)) ≤ total :=
  Agent.Information.worst_case_half loginError true false rfl mass total pos bound

theorem same_timeout_no_blind_replay (retries : Unit → Nat → Nat) :
    ¬ (Agent.Information.Once (retries ()) ∧
       Agent.Information.Once (fun t => 1 + retries () t)) :=
  Agent.Information.ambiguous_retry () () rfl retries

/-- For a repeated batch with genuine load g, extra stale work e and capacity c.
    Work and capacity must be measured in the same units. No empirical duration
    or independence of the user's decisions follows from question counts. -/
theorem attention_overflow (g e c n : Nat) (fits : g ≤ c) (overflow : c < g + e)
    (positive : 0 < n) :
    Human.Attention.after g c n = 0 ∧ 0 < Human.Attention.after (g + e) c n := by
  rw [Human.Attention.backlog, Human.Attention.backlog, Nat.sub_eq_zero_of_le fits, Nat.mul_zero]
  exact ⟨rfl, Nat.mul_pos positive (by omega)⟩

end Unattended
