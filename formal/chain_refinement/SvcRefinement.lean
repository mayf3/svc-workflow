import Lean

/-!
Offline Svc projection of one completed, managed, assignee-initiated
personal_content_v1 lane. The SQL event stream is ordered by event_sequence.
The reference language below has no cursor, mutable history or trusted
"accepted" flag. Every event needs a matching command and a Svc-side witness.
The successful trace includes one linked answer and four submissions.
-/

namespace Chain.Svc
open Lean

structure Scope where
  domain : String
  instanceId : String
  visit : String
  caseId : String
  question : String
  deriving DecidableEq

structure Answer where
  scope : Scope
  revision : Nat
  human : String
  request : String
  digest : String
  message : String
  channel : String
  deriving DecidableEq

structure Authority where
  domain : String
  owner : String
  epoch : Nat
  deriving DecidableEq

structure Resolution where
  command : String
  event : String
  owner : String
  seq : Nat
  deriving DecidableEq

structure Evidence where
  original : Answer
  proof : Answer
  winner : Answer
  verified : Answer
  receipt : String
  verifiedReceipt : String
  linkedReceipt : String
  linkScope : Scope
  link : Resolution
  database : Resolution
  authority : Authority
  before : Authority
  after : Authority

/-- Four independently projected identities, the actual winning receipt,
    the answer-to-resolution join, and two bracketing eligibility reads. -/
def Eligible (e : Evidence) : Prop :=
  e.original = e.proof ∧ e.winner = e.proof ∧ e.verified = e.winner ∧
  e.receipt = e.verifiedReceipt ∧ e.linkedReceipt = e.verifiedReceipt ∧
  e.linkScope = e.verified.scope ∧ e.link = e.database ∧ e.link.seq = 4 ∧
  e.authority.domain = e.original.scope.domain ∧
  e.authority.owner = e.link.owner ∧ e.authority.epoch > 0 ∧
  e.authority = e.before ∧ e.before = e.after

instance (e : Evidence) : Decidable (Eligible e) := by unfold Eligible; infer_instance

theorem binding (e : Evidence) (ok : Eligible e) :
    e.winner = e.original ∧ e.linkScope = e.original.scope ∧
    e.linkedReceipt = e.receipt ∧ e.database.owner = e.after.owner ∧
    e.authority.epoch = e.after.epoch := by
  obtain ⟨a,b,c,d,f,g,h,_,_,k,_,m,n⟩ := ok
  exact ⟨b.trans a.symm, by rw [g,c,b,a], f.trans d.symm, by rw [← h,← k,m,n], by rw [m,n]⟩

/-- The eligibility epoch must be monotone on *one* authoritative source.
    Endpoint equality rules out an interior change, even if the owner returned. -/
theorem sameEpoch (e : Evidence) (ok : Eligible e)
    (epoch : Nat → Nat) (mono : ∀ i j, i ≤ j → epoch i ≤ epoch j)
    (l i u : Nat) (lo : l ≤ i) (hi : i ≤ u)
    (left : epoch l = e.before.epoch) (right : epoch u = e.after.epoch) :
    epoch i = e.authority.epoch := by
  obtain ⟨_,_,_,_,_,_,_,_,_,_,_,a,b⟩ := ok
  rw [← a] at left
  rw [← b,← a] at right
  exact Nat.le_antisymm (Nat.le_trans (mono i u hi) (Nat.le_of_eq right))
    (Nat.le_trans (Nat.le_of_eq left.symm) (mono l i lo))

/-- The SQL effect and the two EventData columns are independent
observations. An ADVANCE into the success terminal remains ADVANCE. -/
structure Edge where
  effect : Option String
  key : Option String
  reported : Option String
  deriving DecidableEq

def noEdge : Edge := ⟨none,none,none⟩

def forward (key : String) : Edge :=
  ⟨some "ADVANCE",some key,some "ADVANCE"⟩

structure Row where
  domain : String
  instanceId : String
  source : Option String
  target : String
  submission : Option String
  event : String
  command : String
  eventType : String
  commandType : String
  actor : String
  principal : String
  old : Nat
  version : Nat
  seq : Nat
  status : String
  response : Nat
  edge : Edge

