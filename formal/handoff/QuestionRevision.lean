import Std

/-!
Formal model of multi-revision question lifecycle and 24-hour deadline immutability
for `SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1` (CTR-ADH-002, CTR-ADH-004,
CTR-ADH-005, CTR-ADH-006).

Run `lean -DwarningAsError=true formal/handoff/QuestionRevision.lean` with Lean 4.19.

Proves across arbitrary revision sequences `v -> v + 1`:
1. `resolutionDueAt = escalationAt + 86400` is strictly invariant across read, snooze,
   answer, decline, revision supersede, deadline reminder, lawful resolve, and restart.
2. Superseding revision `v` retires `v` from actionable reads while preserving any
   committed answer on `v` verbatim.
3. Any answer submitted against a stale revision (`rev != currentRev`) or closed case
   is rejected with zero mutation.
4. Submitting a verified human answer (or decline) NEVER auto-resolves the Case.
5. Committing `decline` occupies the revision slot and blocks any opposite `choose`.
6. Committed answers on any revision are permanently immutable across all future steps.
-/

namespace Proposed.QuestionRevision

def deadlineWindowSeconds : Nat := 86400

structure QuestionId where
  domainId : Nat
  instanceId : Nat
  visitId : Nat
  caseId : Nat
  escalationEventId : Nat
  deriving DecidableEq, Repr

inductive Choice where
  | choose (optionId : Nat)
  | decline
  deriving DecidableEq, Repr

structure VerifiedAnswer where
  choice : Choice
  answerDigest : Nat
  receiptId : Nat
  deriving DecidableEq, Repr

structure RevisionSlot where
  active : Bool
  promptDigest : Nat
  answer : Option VerifiedAnswer
  deriving DecidableEq, Repr

structure QuestionState where
  q : QuestionId
  escalationAt : Nat
  resolutionDueAt : Nat
  currentRev : Nat
  slots : Nat → Option RevisionSlot
  caseOpen : Bool
  resolved : Bool
  reminderCount : Nat

inductive SubmitOutcome where
  | recorded
  | sameDecision
  | conflict
  | rejectedStaleOrClosed
  deriving DecidableEq, Repr

def initQuestion (q : QuestionId) (escalationAt promptDigest : Nat) : QuestionState :=
  { q := q
  , escalationAt := escalationAt
  , resolutionDueAt := escalationAt + deadlineWindowSeconds
  , currentRev := 1
  , slots := fun r =>
      if r == 1 then some { active := true, promptDigest := promptDigest, answer := none }
      else none
  , caseOpen := true
  , resolved := false
  , reminderCount := 0 }

/-- Reading or snoozing ("稍后") never mutates revision, answers, resolution, or deadline. -/
def readOrSnooze (s : QuestionState) : QuestionState := s

/-- Submit a verified human answer against revision `rev`. -/
def submitAnswer (s : QuestionState) (rev : Nat) (ans : VerifiedAnswer) :
    QuestionState × SubmitOutcome :=
  if !s.caseOpen || rev != s.currentRev then
    (s, .rejectedStaleOrClosed)
  else
    match s.slots rev with
    | none => (s, .rejectedStaleOrClosed)
    | some slot =>
        if !slot.active then
          (s, .rejectedStaleOrClosed)
        else
          match slot.answer with
          | none =>
              let updatedSlot : RevisionSlot := { slot with answer := some ans }
              let updatedSlots : Nat → Option RevisionSlot := fun r =>
                if r == rev then some updatedSlot else s.slots r
              ({ s with slots := updatedSlots }, .recorded)
          | some old =>
              if old.choice == ans.choice && old.answerDigest == ans.answerDigest then
                (s, .sameDecision)
              else
                (s, .conflict)

/-- Owner supersedes current revision `v` with `v + 1`, retiring `v` and preserving any answer on `v`. -/
def supersedeRevision (s : QuestionState) (newPromptDigest : Nat) : QuestionState :=
  if !s.caseOpen then s
  else
    let oldRev := s.currentRev
    let nextRev := oldRev + 1
    let newSlots : Nat → Option RevisionSlot := fun r =>
      if r == nextRev then
        some { active := true, promptDigest := newPromptDigest, answer := none }
      else if r == oldRev then
        match s.slots oldRev with
        | some oldSlot => some { oldSlot with active := false }
        | none => none
      else
        s.slots r
    { s with currentRev := nextRev, slots := newSlots }

