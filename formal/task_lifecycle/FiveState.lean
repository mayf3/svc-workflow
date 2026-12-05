import Std

/-!
Proposed investigation of one task's business lifecycle. Source facts in `Evidence`
are assumed authentic, fresh for their specific use and bound to the recorded
payload by their authorities. Natural numbers stand for source identifiers and
monotonic clock ticks. Source revision numbers increase within a question. A
terminal archive observation only changes metadata. This model proves transition
rules; actual identity, receipt verification, serialization and timer delivery
need independent evidence. A due deferral is processed when its clock tick arrives.
-/
namespace Proposed.FiveState

inductive Kind where | inProgress | waitingHuman | completed | deferred | cancelled
  deriving DecidableEq, Repr
structure TaskRef where
  id : Nat
  incarnation : Nat
  originalAC : Nat
  deriving DecidableEq, Repr
structure Task where
  id : Nat
  originalAC : Nat
  acceptanceAuthority : Nat
  cancelAuthority : Nat
  deferAuthority : Nat
  incarnation : Nat := 0
  deriving DecidableEq, Repr

def Task.key (t : Task) : TaskRef := ⟨t.id, t.incarnation, t.originalAC⟩
structure Question where
  taskKey : TaskRef
  id : Nat
  revision : Nat
  recipient : Nat
  escalationReceipt : Nat
  issuedAt : Nat
  deriving DecidableEq, Repr
inductive Intent where | answer | postpone (reviewAt : Nat) | cancel
  deriving DecidableEq, Repr
structure Consent where
  taskKey : TaskRef
  scope : Option Question
  signer : Nat
  intent : Intent
  receipt : Nat
  issuedAt : Nat
  deriving DecidableEq, Repr
structure Acceptance where
  taskKey : TaskRef
  criterion : Nat
  signer : Nat
  receipt : Nat
  deriving DecidableEq, Repr
inductive Origin where | inProgress | waitingHuman (q : Question)
  deriving DecidableEq, Repr
inductive Phase where
  | inProgress | waitingHuman (q : Question) | completed (accepted : Acceptance)
  | deferred (resumeAtReview : Origin) (grant : Consent) (reviewAt : Nat)
  | cancelled (question : Question) (grant : Consent)
  deriving DecidableEq, Repr

def Phase.kind : Phase → Kind
  | .inProgress => .inProgress | .waitingHuman _ => .waitingHuman | .completed _ => .completed
  | .deferred .. => .deferred | .cancelled .. => .cancelled

def Origin.restore : Origin → Phase
  | .inProgress => .inProgress | .waitingHuman q => .waitingHuman q

def Origin.question : Origin → Option Question
  | .inProgress => none | .waitingHuman q => some q

inductive Fact where | escalate (q : Question) | decide (a : Consent) | accept (a : Acceptance)
  deriving DecidableEq, Repr
structure ArchiveRecord where
  taskKey : TaskRef
  sourceRef : Nat
  deriving DecidableEq, Repr
inductive Right where | cancel | postpone deriving DecidableEq, Repr
structure GrantWindow where
  taskKey : TaskRef
  subject : Nat
  right : Right
  grantAt : Nat
  revokedAt : Option Nat
  deriving DecidableEq, Repr
structure Evidence where
  facts : List Fact
  archives : List ArchiveRecord
  windows : List GrantWindow
inductive Event where
  | fact (f : Fact) | tick (time : Nat) | observeArchive (r : ArchiveRecord)
  | rawCancel | rawArchive | technicalWait | retry
  deriving DecidableEq, Repr
structure State where
  task : Task
  phase : Phase
  now : Nat
  seen : List Fact
  archived : Bool
  reviewDue : Option Nat      -- original postponement receipt calling for recheck
  deriving DecidableEq, Repr

def initial (t : Task) : State := ⟨t, .inProgress, 0, [], false, none⟩

/-- Trusted issuance and revocation ticks share a source chronology with `now`.
Opaque receipt/UUID values are never ordered. One continuous authoritative
permission interval must cover both the human decision and its consumption. -/
def permitted (e : Evidence) (t : Task) (a : Consent) (right : Right) (now : Nat) : Bool :=
  decide (a.issuedAt ≤ now) && e.windows.any (fun w => w.taskKey == t.key && w.subject == a.signer &&
    w.right == right && decide (w.grantAt ≤ a.issuedAt) && (w.revokedAt.all (fun endAt => decide (now < endAt))))

