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

/-- Labels of the reference trace, independent of the database identifiers. -/
inductive Action where
  | create | request | escalate | resolve | submit
  deriving DecidableEq

def kinds : Action → String × String
  | .create   => ("INSTANCE_CREATED", "CREATE_WORKFLOW_INSTANCE")
  | .request  => ("ASSISTANCE_REQUESTED", "REQUEST_WORKFLOW_ASSISTANCE")
  | .escalate => ("ASSISTANCE_ESCALATED_TO_HUMAN", "ESCALATE_WORKFLOW_ASSISTANCE_TO_HUMAN")
  | .resolve  => ("ASSISTANCE_RESOLVED", "RESOLVE_WORKFLOW_ASSISTANCE")
  | .submit   => ("WORKFLOW_TRANSITION_COMMITTED", "EXECUTE_WORKFLOW_TRANSITION")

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
  let submit := fun (a : Submission) (target actor : String) =>
    Frame.mk .submit actor (some a.visit) target (some a.id) none none
  [ ⟨.create, l.creator, none, s.visit, none, none, none⟩,
    ⟨.request, owner, some s.visit, s.visit, none, some l.requestEvent, some l.requestCommand⟩,
    ⟨.escalate, owner, some s.visit, s.visit, none, some s.question, none⟩,
    ⟨.resolve, r.owner, some s.visit, s.visit, none, some r.event, some r.command⟩,
    submit l.outline l.candidate.visit owner,
    submit l.candidate l.approval.visit owner,
    submit l.approval l.delivery.visit l.creator,
    submit l.delivery l.finalVisit owner ]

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
  Anchored f.event r.event ∧ Anchored f.command r.command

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
  obtain ⟨_,_,_,v,seq,_,_,_,_,actor,principal,_,_,_,event,command⟩ := matchAt
  obtain ⟨_,_,_,_,_,_,join,atFour,_⟩ := ok.eligible
  simp [Anchored] at event command
  have actorEq : r.actor = l.evidence.database.owner := actor
  exact ⟨event.symm.trans (congrArg Resolution.event join.symm),
    command.symm.trans (congrArg Resolution.command join.symm),
    (principal.trans actorEq).trans (congrArg Resolution.owner join.symm),
    (seq.trans v).trans atFour.symm⟩
