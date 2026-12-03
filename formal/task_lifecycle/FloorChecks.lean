import Census

namespace Proposed.FiveState

/-- The passage of any amount of time cannot cancel an unanswered question. -/
theorem silence_cannot_cancel (e : Evidence) (s : State) (q : Question) (now : Nat)
    (waiting : s.phase = .waitingHuman q) :
    (step e s (.tick now)).phase = .waitingHuman q := by simp [step, timed, waiting]

theorem archive_must_preserve_business_status (e : Evidence) (s : State) (r : ArchiveRecord) :
    (step e s (.observeArchive r)).phase = s.phase := by
  simp only [step]
  split <;> rfl

-- A finite independently specified history with elapsed times in hours.
private def subject : Task :=
  { id := 9, originalAC := 80, acceptanceAuthority := 21, cancelAuthority := 31, deferAuthority := 31 }
private def question : Question := ⟨subject.key, 40, 2, 31, 11, 2⟩
private def postpone : Consent := ⟨subject.key, some question, 31, .postpone 27, 51, 3⟩
private def consent : Consent := ⟨subject.key, some question, 31, .cancel, 52, 3⟩
private def acceptance : Acceptance := ⟨subject.key, 80, 21, 53⟩
private def wrongAC : Acceptance := {acceptance with criterion := 81, receipt := 54}
private def approved : Evidence :=
  ⟨[.escalate question, .decide postpone, .decide consent, .accept wrongAC, .accept acceptance],
    [], [⟨subject.key, 31, .postpone, 0, none⟩, ⟨subject.key, 31, .cancel, 0, none⟩]⟩
private def raised : State := run approved (initial subject) [.tick 2, .fact (.escalate question), .tick 3]
private def deferredOnce : State := step approved raised (.fact (.decide postpone))

theorem postpone_does_not_authorize_cancellation :
    deferredOnce.phase.kind = .deferred ∧
    (run approved deferredOnce [.rawCancel, .rawArchive, .tick 26]).phase.kind = .deferred ∧
    (run approved deferredOnce [.tick 27, .fact (.decide postpone)]).phase = .waitingHuman question ∧
    (step approved deferredOnce (.tick 30)).reviewDue = some postpone.receipt := by decide

theorem valid_cancel_is_reachable :
    (step approved raised (.fact (.decide consent))).phase = .cancelled question consent ∧
    (step approved (initial subject) (.fact (.decide consent))).phase.kind = .inProgress := by decide

theorem original_acceptance_is_required :
    (step approved (initial subject) (.fact (.accept wrongAC))).phase.kind = .inProgress ∧
    (run approved (initial subject) [.technicalWait, .retry, .rawArchive, .tick 500]).phase.kind = .inProgress ∧
    (step approved (initial subject) (.fact (.accept acceptance))).phase = .completed acceptance := by decide

theorem conflicting_evidence_cannot_finish :
    let altered := {acceptance with criterion := 81}
    let conflict := {approved with facts := .accept altered :: approved.facts}
    (step conflict (initial subject) (.fact (.accept acceptance))).phase.kind = .inProgress := by decide

end Proposed.FiveState
