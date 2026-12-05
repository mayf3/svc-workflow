import Std

/-!
Proposed investigation model for directed handoff and a personal-workbench answer.
This file has no Product Authority. Its abstract steps are not a proof of any
production service. Run with Lean 4.19.0:
  lean -DwarningAsError=true formal/handoff/DirectedHandoff.lean

One accepted transition into B's Visit and at most one question for its current
escalation are in scope. A's accepted transition atomically records the target.
The admission receipt survives restart and is serialized by Visit. Admission
authorizes the original attempt; it does not imply B started or completed it.
A notice is not an authority to change the Visit or assignee. Authenticity of
evidence, atomic commits, source freshness, and actual delivery are premises.
-/
namespace Proposed.DirectedHandoff

structure Assignment where
  domainId : Nat
  instanceId : Nat
  visitId : Nat
  dispatchIntentId : Nat
  assignee : Nat
  deriving DecidableEq

inductive Readback where
  | unknown | observed | sealedAbsent
  deriving DecidableEq

inductive Signal where
  | directed (target : Assignment)
  | reconcile (target : Assignment) (originalAttempt : Readback)
  | hrTick

/-- Exactly the committed destination of A's transition. The optional receipt
belongs to this Visit's original attempt. -/
structure Handoff where
  target : Assignment
  admitted : Bool := false
  deriving DecidableEq

def admissible (target : Assignment) : Signal → Bool
  | .directed toVisit | .reconcile toVisit .sealedAbsent => toVisit == target
  | _ => false

/-- Second component emits a fresh start authorization exactly on admission. -/
def deliver (h : Handoff) (s : Signal) : Handoff × Bool :=
  if !h.admitted && admissible h.target s then ({ h with admitted := true }, true)
  else (h, false)

theorem directed_first_attempt (b : Assignment) :
    deliver ⟨b, false⟩ (.directed b) = (⟨b, true⟩, true) := by simp [deliver, admissible]

theorem hr_is_unnecessary_and_inert (h : Handoff) :
    deliver h .hrTick = (h, false) := by simp [deliver, admissible]

theorem restart_replay_does_not_readmit (b : Assignment) (signal : Signal) :
    deliver ⟨b, true⟩ signal = (⟨b, true⟩, false) := by simp [deliver]

/-- Count fresh authorizations over any finite mix of directed notifications,
repair, and competing triggers. Restart reuses the latest committed Handoff. -/
def starts (h : Handoff) : List Signal → Nat
  | [] => 0
  | s :: rest =>
    let next := deliver h s
    (if next.2 then 1 else 0) + starts next.1 rest

theorem no_starts_after_admission (b : Assignment) (signals : List Signal) :
    starts ⟨b, true⟩ signals = 0 := by
  induction signals with
  | nil => rfl
  | cons _ _ ih => simp [starts, restart_replay_does_not_readmit, ih]

theorem at_most_one_original_start (h : Handoff) (signals : List Signal) :
    starts h signals ≤ 1 := by
  induction signals generalizing h with
  | nil => simp [starts]
  | cons signal rest ih =>
    cases h with
    | mk target admitted =>
      by_cases grant : (!admitted && admissible target signal) = true
      · simp [starts, deliver, grant, no_starts_after_admission]
      · simpa [starts, deliver, grant] using ih ⟨target, admitted⟩

theorem only_original_target_can_start (h : Handoff) (b : Assignment)
    (wrong : b ≠ h.target) : (deliver h (.directed b)).2 = false := by
  simp [deliver, admissible, wrong]

theorem same_visit_wrong_intent_is_rejected (h : Handoff) (id : Nat)
    (wrong : id ≠ h.target.dispatchIntentId) :
    (deliver h (.directed {h.target with dispatchIntentId := id})).2 = false := by
  apply only_original_target_can_start
  intro equal
  exact wrong (congrArg Assignment.dispatchIntentId equal)

theorem uncertain_effect_cannot_restart (h : Handoff) (key : Assignment) :
    deliver h (.reconcile key .unknown) = (h, false) ∧
    deliver h (.reconcile key .observed) = (h, false) := by simp [deliver, admissible]

theorem original_absence_permits_conditional_recovery (b : Assignment) :
    deliver ⟨b, false⟩ (.reconcile b .sealedAbsent) = (⟨b, true⟩, true) := by
  simp [deliver, admissible]

/-- Loss of a committed receipt permits the same directed signal to authorize
another start. This counterexample states the durability premise precisely. -/
theorem lost_receipt_breaks_restart_uniqueness (b : Assignment) :
    let first := deliver ⟨b, false⟩ (.directed b)
    let lost : Handoff := {first.1 with admitted := false}
    first.2 = true ∧ (deliver lost (.directed b)).2 = true := by
  simp [deliver, admissible]

structure Question where
  target : Assignment
  caseId : Nat
  escalationEvent : Nat
  humanPrincipal : Nat
  deriving DecidableEq

inductive HumanNeed where
  | originalContractDecision | newGrant | onlyRecipientCanConfirmFact
  deriving DecidableEq

/-- Human classification comes from the original contract or grant authority.
The model does not infer a need or the correct person from a message. -/
inductive Blocker where
  | technical (target : Assignment)
  | unknownEffect (target : Assignment)
  | human (key : Question) (need : HumanNeed)

def Blocker.target : Blocker → Assignment
  | .technical b | .unknownEffect b => b
  | .human q _ => q.target

/-- A question becomes visible when its source escalation and recipient have
been verified. Further notices for this episode address the same slot. -/
inductive Phase where
  | running
  | technicalRepair
  | unknownHold
  | reconcileOnly
  | asked (key : Question)
  | answered (key : Question)
  | resolved (key : Question)
  | resumed (key : Question)
  deriving DecidableEq