/-- One authority for each registered receipt family in this slice. -/
def Fact.ref : Fact → Nat × Nat
  | .escalate q => (0,q.escalationReceipt) | .decide a => (1,a.receipt) | .accept a => (2,a.receipt)

def unambiguous (trusted : Evidence) (f : Fact) : Bool :=
  trusted.facts.all (fun g => g.ref != f.ref || g == f)

def cancelBound (t : Task) (q : Question) (a : Consent) : Bool :=
  q.taskKey == t.key && a.taskKey == t.key && a.scope == some q && a.signer == q.recipient &&
    a.signer == t.cancelAuthority && a.intent == .cancel && decide (q.issuedAt < a.issuedAt)

def answerBound (t : Task) (q : Question) (a : Consent) : Bool :=
  q.taskKey == t.key && a.taskKey == t.key && a.scope == some q && a.signer == q.recipient && a.intent == .answer && decide (q.issuedAt < a.issuedAt)

/-- This intermediate type contains only non-cancellation updates. -/
inductive Update where
  | resume (origin : Origin) | defer (origin : Origin) (a : Consent) (due : Nat) | finish (a : Acceptance)

def Update.phase : Update → Phase
  | .resume origin => origin.restore | .defer origin a due => .deferred origin a due | .finish a => .completed a

/-- A previously consumed escalation survives answers, deferrals and ticks in the
journal. Refuse older revisions even when they arrive for the first time. A
later question also needs a later trusted issuance tick on this task. -/
def freshQuestion (s : State) (q : Question) : Bool :=
  s.seen.all (fun f => match f with
    | .escalate old => decide (old.issuedAt < q.issuedAt) && (old.id != q.id || decide (old.revision < q.revision))
    | _ => true)

def ordinaryUpdate (e : Evidence) (s : State) (f : Fact) : Option Update :=
  match s.phase, f with
  | .inProgress, .escalate q => if q.taskKey = s.task.key ∧ q.issuedAt ≤ s.now ∧ freshQuestion s q then some (.resume (.waitingHuman q)) else none
  | .waitingHuman old, .escalate q =>
    if q.taskKey = s.task.key ∧ q.id = old.id ∧ old.revision < q.revision ∧ old.issuedAt < q.issuedAt ∧ q.issuedAt ≤ s.now ∧ freshQuestion s q then some (.resume (.waitingHuman q)) else none
  | .inProgress, .accept a =>
    if a.taskKey = s.task.key ∧ a.criterion = s.task.originalAC ∧ a.signer = s.task.acceptanceAuthority then
      some (.finish a) else none
  | .waitingHuman q, .decide a =>
    if answerBound s.task q a && decide (a.issuedAt ≤ s.now) then some (.resume .inProgress) else
    match a.intent with
    | .postpone due => if a.taskKey = s.task.key ∧ a.scope = some q ∧
        a.signer = s.task.deferAuthority ∧ permitted e s.task a .postpone s.now ∧ q.issuedAt < a.issuedAt ∧ s.now < due then some (.defer (.waitingHuman q) a due) else none
    | _ => none
  | .inProgress, .decide a =>
    match a.intent with
    | .postpone due => if a.taskKey = s.task.key ∧ a.scope = none ∧ a.signer = s.task.deferAuthority ∧ permitted e s.task a .postpone s.now ∧
        s.now < due then some (.defer .inProgress a due) else none
    | _ => none
  | .deferred (.waitingHuman q) grant due, .decide a =>
    if answerBound s.task q a && decide (a.issuedAt ≤ s.now) then some (.defer .inProgress grant due) else none
  | _, _ => none

/-- A cancellation must consume both the current question and its previously
accepted escalation. Caller-supplied text alone cannot enter this branch. -/
def cancellation (e : Evidence) (s : State) (f : Fact) : Option (Question × Consent) :=
  match s.phase, f with
  | .waitingHuman q, .decide a =>
    if cancelBound s.task q a ∧ permitted e s.task a .cancel s.now ∧ .escalate q ∈ s.seen then some (q,a) else none
  | _, _ => none