/-- Labels of the reference trace, independent of the database identifiers. -/
inductive Action where
  | create | request | escalate | resolve | submit (key : String)
  deriving DecidableEq

def kinds : Action → String × String
  | .create   => ("INSTANCE_CREATED", "CREATE_WORKFLOW_INSTANCE")
  | .request  => ("ASSISTANCE_REQUESTED", "REQUEST_WORKFLOW_ASSISTANCE")
  | .escalate => ("ASSISTANCE_ESCALATED_TO_HUMAN", "ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN")
  | .resolve  => ("ASSISTANCE_RESOLVED", "RESOLVE_WORKFLOW_ASSISTANCE")
  | .submit _ => ("WORKFLOW_TRANSITION_COMMITTED", "EXECUTE_WORKFLOW_TRANSITION")

def expectedEdge : Action → Edge
  | .submit key => forward key
  | _ => noEdge

structure Frame where
  action : Action
  actor : String
  source : Option String
  target : String
  submission : Option String := none
  event : Option String := none
  command : Option String := none

structure Submission where
  visit : String
  id : String

structure Lane where
  evidence : Evidence
  creator : String
  requestEvent : String
  requestCommand : String
  outline : Submission
  candidate : Submission
  approval : Submission
  delivery : Submission
  finalVisit : String
  rows : List Row

def frames (l : Lane) : List Frame :=
  let s := l.evidence.original.scope
  let owner := l.evidence.authority.owner
  let r := l.evidence.database
  let submit := fun (key : String) (a : Submission) (target actor : String) =>
    Frame.mk (.submit key) actor (some a.visit) target (some a.id) none none
  [ ⟨.create, l.creator, none, s.visit, none, none, none⟩,
    ⟨.request, owner, some s.visit, s.visit, none, some l.requestEvent, some l.requestCommand⟩,
    ⟨.escalate, owner, some s.visit, s.visit, none, some s.question, none⟩,
    ⟨.resolve, r.owner, some s.visit, s.visit, none, some r.event, some r.command⟩,
    submit "outline_ready" l.outline l.candidate.visit owner,
    submit "candidate_ready" l.candidate l.approval.visit owner,
    submit "approved_for_publish" l.approval l.delivery.visit l.creator,
    submit "content_completed" l.delivery l.finalVisit owner ]

def Anchored (id : Option String) (actual : String) : Prop := id = none ∨ id = some actual

instance (id : Option String) (actual : String) : Decidable (Anchored id actual) := by
  unfold Anchored
  infer_instance

def Corresponds (s : Scope) (n : Nat) (f : Frame) (r : Row) : Prop :=
  r.domain = s.domain ∧ r.instanceId = s.instanceId ∧
  r.old = n ∧ r.version = n + 1 ∧ r.seq = r.version ∧
  r.status = "COMPLETED" ∧ 200 ≤ r.response ∧ r.response < 300 ∧
  (r.eventType, r.commandType) = kinds f.action ∧
  r.actor = f.actor ∧ r.principal = r.actor ∧
  r.source = f.source ∧ r.target = f.target ∧ r.submission = f.submission ∧
  Anchored f.event r.event ∧ Anchored f.command r.command ∧
  r.edge = expectedEdge f.action

instance (s : Scope) (n : Nat) (f : Frame) (r : Row) : Decidable (Corresponds s n f r) := by
  unfold Corresponds
  infer_instance

/-- The abstract semantics pairs each committed transition with precisely
    one matching observation. Unknown/incomplete rows cannot stutter. -/
inductive Trace (s : Scope) : Nat → List Frame → List Row → Prop where
  | nil (n) : Trace s n [] []
  | cons {n f r fs rs} (hit : Corresponds s n f r) (tail : Trace s (n + 1) fs rs) :
      Trace s n (f :: fs) (r :: rs)

structure Cursor where
  todo : List Frame
  version : Nat
  events : List String
  commands : List String