def route (h : Handoff) (phase : Phase) (b : Blocker) : Phase :=
  if !h.admitted || b.target != h.target then phase else
  match phase, b with
  | .running, .human key _ => .asked key
  | .running, .technical _ => .technicalRepair
  | .running, .unknownEffect _ => .unknownHold
  | _, _ => phase

/-- Repair within B's already-admitted original step. This local recovery
requires verified repair of that target and permission to continue.
It consumes no first-attempt authorization and never settles an unknown effect. -/
def finishRepair (h : Handoff) (p : Phase) (target : Assignment) (verifiedAndPermitted : Bool) : Phase :=
  if h.admitted && target == h.target && p == .technicalRepair && verifiedAndPermitted
    then .running else p

/-- Restored connectivity permits readback of the original effect only. -/
def observeChannel (p : Phase) (readbackReady : Bool) : Phase :=
  if p == .unknownHold && readbackReady then .reconcileOnly else p

/-- Within this single-effect slice the readback is authoritative and bound
to the original operation key. An observed result is reused; sealed absence
makes controlled repair eligible. Neither issues a new original attempt. -/
def reconcile (h : Handoff) (p : Phase) (target : Assignment) (result : Readback) : Phase :=
  if h.admitted && target == h.target && p == .reconcileOnly then
    match result with
    | .unknown => .reconcileOnly
    | .observed => .running
    | .sealedAbsent => .technicalRepair
  else p

/-- The verified answer is an input receipt from the workbench. Svc checks
the current relation, actual caller and applicable managed REVIEW authority.
Only its committed resolve credential can authorize an exact, settled resume. -/
inductive GateInput where
  | answer (key : Question) (verified : Bool)
  | svcResolve (key : Question) (lawfulReceipt : Bool)
  | resume (key : Question) (currentVisitAndSettledPredecessor : Bool)

def step (phase : Phase) (input : GateInput) : Phase × Bool :=
  match phase, input with
  | .asked q, .answer k true =>
    if k = q then (.answered q, false) else (phase, false)
  | .answered q, .svcResolve k true =>
    if k = q then (.resolved q, false) else (phase, false)
  | .resolved q, .resume k true =>
    if k = q then (.resumed q, true) else (phase, false)
  | _, _ => (phase, false)

theorem technical_failure_retains_duty (b : Assignment) :
    route ⟨b, true⟩ .running (.technical b) = .technicalRepair ∧
    route ⟨b, true⟩ .running (.unknownEffect b) = .unknownHold ∧
    observeChannel .unknownHold false = .unknownHold ∧
    observeChannel .unknownHold true = .reconcileOnly := by
  simp [route, Blocker.target, observeChannel]

theorem verified_repair_continues_original_step (b : Assignment) (signals : List Signal) :
    let h : Handoff := ⟨b, true⟩
    let broken := route h .running (.technical b)
    finishRepair h broken b false = .technicalRepair ∧
      finishRepair h broken b true = .running ∧ starts h signals = 0 := by
  simp [route, Blocker.target, finishRepair, no_starts_after_admission]

theorem unknown_recovery_uses_readback (b : Assignment) :
    let h : Handoff := ⟨b, true⟩
    let hold := route h .running (.unknownEffect b)
    let ready := observeChannel hold true
    finishRepair h hold b true = .unknownHold ∧ finishRepair h ready b true = .reconcileOnly ∧
      reconcile h ready b .unknown = .reconcileOnly ∧
      reconcile h ready b .observed = .running ∧
      reconcile h ready b .sealedAbsent = .technicalRepair := by
  simp [route, Blocker.target, finishRepair, observeChannel, reconcile]

theorem one_question_per_escalation (h : Handoff) (q other : Question) (need : HumanNeed) :
    route h (.asked q) (.human other need) = .asked q := by simp [route]

theorem answer_alone_never_resumes (p : Phase) (k : Question) (verified : Bool) :
    (step p (.answer k verified)).2 = false := by
  cases p <;> cases verified <;> simp [step]
  split <;> rfl

theorem wrong_or_unverified_answer_cannot_advance (q other : Question) (wrong : other ≠ q) :
    step (.asked q) (.answer other true) = (.asked q, false) ∧
    step (.asked q) (.answer q false) = (.asked q, false) := by simp [step, wrong]

theorem resume_requires_committed_resolve (p : Phase) (q : Question) (current : Bool)
    (emitted : (step p (.resume q current)).2 = true) : p = .resolved q ∧ current = true := by
  cases p <;> cases current <;> simp [step] at emitted ⊢
  split at emitted <;> simp_all

/-- Positive chain from A's committed destination through directed admission, the original
human decision, a verified answer, lawful Svc resolution, one resume, and
replay. Scheduling these inputs and supplying lawful receipts are assumptions. -/
theorem directed_human_chain (q : Question) (need : HumanNeed) :
    let admission := deliver ⟨q.target, false⟩ (.directed q.target)
    let ask := route admission.1 .running (.human q need)
    let reply := step ask (.answer q true)
    let resolve := step reply.1 (.svcResolve q true)
    let resume := step resolve.1 (.resume q true)
    admission.2 = true ∧ ask = .asked q ∧ reply = (.answered q, false) ∧
      resolve = (.resolved q, false) ∧ resume = (.resumed q, true) ∧
      step resume.1 (.resume q true) = (.resumed q, false) := by
  simp [deliver, admissible, route, Blocker.target, step]

end Proposed.DirectedHandoff