def record (s : State) (f : Fact) (p : Phase) : State := {s with phase := p, seen := f :: s.seen}

def timed (s : State) (t : Nat) : State :=
  let now := max s.now t
  match s.phase with
  | .deferred origin grant due => if due ≤ now then
      {s with phase := origin.restore, now, reviewDue := some grant.receipt} else {s with now}
  | _ => {s with now}

def step (trusted : Evidence) (s : State) : Event → State
  | .fact f =>
    if f ∈ trusted.facts ∧ f ∉ s.seen ∧ unambiguous trusted f then
      match cancellation trusted s f with
      | some (q,a) => record s f (.cancelled q a)
      | none => match ordinaryUpdate trusted s f with | some u => record s f u.phase | none => s
    else s
  | .tick time => timed s time
  | .observeArchive r => if r ∈ trusted.archives ∧ r.taskKey = s.task.key ∧
      (s.phase.kind = .completed ∨ s.phase.kind = .cancelled) then {s with archived := true} else s
  | _ => s

def run (e : Evidence) (s : State) (events : List Event) : State := events.foldl (step e) s

private theorem timed_properties (s : State) (t : Nat) :
    (timed s t).task = s.task ∧ (timed s t).seen = s.seen ∧
    (∀ q a, (timed s t).phase = .cancelled q a → s.phase = .cancelled q a) := by
  cases hp : s.phase <;> simp_all [timed]
  split <;> simp_all
  have nc (origin : Origin) (q : Question) (a : Consent) : origin.restore ≠ .cancelled q a := by
    cases origin <;> simp [Origin.restore]
  exact nc _

private theorem ordinary_never_cancels (u : Update) (q : Question) (a : Consent) : u.phase ≠ .cancelled q a := by
  cases u with
  | resume o => cases o <;> simp [Update.phase, Origin.restore]
  | defer | finish => simp [Update.phase]

private theorem cancellation_origin (e : Evidence) (s : State) (f : Fact) (q : Question) (a : Consent)
    (h : cancellation e s f = some (q,a)) : f = .decide a ∧ .escalate q ∈ s.seen ∧
    cancelBound s.task q a = true ∧ permitted e s.task a .cancel s.now = true ∧ s.phase = .waitingHuman q := by
  cases hp : s.phase <;> cases f <;> simp_all [cancellation]
  obtain ⟨⟨bound,permittedNow,prior⟩,rfl,rfl⟩ := h
  exact ⟨prior,bound,permittedNow⟩

private theorem one_step (e : Evidence) (s : State) (ev : Event) :
    (step e s ev).task = s.task ∧
    (∀ f, f ∈ (step e s ev).seen → f ∈ s.seen ∨ (ev = .fact f ∧ f ∈ e.facts)) ∧
    (∀ q a, (step e s ev).phase = .cancelled q a →
      s.phase = .cancelled q a ∨ (ev = .fact (.decide a) ∧ .escalate q ∈ s.seen ∧
      .decide a ∈ e.facts ∧ cancelBound s.task q a = true ∧ permitted e s.task a .cancel s.now = true ∧ s.phase = .waitingHuman q)) := by
  cases ev with
  | fact f =>
    simp only [step]; split
    next hg =>
      generalize hc : cancellation e s f = slot
      cases slot with
      | some pair =>
        obtain ⟨q,a⟩ := pair
        obtain ⟨rfl, prior, bound, valid, waiting⟩ := cancellation_origin _ _ _ _ _ hc
        simp_all [record]
      | none =>
        cases hu : ordinaryUpdate e s f with
        | none => simp; exact ⟨fun _ mem => Or.inl mem, fun _ _ h => Or.inl h⟩
        | some u => simp [record, ordinary_never_cancels]; exact ⟨Or.inr hg.1, fun _ mem => Or.inl mem⟩
    next => simp; exact ⟨fun _ mem => Or.inl mem, fun _ _ h => Or.inl h⟩
  | tick t => obtain ⟨ident,seen,nc⟩ := timed_properties s t; simpa [step, ident, seen] using nc
  | observeArchive r => simp only [step]; split <;> simp
  | rawCancel | rawArchive | technicalWait | retry => simp [step]