def step (s : Scope) (c : Cursor) (r : Row) : Option Cursor :=
  match c.todo with
  | [] => none
  | f :: fs =>
    if Corresponds s c.version f r ∧ r.event ∉ c.events ∧ r.command ∉ c.commands then
      some ⟨fs, r.version, r.event :: c.events, r.command :: c.commands⟩
    else none

def replay (s : Scope) (c : Cursor) : List Row → Option Cursor
  | [] => some c
  | r :: rs => (step s c r).bind fun d => replay s d rs

theorem replayAppend (s : Scope) (c : Cursor) (xs ys : List Row) :
    replay s c (xs ++ ys) = (replay s c xs).bind fun d => replay s d ys := by
  induction xs generalizing c with
  | nil => rfl
  | cons r xs ih =>
    simp only [List.cons_append,replay]
    cases step s c r with
    | none => rfl
    | some d => exact ih d

theorem failedPrefix {s : Scope} {c : Cursor} {xs : List Row}
    (fail : replay s c xs = none) (ys : List Row) : replay s c (xs ++ ys) = none := by
  rw [replayAppend,fail]
  rfl

theorem noDuplicateStep {s : Scope} {c : Cursor} {r : Row}
    (dup : r.event ∈ c.events ∨ r.command ∈ c.commands) : step s c r = none := by
  cases h : c.todo with
  | nil => simp [step,h]
  | cons f fs =>
    rw [step,h]
    have bad : ¬(Corresponds s c.version f r ∧ r.event ∉ c.events ∧ r.command ∉ c.commands) :=
      fun a => dup.elim a.2.1 a.2.2
    simp [bad]

/-- Freshness of the consumed prefix with respect to the incoming state. -/
def Fresh (seen incoming : List String) : Prop :=
  incoming.Nodup ∧ ∀ x ∈ seen, x ∉ incoming

theorem freshCons {seen ids : List String} {x : String}
    (newId : x ∉ seen) (tail : Fresh (x :: seen) ids) : Fresh seen (x :: ids) := by
  refine ⟨List.nodup_cons.mpr ⟨tail.2 x (by simp), tail.1⟩, ?_⟩
  intro y old mem
  rcases List.mem_cons.mp mem with h|h
  · exact newId (h ▸ old)
  · exact tail.2 y (by simp [old]) h

/-- Forward simulation for *any prefix* and *any initial replay cursor*. -/
theorem simulate {s : Scope} {c d : Cursor} {rs : List Row} (ok : replay s c rs = some d) :
    ∃ fs, c.todo = fs ++ d.todo ∧ Trace s c.version fs rs ∧
      d.version = c.version + rs.length ∧
      Fresh c.events (rs.map Row.event) ∧ Fresh c.commands (rs.map Row.command) := by
  induction rs generalizing c with
  | nil =>
    simp [replay] at ok
    subst d
    exact ⟨[],rfl,.nil _,rfl,by simp [Fresh]⟩
  | cons r rs ih =>
    cases eq : c.todo with
    | nil => simp [replay,step,eq] at ok
    | cons f fs =>
      by_cases h : Corresponds s c.version f r ∧ r.event ∉ c.events ∧ r.command ∉ c.commands
      · simp only [replay,step,eq,h] at ok
        obtain ⟨gs,rest,path,version,freshE,freshC⟩ := ih ok
        have v : r.version = c.version + 1 := h.1.2.2.2.1
        refine ⟨f :: gs, ?_, ?_, ?_, freshCons h.2.1 freshE, freshCons h.2.2 freshC⟩
        · rw [List.cons_append, ← rest]
        · rw [v] at path
          exact .cons h.1 path
        · rw [List.length_cons]
          simp only at version
          omega
      · simp [replay,step,eq,h] at ok

theorem Trace.size {s n fs rs} (h : Trace s n fs rs) : rs.length = fs.length := by
  induction h with
  | nil => rfl
  | cons _ _ ih => simp [ih]