/-- Emit durable 24h overdue reminder on the SAME question `q` without resetting `resolutionDueAt`. -/
def emitDeadlineReminder (s : QuestionState) (now : Nat) : QuestionState :=
  if s.caseOpen && !s.resolved && now ≥ s.resolutionDueAt then
    { s with reminderCount := s.reminderCount + 1 }
  else
    s

/-- Lawful Domain Owner resolution bound to a verified answer receipt on some revision `r`. -/
def lawfulResolve (s : QuestionState) (rev receiptId : Nat) : QuestionState :=
  if !s.caseOpen then s
  else
    match s.slots rev with
    | some slot =>
        match slot.answer with
        | some ans =>
            if ans.receiptId == receiptId then
              { s with caseOpen := false, resolved := true }
            else
              s
        | none => s
    | none => s

/-- Crash/restart recovery preserves durable question state verbatim. -/
def restart (s : QuestionState) : QuestionState := s

inductive Transition where
  | readOrSnooze
  | submit (rev : Nat) (ans : VerifiedAnswer)
  | supersede (newPromptDigest : Nat)
  | remind (now : Nat)
  | resolve (rev receiptId : Nat)
  | restart

def applyTransition (s : QuestionState) (t : Transition) : QuestionState :=
  match t with
  | .readOrSnooze => readOrSnooze s
  | .submit rev ans => (submitAnswer s rev ans).1
  | .supersede d => supersedeRevision s d
  | .remind now => emitDeadlineReminder s now
  | .resolve rev rid => lawfulResolve s rev rid
  | .restart => restart s

/-- Well-formedness invariant: no slot exists strictly above `currentRev`, and deadline is anchored. -/
def WellFormed (s : QuestionState) : Prop :=
  s.resolutionDueAt = s.escalationAt + deadlineWindowSeconds ∧
  ∀ r, r > s.currentRev → s.slots r = none

theorem initQuestion_wellFormed (q : QuestionId) (esc prompt : Nat) :
    WellFormed (initQuestion q esc prompt) := by
  constructor
  · rfl
  · intro r hr
    have hne : r ≠ 1 := Nat.ne_of_gt hr
    simp [initQuestion, hne]

/-- Every transition preserves `q`, `escalationAt`, and `resolutionDueAt` identically. -/
theorem transition_preserves_identity_and_deadline (s : QuestionState) (t : Transition) :
    let s' := applyTransition s t
    s'.q = s.q ∧ s'.escalationAt = s.escalationAt ∧ s'.resolutionDueAt = s.resolutionDueAt := by
  cases t with
  | readOrSnooze => simp [applyTransition, readOrSnooze]
  | submit rev ans =>
      simp only [applyTransition, submitAnswer]
      split
      · simp
      · split
        · simp
        · split
          · simp
          · split
            · simp
            · split <;> simp
  | supersede d =>
      simp only [applyTransition, supersedeRevision]
      split <;> simp
  | remind now =>
      simp only [applyTransition, emitDeadlineReminder]
      split <;> simp
  | resolve rev rid =>
      simp only [applyTransition, lawfulResolve]
      split
      · simp
      · split
        · split
          · split <;> simp
          · simp
        · simp
  | restart => simp [applyTransition, restart]