/-- `before` ends at an actual waiting-human state. Its accepted escalation
occurred before the exact trusted cancel action in the original execution. -/
def CancelHistory (e : Evidence) (t : Task) (events : List Event) (q : Question) (a : Consent) : Prop :=
  ∃ before after, events = before ++ .fact (.decide a) :: after ∧
    .fact (.escalate q) ∈ before ∧ .escalate q ∈ e.facts ∧ (run e (initial t) before).phase = .waitingHuman q ∧
    .decide a ∈ e.facts ∧ cancelBound t q a = true ∧ permitted e t a .cancel (run e (initial t) before).now = true

private theorem appendInduction {α : Type} {motive : List α → Prop} (xs : List α)
    (nil : motive []) (append_singleton : ∀ pre ev, motive pre → motive (pre ++ [ev])) : motive xs := by
  have h : ∀ ys : List α, motive ys.reverse := by
    intro ys; induction ys with
    | nil => exact nil
    | cons x tail ih => simpa using append_singleton tail.reverse x ih
  simpa using h xs.reverse

private theorem trace_evidence (e : Evidence) (t : Task) (events : List Event) :
    let s := run e (initial t) events
    s.task = t ∧ (∀ f, f ∈ s.seen → .fact f ∈ events ∧ f ∈ e.facts) ∧
    (∀ q a, s.phase = .cancelled q a → CancelHistory e t events q a) := by
  induction events using appendInduction with
  | nil => simp [run, initial]
  | append_singleton pre ev ih =>
    let s := run e (initial t) pre
    obtain ⟨task,seen,cancel⟩ := ih
    obtain ⟨stable, retained, source⟩ := one_step e s ev
    change (fun s : State => _) (run e (initial t) (pre ++ [ev]))
    simp only [run, List.foldl_append, List.foldl_cons, List.foldl_nil] at *
    refine ⟨stable.trans task, ?_, ?_⟩
    · intro f hf
      rcases retained f hf with old | ⟨rfl, trust⟩
      · exact ⟨List.mem_append_left _ (seen f old).1, (seen f old).2⟩
      · simp [trust]
    · intro q a outcome
      rcases source q a outcome with old | ⟨eq, prior, trust, bound, valid, waiting⟩
      · obtain ⟨prefix1, tail1, eq1, esc, was, cert⟩ := cancel q a old
        exact ⟨prefix1, tail1 ++ [ev], by simp [eq1], esc, was, cert⟩
      · subst ev
        exact ⟨pre, [], rfl, (seen _ prior).1, (seen _ prior).2, waiting, trust, by have id : s.task = t := task; simpa only [id] using bound, by have id : s.task = t := task; simpa only [id] using valid⟩

theorem cancelled_requires_prior_escalation_and_authorized_consent (e : Evidence) (t : Task)
    (events : List Event) (q : Question) (a : Consent) (h : (run e (initial t) events).phase = .cancelled q a) :
    CancelHistory e t events q a := (trace_evidence e t events).2.2 q a h

theorem task_identity_stable (e : Evidence) (t : Task) (events : List Event) :
    (run e (initial t) events).task = t := (trace_evidence e t events).1

/-- The two time coordinates are independent authoritative facts. Ingesting an
old signed decision after receiving the escalation cannot make it lawful. -/
theorem cancel_has_later_issuance_exact_scope_and_signer (t : Task) (q : Question) (a : Consent)
    (valid : cancelBound t q a = true) : q.issuedAt < a.issuedAt ∧ a.taskKey = t.key ∧ q.taskKey = t.key ∧
    a.scope = some q ∧ a.signer = q.recipient ∧ a.signer = t.cancelAuthority ∧ a.intent = .cancel := by
  simp only [cancelBound, Bool.and_eq_true, beq_iff_eq, decide_eq_true_eq] at valid
  obtain ⟨⟨⟨⟨⟨⟨hq,ha⟩,scope⟩,who⟩,right⟩,action⟩,order⟩ := valid
  exact ⟨order,ha,hq,scope,who,right,action⟩