theorem Trace.rowAt {s n fs rs} (h : Trace s n fs rs) (i : Nat)
    {r : Row} (hit : rs[i]? = some r) :
    ∃ f, fs[i]? = some f ∧ Corresponds s (n + i) f r := by
  induction h generalizing i with
  | nil => simp at hit
  | @cons n f a fs rs first _ ih =>
    cases i with
    | zero =>
      simp at hit
      subst r
      exact ⟨f,rfl,first⟩
    | succ i =>
      obtain ⟨g,whereAt,matchAt⟩ := ih i hit
      exact ⟨g,whereAt,by rwa [show n + i.succ = n + 1 + i by omega]⟩

theorem Trace.contiguous {s n fs rs} (h : Trace s n fs rs) (i : Nat)
    {r : Row} (hit : rs[i]? = some r) :
    r.domain = s.domain ∧ r.instanceId = s.instanceId ∧
    r.old = n + i ∧ r.seq = n + i + 1 ∧ r.version = r.seq := by
  obtain ⟨_,_,dom,inst,old,v,seq,_⟩ := h.rowAt i hit
  exact ⟨dom,inst,old,seq.trans v,seq.symm⟩

theorem Trace.ordered {s n fs rs} (h : Trace s n fs rs) (i j : Nat) (lt : i < j)
    {a b : Row} (x : rs[i]? = some a) (y : rs[j]? = some b) : a.seq < b.seq := by
  rw [(h.contiguous i x).2.2.2.1,(h.contiguous j y).2.2.2.1]
  omega

/-- No helper can turn a missing event or a repeated command into success.
    The new cursor never escapes its local replay. -/
def accepts (l : Lane) : Bool :=
  match replay l.evidence.original.scope ⟨frames l,0,[],[]⟩ l.rows with
  | some d => d.todo.isEmpty && decide (Eligible l.evidence)
  | none => false

structure Complete (l : Lane) : Prop where
  eligible : Eligible l.evidence
  path : Trace l.evidence.original.scope 0 (frames l) l.rows
  events : (l.rows.map Row.event).Nodup
  commands : (l.rows.map Row.command).Nodup

theorem Trace.edges {s n fs rs} (h : Trace s n fs rs) :
    rs.map Row.edge = fs.map (fun f => expectedEdge f.action) := by
  induction h with
  | nil => rfl
  | cons hit _ ih =>
    obtain ⟨_,_,_,_,_,_,_,_,_,_,_,_,_,_,_,_,edge⟩ := hit
    simp only [List.map_cons,edge,ih]

/-- This is the exact committed path, including the author's approval.
No event name or fresh visit can stand in for the executed direction. -/
theorem forwardOnly {l : Lane} (ok : Complete l) :
    l.rows.map Row.edge = [noEdge,noEdge,noEdge,noEdge,
      forward "outline_ready",forward "candidate_ready",
      forward "approved_for_publish",forward "content_completed"] :=
  ok.path.edges

theorem accepts_sound {l : Lane} (ok : accepts l = true) : Complete l := by
  unfold accepts at ok
  cases eq : replay l.evidence.original.scope ⟨frames l,0,[],[]⟩ l.rows with
  | none => simp [eq] at ok
  | some d =>
    simp [eq] at ok
    obtain ⟨fs,eqs,path,_,a,b⟩ := simulate eq
    simp [ok.1] at eqs
    subst fs
    exact ⟨ok.2,path,a.1,b.1⟩

theorem wrongSize {l : Lane} (n : l.rows.length ≠ 8) : accepts l = false := by
  cases eq : accepts l with
  | false => rfl
  | true => exact False.elim (n (accepts_sound eq).path.size)

/-- The third event must be the actual escalation in the same context
    as the winning answer and the unique resolution link. -/
theorem escalationAnchor {l : Lane} (ok : Complete l) {r : Row}
    (hit : l.rows[2]? = some r) :
    r.event = l.evidence.linkScope.question ∧ r.source = some l.evidence.linkScope.visit ∧
    r.target = l.evidence.linkScope.visit ∧ r.seq = 3 := by
  obtain ⟨f,whereAt,matchAt⟩ := ok.path.rowAt 2 hit
  simp [frames] at whereAt
  subst f
  rw [(binding _ ok.eligible).2.1]
  obtain ⟨_,_,_,v,seq,_,_,_,_,_,_,source,target,_,event,_⟩ := matchAt
  simp [Anchored] at event
  exact ⟨event.symm,source,target,seq.trans v⟩