/-- Every transition preserves `WellFormed` (including `resolutionDueAt = escalationAt + 86400`). -/
theorem transition_preserves_wellFormed (s : QuestionState) (t : Transition)
    (hwf : WellFormed s) : WellFormed (applyTransition s t) := by
  obtain ⟨hDue, hAbove⟩ := hwf
  have hId := transition_preserves_identity_and_deadline s t
  refine ⟨by rw [hId.2.2, hId.2.1]; exact hDue, ?_⟩
  cases t with
  | readOrSnooze => exact hAbove
  | restart => exact hAbove
  | remind now =>
      intro r hr
      simp only [applyTransition, emitDeadlineReminder] at hr ⊢
      split at hr <;> split <;> exact hAbove r hr
  | resolve rev rid =>
      intro r hr
      simp only [applyTransition, lawfulResolve] at hr ⊢
      cases hc : s.caseOpen
      · simp [hc] at hr ⊢; exact hAbove r hr
      · simp [hc] at hr ⊢
        cases hs : s.slots rev with
        | none => simp [hs] at hr ⊢; exact hAbove r hr
        | some slot =>
            cases ha : slot.answer with
            | none => simp [hs, ha] at hr ⊢; exact hAbove r hr
            | some ans =>
                by_cases hrid : ans.receiptId = rid
                · simp [hs, ha, hrid] at hr ⊢; exact hAbove r hr
                · simp [hs, ha, hrid] at hr ⊢; exact hAbove r hr
  | submit rev ans =>
      intro r hr
      simp only [applyTransition, submitAnswer] at hr ⊢
      by_cases hgate : (!s.caseOpen || rev != s.currentRev) = true
      · simp [hgate] at hr ⊢; exact hAbove r hr
      · simp [hgate] at hr ⊢
        have hEq : rev = s.currentRev := by
          cases hc : s.caseOpen <;> simp_all
        cases hs : s.slots rev with
        | none => simp [hs] at hr ⊢; exact hAbove r hr
        | some slot =>
            cases hact : slot.active with
            | false => simp [hs, hact] at hr ⊢; exact hAbove r hr
            | true =>
                cases ha : slot.answer with
                | none =>
                    simp [hs, hact, ha] at hr ⊢
                    have hne : r ≠ rev := by omega
                    simp [hne]
                    exact hAbove r hr
                | some old =>
                    by_cases hsame : old.choice = ans.choice ∧ old.answerDigest = ans.answerDigest
                    · simp [hs, hact, ha, hsame] at hr ⊢; exact hAbove r hr
                    · simp [hs, hact, ha, hsame] at hr ⊢; exact hAbove r hr
  | supersede d =>
      intro r hr
      simp only [applyTransition, supersedeRevision] at hr ⊢
      cases hc : s.caseOpen with
      | false => simp [hc] at hr ⊢; exact hAbove r hr
      | true =>
          simp [hc] at hr ⊢
          have hneNext : r ≠ s.currentRev + 1 := by omega
          have hneOld : r ≠ s.currentRev := by omega
          simp [hneNext, hneOld]
          exact hAbove r (by omega)

/-- Stale revision submissions (`rev != currentRev`) are always rejected with zero state mutation. -/
theorem stale_revision_rejected (s : QuestionState) (rev : Nat) (ans : VerifiedAnswer)
    (hStale : rev ≠ s.currentRev) :
    submitAnswer s rev ans = (s, .rejectedStaleOrClosed) := by
  simp [submitAnswer, hStale]

/-- Closed cases always reject new answer submissions with zero state mutation. -/
theorem closed_case_rejects_answer (s : QuestionState) (rev : Nat) (ans : VerifiedAnswer)
    (hClosed : s.caseOpen = false) :
    submitAnswer s rev ans = (s, .rejectedStaleOrClosed) := by
  simp [submitAnswer, hClosed]

/-- Submitting an answer (whether recorded, sameDecision, or conflict) never resolves the Case. -/
theorem submit_never_auto_resolves (s : QuestionState) (rev : Nat) (ans : VerifiedAnswer) :
    (submitAnswer s rev ans).1.resolved = s.resolved ∧
    (submitAnswer s rev ans).1.caseOpen = s.caseOpen := by
  simp only [submitAnswer]
  split
  · simp
  · split
    · simp
    · split
      · simp
      · split
        · simp
        · split <;> simp

/-- Superseding revision `v` retires `v`, preserves any committed answer on `v`, and advances `currentRev` to `v + 1`. -/
theorem supersede_retires_old_and_preserves_answer (s : QuestionState) (d : Nat)
    (hOpen : s.caseOpen = true) (oldSlot : RevisionSlot) (hOld : s.slots s.currentRev = some oldSlot) :
    let s' := supersedeRevision s d
    s'.currentRev = s.currentRev + 1 ∧
    s'.slots s.currentRev = some { oldSlot with active := false } ∧
    s'.slots (s.currentRev + 1) = some { active := true, promptDigest := d, answer := none } := by
  have hne : s.currentRev ≠ s.currentRev + 1 := by omega
  simp [supersedeRevision, hOpen, hOld, hne]