theorem no_authorized_cancel_unreachable (e : Evidence) (t : Task) (events : List Event)
    (absent : ∀ q a, .decide a ∈ e.facts → cancelBound t q a = false) :
    (run e (initial t) events).phase.kind ≠ .cancelled := by
  cases hp : (run e (initial t) events).phase <;> simp [Phase.kind]
  rename_i q a
  obtain ⟨_,_,_,_,_,_,trusted,bound,_⟩ := cancelled_requires_prior_escalation_and_authorized_consent e t events q a hp
  simp [absent q a trusted] at bound

theorem consumed_fact_replay_is_noop (e : Evidence) (s : State) (f : Fact) (applied : f ∈ s.seen) :
    step e s (.fact f) = s := by simp [step, applied]

theorem conflicting_receipt_ref_rejected (e : Evidence) (s : State) (f other : Fact)
    (listed : other ∈ e.facts) (same : other.ref = f.ref) (different : other ≠ f) :
    step e s (.fact f) = s := by
  have invalid : unambiguous e f ≠ true := by
    intro h
    have := (List.all_eq_true.mp h) other listed
    simp [same, different] at this
  simp [step, invalid]

theorem terminal_phase_survives (e : Evidence) (s : State) (ev : Event)
    (terminal : s.phase.kind = .completed ∨ s.phase.kind = .cancelled) :
    (step e s ev).phase = s.phase := by
  cases hp : s.phase <;> simp_all [Phase.kind]
  all_goals cases ev <;> simp [step, timed, hp, cancellation, ordinaryUpdate, Phase.kind]
  all_goals split <;> simp_all [hp, cancellation, ordinaryUpdate, Phase.kind]
  all_goals rename_i f _ _; cases f <;> simp_all [hp, cancellation, ordinaryUpdate]

theorem terminal_phase_absorbs_every_trace (e : Evidence) (s : State) (es : List Event)
    (terminal : s.phase.kind = .completed ∨ s.phase.kind = .cancelled) : (run e s es).phase = s.phase := by
  induction es generalizing s with
  | nil => rfl
  | cons ev es ih =>
    have one := terminal_phase_survives e s ev terminal
    have next := ih (step e s ev) (by simpa [one] using terminal)
    exact next.trans one

theorem raw_archive_cancel_and_technical_events_preserve_state (e : Evidence) (s : State) :
    step e s .rawArchive = s ∧ step e s .rawCancel = s ∧ step e s .technicalWait = s ∧ step e s .retry = s := by
  simp [step]

theorem archive_keeps_business_attribution (e : Evidence) (s : State) (r : ArchiveRecord) :
    (step e s (.observeArchive r)).phase = s.phase ∧ (step e s (.observeArchive r)).task = s.task := by
  simp only [step]; split <;> simp

theorem due_tick_restores_and_marks_recheck (e : Evidence) (s : State) (origin : Origin) (grant : Consent)
    (due now : Nat) (held : s.phase = .deferred origin grant due) (elapsed : due ≤ max s.now now) :
    (step e s (.tick now)).phase = origin.restore ∧ (step e s (.tick now)).reviewDue = some grant.receipt := by
  simp [step, timed, held, elapsed]

theorem early_tick_preserves_deferral (e : Evidence) (s : State) (origin : Origin) (grant : Consent)
    (due now : Nat) (held : s.phase = .deferred origin grant due) (early : max s.now now < due) :
    (step e s (.tick now)).phase = .deferred origin grant due := by simp [step, timed, held, Nat.not_le_of_lt early]

private def taskOne : Task := ⟨1,70,2,3,3,41⟩
private def questionOne : Question := ⟨taskOne.key,10,1,3,100,4⟩
private def cancelOne : Consent := ⟨taskOne.key,some questionOne,3,.cancel,200,5⟩
private def holdOne : Consent := ⟨taskOne.key,some questionOne,3,.postpone 12,201,5⟩
private def answerOne : Consent := ⟨taskOne.key,some questionOne,3,.answer,202,6⟩
private def acceptedOne : Acceptance := ⟨taskOne.key,70,2,300⟩
private def trustedOne : Evidence := ⟨[.escalate questionOne,.decide cancelOne,.decide holdOne,.decide answerOne,
  .accept acceptedOne],[⟨taskOne.key,400⟩],[⟨taskOne.key,3,.cancel,0,none⟩,⟨taskOne.key,3,.postpone,0,none⟩]⟩