theorem resolutionAnchor {l : Lane} (ok : Complete l) {r : Row}
    (hit : l.rows[3]? = some r) :
    r.event = l.evidence.link.event ∧ r.command = l.evidence.link.command ∧
    r.principal = l.evidence.link.owner ∧ r.seq = l.evidence.link.seq := by
  obtain ⟨f,whereAt,matchAt⟩ := ok.path.rowAt 3 hit
  simp [frames] at whereAt
  subst f
  obtain ⟨_,_,_,v,seq,_,_,_,_,actor,principal,_,_,_,event,command,_⟩ := matchAt
  obtain ⟨_,_,_,_,_,_,join,atFour,_⟩ := ok.eligible
  simp [Anchored] at event command
  have actorEq : r.actor = l.evidence.database.owner := actor
  exact ⟨event.symm.trans (congrArg Resolution.event join.symm),
    command.symm.trans (congrArg Resolution.command join.symm),
    (principal.trans actorEq).trans (congrArg Resolution.owner join.symm),
    (seq.trans v).trans atFour.symm⟩

/-! Decoding is total and fallible. A missing key never stands for JSON null.
    Parsing belongs to the trusted observation boundary. The typed proof above
    starts at the resulting rows and independently projected claims. -/
namespace Read

def field (x : Json) (k : String) : Option Json := (x.getObjVal? k).toOption

def text (x : Json) (k : String) : Option String := do
  let s ← (← field x k).getStr?.toOption
  guard (s.toList.any (fun c => c > ' '))
  pure s

def number (x : Json) (k : String) : Option Nat := do
  let n ← (← field x k).getNat?.toOption
  guard (n ≤ 9007199254740991)
  pure n

def hex (s : String) (n : Nat) : Bool :=
  s.length == n && s.toList.all (fun c => c.isDigit || (c >= 'a' && c <= 'f'))

def uuid (x : Json) (k : String) : Option String := do
  let s ← text x k
  let [a,b,c,d,e] := s.splitOn "-" | none
  guard (hex a 8 && hex b 4 && hex c 4 && hex d 4 && hex e 12)
  guard (s != "00000000-0000-0000-0000-000000000000")
  pure s

def nullable (x : Json) (k : String) : Option (Option String) := do
  if (← field x k) == Json.null then pure none else some <$> uuid x k

def array (x : Json) (k : String) : Option (List Json) := do
  pure (← (← field x k).getArr?.toOption).toList

def objectText (x : Json) (k : String) : Option Json := do
  (Json.parse (← text x k)).toOption

def optionalText (x : Json) (k : String) : Option (Option String) := do
  if (← field x k) == Json.null then pure none else some <$> text x k

def edge (x : Json) : Option Edge :=
  Edge.mk <$> optionalText x "transition_effect"
    <*> optionalText x "transition_key" <*> optionalText x "reported_effect"

def row (x : Json) : Option Row :=
  Row.mk <$> uuid x "domain_id"
    <*> uuid x "workflow_instance_id"
    <*> nullable x "source_node_visit_id"
    <*> uuid x "target_node_visit_id"
    <*> nullable x "submission_id"
    <*> uuid x "event_id"
    <*> uuid x "command_id"
    <*> text x "event_type"
    <*> text x "command_type"
    <*> uuid x "actor_principal_id"
    <*> uuid x "principal_id"
    <*> number x "old_workflow_state_version"
    <*> number x "version"
    <*> number x "event_sequence"
    <*> text x "receipt_status"
    <*> number x "response_status"
    <*> edge x

/-- Convert a producer's UTC timestamp to a lexicographically ordered
    nanosecond key. Calendar validity is a precondition of the source data. -/