/-- Committing `decline` occupies the revision slot; any subsequent `choose` on the same revision conflicts and preserves `decline`. -/
theorem decline_blocks_subsequent_choose (s : QuestionState) (optId d1 d2 rid1 rid2 : Nat)
    (hOpen : s.caseOpen = true) (slot : RevisionSlot)
    (hSlot : s.slots s.currentRev = some slot) (hAct : slot.active = true)
    (hEmpty : slot.answer = none) :
    let decAns : VerifiedAnswer := ⟨.decline, d1, rid1⟩
    let chAns : VerifiedAnswer := ⟨.choose optId, d2, rid2⟩
    let (s1, out1) := submitAnswer s s.currentRev decAns
    let (s2, out2) := submitAnswer s1 s.currentRev chAns
    out1 = .recorded ∧ out2 = .conflict ∧
    (s2.slots s.currentRev).bind (·.answer) = some decAns := by
  simp [submitAnswer, hOpen, hSlot, hAct, hEmpty]

/-- Committed answers on any revision are permanently immutable across every transition in `Transition`. -/
theorem committed_answer_immutable (s : QuestionState) (hwf : WellFormed s) (t : Transition)
    (r : Nat) (ans : VerifiedAnswer)
    (hAns : (s.slots r).bind (·.answer) = some ans) :
    ((applyTransition s t).slots r).bind (·.answer) = some ans := by
  obtain ⟨_, hAbove⟩ := hwf
  have hLe : r ≤ s.currentRev := by
    by_cases h : r ≤ s.currentRev
    · exact h
    · have hGt : r > s.currentRev := by omega
      have hNone := hAbove r hGt
      simp [hNone] at hAns
  cases t with
  | readOrSnooze => exact hAns
  | restart => exact hAns
  | remind now =>
      simp only [applyTransition, emitDeadlineReminder]
      split <;> exact hAns
  | resolve rev rid =>
      simp only [applyTransition, lawfulResolve]
      cases hc : s.caseOpen
      · simp [hc]; exact hAns
      · simp [hc]
        cases hs : s.slots rev with
        | none => simp [hs]; exact hAns
        | some slot =>
            cases ha : slot.answer with
            | none => simp [hs, ha]; exact hAns
            | some a =>
                by_cases hrid : a.receiptId = rid
                · simp [hs, ha, hrid]; exact hAns
                · simp [hs, ha, hrid]; exact hAns
  | submit rev newAns =>
      simp only [applyTransition, submitAnswer]
      by_cases hgate : (!s.caseOpen || rev != s.currentRev) = true
      · simp [hgate]; exact hAns
      · simp [hgate]
        cases hs : s.slots rev with
        | none => simp [hs]; exact hAns
        | some slot =>
            cases hact : slot.active with
            | false => simp [hs, hact]; exact hAns
            | true =>
                cases ha : slot.answer with
                | none =>
                    simp [hs, hact, ha]
                    by_cases hEq : r = rev
                    · subst hEq; simp [hs, ha] at hAns
                    · simp [hEq]; exact hAns
                | some old =>
                    by_cases hsame : old.choice = newAns.choice ∧ old.answerDigest = newAns.answerDigest
                    · simp [hs, hact, ha, hsame]; exact hAns
                    · simp [hs, hact, ha, hsame]; exact hAns
  | supersede d =>
      simp only [applyTransition, supersedeRevision]
      cases hc : s.caseOpen with
      | false => simp [hc]; exact hAns
      | true =>
          have hneNext : r ≠ s.currentRev + 1 := by omega
          simp [hc, hneNext]
          by_cases hEq : r = s.currentRev
          · rw [hEq] at hAns ⊢
            cases hs : s.slots s.currentRev with
            | none => simp [hs] at hAns
            | some oldSlot =>
                simp [hs] at hAns ⊢
                exact hAns
          · simp [hEq]; exact hAns

#print axioms initQuestion_wellFormed
#print axioms transition_preserves_identity_and_deadline
#print axioms transition_preserves_wellFormed
#print axioms stale_revision_rejected
#print axioms closed_case_rejects_answer
#print axioms submit_never_auto_resolves
#print axioms supersede_retires_old_and_preserves_answer
#print axioms decline_blocks_subsequent_choose
#print axioms committed_answer_immutable

end Proposed.QuestionRevision