private def openOne := initial taskOne
private def waitingOne := run trustedOne openOne [.tick 5,.fact (.escalate questionOne)]
private def heldOne := step trustedOne waitingOne (.fact (.decide holdOne))

theorem authorized_over_continuous_source_window (e : Evidence) (t : Task) (a : Consent) (r : Right)
    (now : Nat) (allowed : permitted e t a r now = true) :
    a.issuedAt ≤ now ∧ ∃ w ∈ e.windows, w.taskKey = t.key ∧ w.subject = a.signer ∧
      w.right = r ∧ w.grantAt ≤ a.issuedAt ∧ ∀ endAt ∈ w.revokedAt, now < endAt := by
  simp only [permitted, Bool.and_eq_true, decide_eq_true_eq, List.any_eq_true, beq_iff_eq] at allowed
  obtain ⟨time,w,member,⟨⟨⟨⟨identity,subject⟩,right⟩,issued⟩,revocation⟩⟩ := allowed
  refine ⟨time,w,member,identity,subject,right,issued,?_⟩
  cases hw : w.revokedAt <;> simp_all

theorem lawful_cancellation_and_archive_are_reachable :
    let s := run trustedOne waitingOne [.fact (.decide cancelOne),.observeArchive ⟨taskOne.key,400⟩]
    s.phase = .cancelled questionOne cancelOne ∧ s.archived = true ∧ s.task = taskOne := by decide

theorem lawful_deferral_unanswered_returns_to_person :
    heldOne.phase = .deferred (.waitingHuman questionOne) holdOne 12 ∧
    (run trustedOne heldOne [.tick 12,.fact (.decide holdOne)]).phase = .waitingHuman questionOne ∧
    (step trustedOne heldOne (.tick 12)).reviewDue = some holdOne.receipt := by decide

theorem answered_deferral_returns_to_work_and_original_acceptance_completes :
    let resumed := run trustedOne heldOne [.tick 6,.fact (.decide answerOne),.tick 12]
    resumed.phase = .inProgress ∧ resumed.reviewDue = some holdOne.receipt ∧
    (step trustedOne resumed (.fact (.accept acceptedOne))).phase = .completed acceptedOne := by decide

theorem direct_presigned_same_tick_revoked_and_wrong_context_cancel_refused :
    let tryCancel := fun (s : State) (a : Consent) (windows : List GrantWindow) =>
      step {trustedOne with facts := [.decide a], windows} s (.fact (.decide a)) = s
    tryCancel openOne cancelOne trustedOne.windows ∧
    tryCancel waitingOne {cancelOne with issuedAt := 3} trustedOne.windows ∧
    tryCancel waitingOne {cancelOne with issuedAt := 4} trustedOne.windows ∧
    tryCancel waitingOne cancelOne [⟨taskOne.key,3,.cancel,0,some 5⟩] ∧
    tryCancel waitingOne {cancelOne with signer := 9} trustedOne.windows ∧
    tryCancel waitingOne {cancelOne with taskKey := {taskOne.key with id := 9}} trustedOne.windows ∧
    tryCancel waitingOne {cancelOne with scope := some {questionOne with revision := 0}} trustedOne.windows := by decide

theorem same_number_replacement_cannot_reuse_original_facts :
    let oldFacts := [.tick 5,.fact (.escalate questionOne),.fact (.decide cancelOne),.fact (.accept acceptedOne)]
    (run trustedOne (initial {taskOne with incarnation := 42}) oldFacts).phase = .inProgress ∧
    (run trustedOne (initial {taskOne with originalAC := 71}) oldFacts).phase = .inProgress := by decide

theorem answered_newer_question_blocks_late_old_question_and_cancel :
    let newer := {questionOne with revision := 2, issuedAt := 8, escalationReceipt := 101}
    let reply := {answerOne with scope := some newer, issuedAt := 9, receipt := 203}
    let e := {trustedOne with facts := [.escalate newer,.decide reply,.escalate questionOne,.decide cancelOne]}
    let handled := run e openOne [.tick 9,.fact (.escalate newer),.fact (.decide reply)]
    handled.phase = .inProgress ∧ .escalate questionOne ∉ handled.seen ∧
    run e handled [.fact (.escalate questionOne),.fact (.decide cancelOne)] = handled := by decide