def timeKey (x : Json) (k : String) : Option String := do
  let raw ← text x k
  let [body,""] := raw.splitOn "Z" | none
  let (stamp,frac) ← match body.splitOn "." with
    | [base] => some (base,"")
    | [base,ns] => if ns.isEmpty then none else some (base,ns)
    | _ => none
  let [day,clock] := stamp.splitOn "T" | none
  let [y,m,d] := day.splitOn "-" | none
  let [h,i,s] := clock.splitOn ":" | none
  guard (y.length == 4 && [m,d,h,i,s].all (fun a => a.length == 2))
  guard (frac.length ≤ 9)
  let digits := y ++ m ++ d ++ h ++ i ++ s ++ frac
  guard (digits.toList.all Char.isDigit)
  pure (digits ++ String.intercalate "" (List.replicate (9 - frac.length) "0"))


def eqText (x : Json) (k expected : String) : Bool := text x k == some expected

def eqNum (x : Json) (k : String) (n : Nat) : Bool := number x k == some n

/-- A pair of missing values is never an identity match. -/
def both (x y : Option String) : Bool :=
  match x, y with
  | some a, some b => a == b
  | _, _ => false

def scope (x : Json) : Option Scope :=
  Scope.mk <$> uuid x "domainId" <*> uuid x "workflowInstanceId" <*> uuid x "nodeVisitId"
    <*> uuid x "assistanceCaseId" <*> uuid x "escalationEventId"

def answer (x : Json) (subject : String) : Option Answer :=
  let q := Scope.mk <$> uuid x "domain_id" <*> uuid x "workflow_instance_id" <*> uuid x "node_visit_id"
    <*> uuid x "assistance_case_id" <*> uuid x "question_id"
  Answer.mk <$> q <*> number x "source_revision" <*> uuid x subject <*> uuid x "request_id"
    <*> text x "answer_digest" <*> text x "source_message_id" <*> text x "channel"

def verified (outer inner : Json) : Option Answer := do
  let q ← scope inner
  guard (eqNum inner "version" 1 && eqText outer "status" "VERIFIED" &&
    eqText inner "verificationResult" "VERIFIED" && eqText outer "questionId" q.question)
  Answer.mk q <$> number outer "sourceRevision" <*> uuid inner "humanPrincipalId"
    <*> uuid outer "requestId" <*> text outer "answerDigest"
    <*> text inner "sourceMessageId" <*> text inner "channel"

def fence (x : Json) : Option Authority :=
  Authority.mk <$> uuid x "domain_id" <*> uuid x "owner" <*> number x "epoch"

def resolution (x : Json) : Option Resolution := do
  guard (eqNum x "version" 1 && eqNum x "workflowStateVersion" 4)
  Resolution.mk <$> uuid x "resolutionCommandId" <*> uuid x "resolutionEventId"
    <*> uuid x "resolverPrincipalId" <*> number x "resolutionEventSequence"

def persisted (x : Json) : Option Resolution := do
  guard (eqNum x "new_workflow_state_version" 4)
  Resolution.mk <$> uuid x "resolve_command_id" <*> uuid x "resolve_event_id"
    <*> uuid x "resolved_by_principal_id" <*> number x "event_sequence"

def chronology (esc questionRow ack : Json) : Option Unit := do
  let issued ← timeKey esc "escalationAt"
  let seen ← timeKey questionRow "verifiedAt"
  let received ← timeKey ack "receivedAt"
  let checked ← timeKey ack "verifiedAt"
  guard (issued ≤ seen ∧ seen ≤ received ∧ received ≤ checked)

def chosen (original questionRow : Json) : Option Unit := do
  let choice ← text original "option_id"
  guard (choice != "DECLINE" && eqText original "action" "CHOOSE")
  let options ← (← array questionRow "options").mapM (fun a => text a "optionId")
  guard (choice ∈ options ∧ options.Nodup)

def question (lane original questionRow ack : Json) (a : Answer) : Option Authority := do
  let esc ← field questionRow "humanGateEscalation"
  guard (eqNum esc "version" 1 && eqText esc "caseStatus" "HUMAN_REQUIRED" &&
    eqNum esc "escalationEventSequence" 3 && eqNum esc "workflowStateVersion" 3 &&
    eqText questionRow "classification" "PERSONAL_DECISION" &&
    eqText questionRow "questionId" a.scope.question &&
    eqText esc "recipientHumanPrincipalId" a.human &&
    eqNum questionRow "sourceRevision" a.revision && a.revision == 1)
  guard (scope esc = some a.scope)
  let frozen ← objectText original "escalation_json"
  guard (eqNum frozen "escalationEventSequence" 3 &&
    both (text frozen "escalationAt") (text esc "escalationAt"))
  chronology esc questionRow ack
  chosen original questionRow
  let birth ← field lane "m5"
  guard ((← number birth "designationEpoch") > 0)
  Authority.mk a.scope.domain <$> uuid esc "domainOwnerPrincipalId" <*> number birth "eligibilityEpoch"

def identity (token : Json) (human use : String) (maxLife : Nat) : Bool :=
  eqText token "iss" "auth-service" && eqText token "aud" "svc-workflow" &&
  eqText token "principal_type" "human" && eqText token "token_use" use &&
  eqText token "sub" human && (number token "lifetime").any (fun n => 0 < n && n ≤ maxLife)

def claimant (lane outbox : Json) : Option Answer := do
  let a ← answer outbox "human_principal_id"
  guard (eqText lane "instance" a.scope.instanceId && a.channel == "personal_workbench" &&
    hex a.digest 64 && eqText outbox "receipt_protocol" "hg005-v1" &&
    eqText outbox "status" "verified" && eqNum outbox "outbound_sends" 1)
  let reader ← field lane "humanReader"
  guard (identity reader a.human "workflow_decision_human" 300 &&
    eqText lane "sessionHuman" a.human &&
    eqText reader "scope" "workflow.decision.answer workflow.decision.read")
  pure a

def proof (lane winner ack : Json) (a : Answer) : Option Answer := do
  let token ← field lane "auth"
  let ref ← text token "reference"
  guard (identity token a.human "decision_confirmation" 120 &&
    eqText winner "reference" ref && eqText ack "verifierAuthorityRef" ref)
  answer token "sub"

def evidence (lane : Json) : Option Evidence := do
  let outbox ← field lane "local"
  let a ← claimant lane outbox
  let winner ← field lane "winner"
  let outer ← field lane "verified"
  let ack ← field outer "verifiedHumanAnswer"
  let link ← field lane "link"
  let [lo,hi] ← array lane "fences" | none
  Evidence.mk a <$> proof lane winner ack a <*> answer winner "sub" <*> verified outer ack
    <*> uuid outbox "verification_receipt_id" <*> uuid ack "verificationReceiptId"
    <*> uuid link "verificationReceiptId" <*> scope link <*> resolution link
    <*> (field lane "resolutionRow" >>= persisted)
    <*> (field lane "question" >>= fun q => question lane outbox q ack a)
    <*> fence lo <*> fence hi

def submission (x : Json) (version : Nat) (tag role : String) : Option Submission := do
  guard (eqNum x "version" version && eqText x "step" tag && eqText x "role" role &&
    eqText x "judgment" "business_commitment_observed")
  Submission.mk <$> uuid x "visit" <*> uuid x "submission"

def resume (x : Json) (a : Answer) (owner : String) : Bool :=
  eqText x "activationState" "ACTIVE" && eqText x "ingress" "assignee" &&
  field x "lastAttemptId" == some Json.null && field x "reason" == some Json.null &&
  eqText x "workflowInstanceId" a.scope.instanceId && eqText x "nodeVisitId" a.scope.visit &&
  eqText x "assistanceCaseId" a.scope.caseId &&
  ["ownerPrincipalId","requesterPrincipalId","resolverPrincipalId"].all (fun k => eqText x k owner) &&
  eqNum x "requestEventSequence" 2 && eqNum x "resolutionEventSequence" 4 &&
  eqNum x "workflowStateVersion" 4 && (uuid x "dispatchIntentId").isSome

end Read

/-- This particular acceptance fixture has four forward submissions, no
    revisit and one original owner. No inference to other templates. -/