/-- The intake identity and duty remain bound to the accepted source fact. For
postponement `checkedAt` is a witness from a legitimate approval window; that
window may subsequently expire. The signed due tick stays unchanged. -/
def SourceBacked (e : Evidence) (t : Task) (journal : List Fact) : Phase → Prop
  | .completed a => .accept a ∈ journal ∧ .accept a ∈ e.facts ∧ a.taskKey = t.key ∧
      a.criterion = t.originalAC ∧ a.signer = t.acceptanceAuthority
  | .deferred _ a due => .decide a ∈ journal ∧ .decide a ∈ e.facts ∧ a.taskKey = t.key ∧
      a.signer = t.deferAuthority ∧ a.intent = .postpone due ∧
      ∃ checkedAt, permitted e t a .postpone checkedAt = true ∧ checkedAt < due
  | _ => True

private theorem backed_extend (e : Evidence) (s : State) (f : Fact) (p : Phase)
    (h : SourceBacked e s.task s.seen p) : SourceBacked e s.task (f :: s.seen) p := by
  cases p <;> simp_all [SourceBacked]

private theorem restored_backed (e : Evidence) (t : Task) (seen : List Fact) (o : Origin) :
    SourceBacked e t seen o.restore := by cases o <;> trivial

private theorem ordinary_backed (e : Evidence) (s : State) (f : Fact) (u : Update)
    (applied : ordinaryUpdate e s f = some u) (listed : f ∈ e.facts)
    (prev : SourceBacked e s.task s.seen s.phase) : SourceBacked e s.task (f :: s.seen) u.phase := by
  cases hp : s.phase <;> cases f <;> simp [hp, ordinaryUpdate] at applied
  all_goals try (obtain ⟨conditions,rfl⟩ := applied; simp_all [SourceBacked, Update.phase, Origin.restore])
  all_goals try (split at applied <;> simp_all)
  all_goals try (split at applied <;> simp_all)
  all_goals try (obtain ⟨conditions,rfl⟩ := applied; simp_all [SourceBacked, Update.phase, Origin.restore])
  all_goals try (subst u; simp_all [SourceBacked, Update.phase, Origin.restore])
  case inProgress.decide.h_1.intro => exact ⟨s.now, conditions.2.2.2⟩
  case waitingHuman.decide.isFalse.h_1.intro => exact ⟨s.now, conditions.2.2.2.1, conditions.2.2.2.2.2⟩

private theorem step_backed (e : Evidence) (s : State) (ev : Event)
    (prev : SourceBacked e s.task s.seen s.phase) :
    let next := step e s ev
    SourceBacked e next.task next.seen next.phase := by
  cases ev with
  | fact f =>
    simp only [step]; split
    next hg =>
      cases hc : cancellation e s f with
      | some pair => cases pair; trivial
      | none => cases hu : ordinaryUpdate e s f with
        | some u => exact ordinary_backed e s f u hu hg.1 prev
        | none => exact prev
    next => exact prev
  | tick t =>
    cases hp : s.phase with
    | deferred origin a n =>
      by_cases due : n ≤ max s.now t
      · simpa only [step,timed,hp,if_pos due] using restored_backed e s.task s.seen origin
      · simpa only [step,timed,hp,if_neg due] using prev
    | _ => simpa only [step,timed,hp] using prev
  | observeArchive r => simp only [step]; split <;> exact prev
  | rawArchive | rawCancel | technicalWait | retry => exact prev

theorem source_backed_on_every_trace (e : Evidence) (s : State) (es : List Event)
    (initially : SourceBacked e s.task s.seen s.phase) :
    let next := run e s es
    SourceBacked e next.task next.seen next.phase := by
  induction es generalizing s with
  | nil => exact initially
  | cons ev es ih => exact ih (step e s ev) (step_backed e s ev initially)