def shape (l : Lane) : Prop :=
  l.outline.visit = l.evidence.original.scope.visit ∧
  [l.outline.visit, l.candidate.visit, l.approval.visit, l.delivery.visit, l.finalVisit].Nodup ∧
  [l.outline.id, l.candidate.id, l.approval.id, l.delivery.id].Nodup ∧
  l.creator ≠ l.evidence.authority.owner

instance (l : Lane) : Decidable (shape l) := by unfold shape; infer_instance

open Read in
def extract (lane : Json) (e : Evidence) (rows : List Row) (creator : String) : Option Lane := do
  let birth ← field lane "m5"
  let db ← field lane "resolutionRow"
  guard (both (uuid db "request_command_id") (uuid birth "requestCommandId"))
  let last ← rows.getLast?
  let [a,b,c,d] ← array lane "submissions" | none
  Lane.mk e creator <$> uuid birth "requestEventId" <*> uuid birth "requestCommandId"
    <*> submission a 5 "outline_ready" "owner"
    <*> submission b 6 "candidate_ready" "owner"
    <*> submission c 7 "approved_for_publish" "author"
    <*> submission d 8 "content_completed" "owner"
    <*> pure last.target <*> pure rows

open Read in
def decode (lane : Json) : Option Lane := do
  let e ← evidence lane
  let items ← array lane "events"
  guard (items.length == 8)
  let creator ← uuid (← items.head?) "created_by_principal_id"
  guard (items.all (fun r => eqText r "created_by_principal_id" creator))
  guard (resume (← field lane "wec") e.original e.authority.owner)
  extract lane e (← items.mapM row) creator

def check (lane : Json) : Bool :=
  match decode lane with
  | none => false
  | some l => decide (shape l) && accepts l

def Certified (lane : Json) : Prop :=
  ∃ l, decode lane = some l ∧ Complete l ∧ shape l

theorem check_sound {lane : Json} (ok : check lane = true) : Certified lane := by
  unfold check at ok
  cases h : decode lane with
  | none => simp [h] at ok
  | some l =>
    simp [h] at ok
    exact ⟨l,h,accepts_sound ok.2,ok.1⟩


theorem freshTail {seen ids : List String} {x : String}
    (h : Fresh seen (x :: ids)) : x ∉ seen ∧ Fresh (x :: seen) ids := by
  refine ⟨fun mem => h.2 x mem (by simp), (List.nodup_cons.mp h.1).2, ?_⟩
  intro y hy mem
  rcases List.mem_cons.mp hy with eq|old
  · subst y
    exact (List.nodup_cons.mp h.1).1 mem
  · exact h.2 y old (List.mem_cons_of_mem _ mem)

/-- Converse for decoded complete traces. It excludes a vacuous implementation
    that simply fails every observation. -/
theorem realize {s n fs rs} (spec : Trace s n fs rs) {events commands : List String}
    (newE : Fresh events (rs.map Row.event)) (newC : Fresh commands (rs.map Row.command)) :
    ∃ d, replay s ⟨fs,n,events,commands⟩ rs = some d ∧ d.todo = [] := by
  induction spec generalizing events commands with
  | nil => exact ⟨_,rfl,rfl⟩
  | @cons n f r fs rs hit _ ih =>
    obtain ⟨e,es⟩ := freshTail newE
    obtain ⟨c,cs⟩ := freshTail newC
    obtain ⟨d,eq,empty⟩ := ih es cs
    refine ⟨d, ?_, empty⟩
    have v : r.version = n + 1 := hit.2.2.2.1
    simpa [replay,step,hit,e,c,v] using eq

theorem check_complete {lane : Json} (h : Certified lane) : check lane = true := by
  obtain ⟨l,raw,ok,shapeOk⟩ := h
  obtain ⟨d,run,empty⟩ := realize ok.path (events := []) (commands := [])
    ⟨ok.events,by simp⟩ ⟨ok.commands,by simp⟩
  simp [check,raw,shapeOk,accepts,run,empty,ok.eligible]

end Chain.Svc