theorem completed_requires_trusted_original_acceptance (e : Evidence) (t : Task) (es : List Event) (a : Acceptance)
    (done : (run e (initial t) es).phase = .completed a) :
    .fact (.accept a) ∈ es ∧ .accept a ∈ e.facts ∧ a.taskKey = t.key ∧ a.criterion = t.originalAC ∧ a.signer = t.acceptanceAuthority := by
  have h := source_backed_on_every_trace e (initial t) es (by trivial)
  simp only [done, SourceBacked, task_identity_stable] at h
  exact ⟨((trace_evidence e t es).2.1 _ h.1).1, h.2⟩

theorem deferral_requires_trusted_personal_approval (e : Evidence) (t : Task) (es : List Event)
    (origin : Origin) (a : Consent) (due : Nat) (held : (run e (initial t) es).phase = .deferred origin a due) :
    .fact (.decide a) ∈ es ∧ .decide a ∈ e.facts ∧ a.taskKey = t.key ∧ a.signer = t.deferAuthority ∧
      a.intent = .postpone due ∧ ∃ checkedAt, permitted e t a .postpone checkedAt = true ∧ checkedAt < due := by
  have h := source_backed_on_every_trace e (initial t) es (by trivial)
  simp only [held, SourceBacked, task_identity_stable] at h
  exact ⟨((trace_evidence e t es).2.1 _ h.1).1, h.2⟩

theorem personal_defer_keeps_other_designated_recipient :
    let other := {questionOne with recipient := 9}
    let special := {holdOne with scope := some other}
    let e := {trustedOne with facts := [.escalate other,.decide special]}
    let paused := run e openOne [.tick 5,.fact (.escalate other),.fact (.decide special)]
    paused.phase = .deferred (.waitingHuman other) special 12 ∧
    (step e paused (.tick 12)).phase = .waitingHuman other := by decide

theorem tick_never_changes_archive (s : State) (now : Nat) : (timed s now).archived = s.archived := by
  cases hp : s.phase <;> simp [timed,hp]
  split <;> rfl

private theorem archive_origin (e : Evidence) (s : State) (ev : Event)
    (flag : (step e s ev).archived = true) : s.archived = true ∨
    ∃ r, ev = .observeArchive r ∧ r ∈ e.archives ∧ r.taskKey = s.task.key ∧
    (s.phase.kind = .completed ∨ s.phase.kind = .cancelled) := by
  cases ev with
  | fact f =>
    apply Or.inl
    simp only [step] at flag; split at flag
    next => cases hc : cancellation e s f with
      | some pair => cases pair; simpa [hc,record] using flag
      | none => cases hu : ordinaryUpdate e s f <;> simpa [hc,hu,record] using flag
    next => exact flag
  | tick now => exact Or.inl (by simpa only [step,tick_never_changes_archive] using flag)
  | observeArchive r =>
    simp only [step] at flag; split at flag
    next h => exact Or.inr ⟨r,rfl,h⟩
    next => exact Or.inl flag
  | rawCancel | rawArchive | technicalWait | retry => exact Or.inl flag

theorem reachable_archive_requires_terminal_source_observation (e : Evidence) (t : Task) (es : List Event)
    (flag : (run e (initial t) es).archived = true) :
    ((run e (initial t) es).phase.kind = .completed ∨ (run e (initial t) es).phase.kind = .cancelled) ∧
    ∃ r ∈ e.archives, r.taskKey = t.key ∧ .observeArchive r ∈ es := by
  induction es using appendInduction with
  | nil => contradiction
  | append_singleton pre ev ih =>
    let s := run e (initial t) pre
    have next : run e (initial t) (pre ++ [ev]) = step e s ev := by simp [run, s]
    rw [next] at flag ⊢
    rcases archive_origin e s ev flag with old | ⟨r,rfl,registered,boundKey,terminal⟩
    · obtain ⟨terminal,r,reg,key,mem⟩ := ih old
      have hp := terminal_phase_survives e s ev terminal
      exact ⟨hp ▸ terminal,r,reg,key,List.mem_append_left _ mem⟩
    · have hp := (archive_keeps_business_attribution e s r).1
      exact ⟨hp ▸ terminal,r,registered,by simpa [s,task_identity_stable] using boundKey,by simp⟩

end Proposed.FiveState
