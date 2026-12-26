import Std

/-!
Offline model for CTR-HIA-001..005. Lean 4.19, no dependencies beyond Std.

All identifiers are abstract. Inputs denote verified public facts at a single
read cut, never assertions from a request. The model does not authenticate
tokens, inspect SQL, prove availability, or establish historical coverage.
The two readers are independent. Failures must not be decoded as empty cuts.
-/
namespace HumanInbox

structure Visit where
  domain : Nat
  workflow : Nat
  visit : Nat
  deriving DecidableEq

structure CaseRef where
  atVisit : Visit
  caseId : Nat
  deriving DecidableEq

structure Audience where
  domain : Nat
  person : Nat
  epoch : Nat
  deriving DecidableEq

/- The common binding checked at the actual managed Owner write. Each
   observation is optional so missing evidence cannot equal a valid seal. -/
structure Seal where
  origin : CaseRef
  command : Nat
  stateVersion : Nat
  classificationRevision : Nat
  draftDigest : Nat
  owner : Nat
  recipient : Audience
  deriving DecidableEq

structure Packet where
  personalDecision : Bool
  currentOwnerAndRecipient : Bool
  distinctOptionsConsequencesAndRefusal : Bool
  explicitQuestion : Bool
  acceptance : Option Seal
  attemptResult : Option Seal
  nonCoverage : Option Seal
  necessity : Option Seal

def publish (s : Seal) (p : Packet) : Bool :=
  p.personalDecision && p.currentOwnerAndRecipient &&
  p.distinctOptionsConsequencesAndRefusal && p.explicitQuestion &&
  decide (s.recipient.domain = s.origin.atVisit.domain) &&
  decide (p.acceptance = some s) && decide (p.attemptResult = some s) &&
  decide (p.nonCoverage = some s) && decide (p.necessity = some s)

theorem managed_write (s : Seal) (p : Packet) :
    publish s p = true ↔
      p.personalDecision ∧ p.currentOwnerAndRecipient ∧
      p.distinctOptionsConsequencesAndRefusal ∧ p.explicitQuestion ∧
      s.recipient.domain = s.origin.atVisit.domain ∧
      p.acceptance = some s ∧ p.attemptResult = some s ∧
      p.nonCoverage = some s ∧ p.necessity = some s := by
  simp [publish, and_assoc]

theorem reject_other_case (s t : Seal) (p : Packet) (h : s.origin ≠ t.origin) :
    publish s { p with necessity := some t } = false := by
  have ne : t ≠ s := fun e => h (congrArg Seal.origin e.symm)
  simp [publish, ne]

/- Timers cannot sign on behalf of an assignee or manufacture exhaustion.
   Existing case ids are never replaced. Missing owners preserve the key. -/
inductive Trigger where
  | deadline
  | assignee (actualCommand : Bool)
  | scheduler (directScoped : Bool) (actualExhaustion : Bool)
  | returned (authorizedLimit : Bool)
  deriving DecidableEq

def mayOpen : Trigger → Bool
  | .deadline => false
  | .assignee actual => actual
  | .scheduler direct exhausted => direct && exhausted
  | .returned committed => committed

inductive Custody where
  | gap (key : Visit) (timerGeneration : Nat)
  | pending (key : CaseRef) (owner : Option Nat)
  deriving DecidableEq

def handle (v : Visit) (generation : Nat) (current : Option Nat) (fresh : Nat)
    (owner : Option Nat) (t : Trigger) : Custody :=
  match current with
  | some c => .pending ⟨v,c⟩ owner
  | none => if mayOpen t && owner.isSome then .pending ⟨v,fresh⟩ owner
            else .gap v generation

theorem clock_cannot_impersonate (v : Visit) (g fresh : Nat) (o : Option Nat) :
    handle v g none fresh o .deadline = .gap v g := by simp [handle, mayOpen]

theorem no_owner_no_birth (v : Visit) (g fresh : Nat) (t : Trigger) :
    handle v g none fresh none t = .gap v g := by simp [handle]

theorem recovery (v : Visit) (g c o : Nat) (t : Trigger) (ok : mayOpen t) :
    handle v g none c (some o) t = .pending ⟨v,c⟩ (some o) := by simp [handle, ok]

theorem no_parallel_case (v : Visit) (g c fresh : Nat) (o : Option Nat) (t : Trigger) :
    handle v g (some c) fresh o t = .pending ⟨v,c⟩ o := rfl

def ownerView (actor : Nat) : Custody → Option CaseRef
  | .pending r (some owner) => if actor = owner then some r else none
  | _ => none

theorem owner_reappears (v : Visit) (g c fresh owner : Nat) (t : Trigger) :
    ownerView owner (handle v g (some c) fresh (some owner) t) = some ⟨v,c⟩ := by
  simp [ownerView, handle]

theorem old_owner_loses_access (r : CaseRef) (prior newOwner : Nat) (h : prior ≠ newOwner) :
    ownerView prior (.pending r (some newOwner)) = none := by simp [ownerView, h]

/- Every rejected managed write retains the original case. Publishing a
   question adds an obligation but does not resolve or transfer the case. -/
def escalate (s : Seal) (p : Packet) (eventId : Nat) : Custody × Option Nat :=
  (.pending s.origin (some s.owner), if publish s p then some eventId else none)

theorem rejected_stays_actionable (s : Seal) (p : Packet) (eventId : Nat)
    (denied : publish s p = false) :
    ownerView s.owner (escalate s p eventId).1 = some s.origin ∧
    (escalate s p eventId).2 = none := by simp [escalate, denied, ownerView]

inductive Clock where
  | step (v : Visit)
  | assistance (r : CaseRef) (currentGeneration due firedOrExhausted : Bool)
  deriving DecidableEq

def overdue (r : CaseRef) : Clock → Bool
  | .step _ => false
  | .assistance key generation due fired => decide (key = r) && generation && due && fired

theorem no_clock_reuse (v : Visit) (a b : Nat) (h : a ≠ b) (g due fired : Bool) :
    overdue ⟨v,b⟩ (.assistance ⟨v,a⟩ g due fired) = false := by simp [overdue, h]

inductive Fault where
  | auth | identity | delivery | scheduler | storage | network | workflow
  deriving DecidableEq

inductive Reader where
  | human (who : Audience)
  | agent (principal : Nat)
  deriving DecidableEq

/- There can be independent creator and case obligations on one visit.
   Each proposal has its own source. originVerified includes current visit,
   immutable definition, lawful command/receipt and same-visit event.
   A known question, including an answered one, prohibits a fallback hint. -/
inductive Source where
  | question (r : CaseRef) (aud : Audience) (event revision : Nat)
      (ownerPublication activeRevision unanswered : Bool)
  | creator (v : Visit) (creator assignee : Nat) (publishedGate : Bool)
  | signoff (r : CaseRef) (aud : Audience) (publishedDuty hasQuestion : Bool)
  | emergency (r : CaseRef) (aud : Audience) (fault : Fault)
      (publishedRule ownerPending hasQuestion : Bool) (clock : Clock)
  deriving DecidableEq

structure Candidate where
  source : Source
  originVerified : Bool
  deriving DecidableEq

def addressed (reader : Reader) (r : CaseRef) (a : Audience) : Bool :=
  decide (reader = .human a) && decide (r.atVisit.domain = a.domain)

def eligible (reader : Reader) (c : Candidate) : Bool :=
  c.originVerified &&
  match c.source with
  | .question r a _ _ legal live openSlot => addressed reader r a && legal && live && openSlot
  | .creator _ maker assignee published =>
      published && decide (reader = .agent maker) && decide (maker = assignee)
  | .signoff r a required q => addressed reader r a && required && !q
  | .emergency r a _ rule pending q t =>
      addressed reader r a && rule && pending && !q && overdue r t

/- Independent relational statement of the four obligations. -/
def due (reader : Reader) (c : Candidate) : Prop :=
  c.originVerified ∧
  match c.source with
  | .question r a _ _ legal live openSlot =>
      reader = .human a ∧ r.atVisit.domain = a.domain ∧ legal ∧ live ∧ openSlot
  | .creator _ who assignee published =>
      published ∧ reader = .agent who ∧ who = assignee
  | .signoff r a required q =>
      reader = .human a ∧ r.atVisit.domain = a.domain ∧ required ∧ q = false
  | .emergency r a _ rule pending q t =>
      reader = .human a ∧ r.atVisit.domain = a.domain ∧ rule ∧ pending ∧ q = false ∧
      t = .assistance r true true true

theorem exact_admission (reader : Reader) (c : Candidate) : eligible reader c = true ↔ due reader c := by
  rcases c with ⟨s,verified⟩
  cases s with
  | emergency r a f rule pending hasQ clock =>
    cases clock <;> simp [eligible, addressed, due, overdue, and_assoc]
  | _ => simp [eligible, addressed, due, and_assoc]

theorem same_domain_other_person (r : CaseRef) (a b : Audience) (h : a.person ≠ b.person) :
    addressed (.human b) r a = false := by
  have ne : b ≠ a := fun eq => h (congrArg Audience.person eq.symm)
  simp [addressed, ne]

theorem regrant_does_not_restore (r : CaseRef) (a : Audience) (e : Nat) (h : e ≠ a.epoch) :
    addressed (.human { a with epoch := e }) r a = false := by
  cases a
  simp_all [addressed]

theorem no_question_fallback (reader : Reader) (r : CaseRef) (a : Audience) (f : Fault)
    (clock : Clock) :
    eligible reader ⟨.signoff r a true true,true⟩ = false ∧
    eligible reader ⟨.emergency r a f true true true clock,true⟩ = false := by
  simp [eligible]

theorem step_never_admits (reader : Reader) (r : CaseRef) (a : Audience) (f : Fault) :
    eligible reader ⟨.emergency r a f true true false (.step r.atVisit),true⟩ = false := by
  simp [eligible, overdue]

/- An old, lawful question is governed by its published options. The
   independent new-publication criterion is not re-applied to history. -/
inductive Answer where
  | choose (id : Nat)
  | decline
  deriving DecidableEq

def answerAllowed (reader : Reader) (c : Candidate) (options : List Answer) (a : Answer) : Bool :=
  match c.source with
  | .question _ _ _ _ _ _ _ => eligible reader c && decide (a ∈ options)
  | _ => false

theorem prior_single_choice (r : CaseRef) (a : Audience) (event revision id : Nat)
    (inScope : r.atVisit.domain = a.domain) :
    let q : Candidate := ⟨.question r a event revision true true true,true⟩
    eligible (.human a) q = true ∧
    answerAllowed (.human a) q [.choose id] (.choose id) = true ∧
    answerAllowed (.human a) q [.choose id] .decline = false := by
  simp [answerAllowed, eligible, addressed, inScope]

theorem hint_cannot_answer (reader : Reader) (r : CaseRef) (a : Audience) (f : Fault)
    (t : Clock) (options : List Answer) (answer : Answer) :
    answerAllowed reader ⟨.signoff r a true false,true⟩ options answer = false ∧
    answerAllowed reader ⟨.emergency r a f true true false t,true⟩ options answer = false := by
  simp [answerAllowed]

theorem no_stale_question (reader : Reader) (r : CaseRef) (a : Audience)
    (event revision : Nat) (options : List Answer) (answer : Answer) :
    answerAllowed reader ⟨.question r a event revision true false true,true⟩ options answer = false ∧
    answerAllowed reader ⟨.question r a event revision true true false,true⟩ options answer = false ∧
    answerAllowed reader ⟨.question r a event revision false true true,true⟩ options answer = false := by
  simp [answerAllowed, eligible]

inductive Key where
  | question (eventId : Nat)
  | creator (visitId : Nat)
  | signoff (caseId : Nat)
  | emergency (caseId : Nat)
  deriving DecidableEq

def key (c : Candidate) : Key :=
  match c.source with
  | .question _ _ event _ _ _ _ => .question event
  | .creator v _ _ _ => .creator v.visit
  | .signoff r _ _ _ => .signoff r.caseId
  | .emergency r _ _ _ _ _ _ => .emergency r.caseId

def visible (reader : Reader) (facts : List Candidate) := facts.filter (eligible reader)

theorem original_and_gate_survive (r : CaseRef) (a : Audience) (maker event revision : Nat)
    (inScope : r.atVisit.domain = a.domain) :
    let q : Candidate := ⟨.question r a event revision true true true,true⟩
    let gate : Candidate := ⟨.creator r.atVisit maker maker true,true⟩
    visible (.human a) [gate,q] = [q] ∧ visible (.agent maker) [gate,q] = [gate] := by
  simp [visible, eligible, addressed, inScope]

theorem no_loss_no_spurious (reader : Reader) (facts : List Candidate) (k : Key) :
    k ∈ (visible reader facts).map key ↔
      ∃ c ∈ facts, due reader c ∧ key c = k := by
  simp [visible, List.mem_map, exact_admission, and_assoc]

/- Folding is a presentation partition only. Every group retains its rows. -/
inductive Group where
  | single (k : Key)
  | alert (domain : Nat) (fault : Fault)
  deriving DecidableEq

def group (c : Candidate) : Group :=
  match c.source with
  | .emergency r _ f _ _ _ _ => .alert r.atVisit.domain f
  | _ => .single (key c)

def members (rows : List Candidate) (g : Group) :=
  rows.filter (fun c => decide (group c = g))

theorem exact_group (rows : List Candidate) (c : Candidate) (g : Group) :
    c ∈ members rows g ↔ c ∈ rows ∧ group c = g := by simp [members]

theorem unique_group (rows : List Candidate) (c : Candidate) (h : c ∈ rows) :
    c ∈ members rows (group c) ∧ ∀ g, c ∈ members rows g → g = group c := by
  simp [exact_group, h]

theorem alerts_keep_both (r s : CaseRef) (a : Audience) (f : Fault)
    (h : r.caseId ≠ s.caseId) (hd : r.atVisit.domain = s.atVisit.domain) :
    let x : Candidate := ⟨.emergency r a f true true false (.assistance r true true true),true⟩
    let y : Candidate := ⟨.emergency s a f true true false (.assistance s true true true),true⟩
    members [x,y] (group x) = [x,y] ∧ key x ≠ key y := by
  simp [members, group, hd, key, h]


/- Ordered authoritative rows and complete projected content are abstracted
   by (key, content); the latter represents canonical bytes, not a count.
   Token equality models a collision-free fingerprint for this read round.
   No claim about any concrete framing or digest is made. -/
structure Row where
  item : Key
  content : List UInt8
  deriving DecidableEq

structure Cut where
  reader : Reader
  domains : List Nat
  authorityEpoch : Nat
  rows : List Row
  deriving DecidableEq

def page (now : Cut) (authorized complete : Bool) (prior : Option Cut)
    (offset limit : Nat) : Option (Nat × List Row × Option Nat) :=
  if authorized && complete &&
      decide ((now.rows.map Row.item).Nodup) &&
      decide (offset ≤ now.rows.length) &&
      decide (0 < limit ∧ limit ≤ 200) &&
      decide (prior = some now ∨ (offset = 0 ∧ prior = none)) then
    some (now.rows.length, (now.rows.drop offset).take limit,
      if offset + limit < now.rows.length then some (offset + limit) else none)
  else none

theorem incomplete_never_zero (now : Cut) (prior : Option Cut) (offset limit : Nat) :
    page now true false prior offset limit = none ∧
    page now false true prior offset limit = none := by simp [page]

theorem repeated_key_fails (now : Cut) (prior : Option Cut) (offset limit : Nat)
    (h : ¬(now.rows.map Row.item).Nodup) :
    page now true true prior offset limit = none := by simp [page, h]

theorem later_requires_cut (now : Cut) (offset limit : Nat) (h : 0 < offset) :
    page now true true none offset limit = none := by simp [page, Nat.ne_of_gt h]

theorem no_mixed_cut (prior now : Cut) (offset limit : Nat) (h : prior ≠ now) :
    page now true true (some prior) offset limit = none := by simp [page, h]

theorem equal_count_is_not_a_generation (prior : Cut) (later : List Row)
    (_sameSize : later.length = prior.rows.length) (change : later ≠ prior.rows)
    (offset limit : Nat) :
    page { prior with rows := later } true true (some prior) offset limit = none := by
  apply no_mixed_cut
  exact fun h => change (congrArg Cut.rows h.symm)

theorem complete_cut (now : Cut) (offset limit : Nat) (o : offset ≤ now.rows.length)
    (l : 0 < limit ∧ limit ≤ 200) (unique : (now.rows.map Row.item).Nodup) :
    page now true true (some now) offset limit =
      some (now.rows.length, (now.rows.drop offset).take limit,
        if offset + limit < now.rows.length then some (offset + limit) else none) := by
  simp [page, o, l, unique]

theorem exact_partition (rows : List Row) (offset limit : Nat) :
    (rows.drop offset).take limit ++ rows.drop (offset + limit) = rows.drop offset := by
  rw [← List.drop_drop, List.take_append_drop]

/- A finite round starts at zero. At each step consume the indicated slice;
   appending the untouched suffix gives exactly the original rows. -/
def readRound (rows : List Row) (limit offset fuel : Nat) : List Row :=
  match fuel with
  | 0 => []
  | n + 1 =>
    let front := (rows.drop offset).take limit
    if offset + limit < rows.length then
      front ++ readRound rows limit (offset + limit) n
    else front

theorem all_pages (rows : List Row) (limit offset fuel : Nat) (pos : 0 < limit)
    (bound : rows.length ≤ offset + fuel) :
    readRound rows limit offset fuel = rows.drop offset := by
  induction fuel generalizing offset with
  | zero => simp [readRound, List.drop_eq_nil_of_le (show rows.length ≤ offset by omega)]
  | succ n ih =>
    simp only [readRound]
    split
    · rw [ih (offset + limit) (by omega), exact_partition]
    · have empty : rows.drop (offset + limit) = [] := List.drop_eq_nil_of_le (by omega)
      simpa [empty] using exact_partition rows offset limit

theorem round_covers_every_row (rows : List Row) (limit : Nat) (pos : 0 < limit) :
    readRound rows limit 0 rows.length = rows := by
  simpa using all_pages rows limit 0 rows.length pos (by omega)

#print axioms managed_write
#print axioms rejected_stays_actionable
#print axioms no_clock_reuse
#print axioms exact_admission
#print axioms no_loss_no_spurious
#print axioms prior_single_choice
#print axioms original_and_gate_survive
#print axioms unique_group
#print axioms no_mixed_cut
#print axioms round_covers_every_row

/- CTR-HIA-002 historical read compatibility. A previous writer emitted
   summary = message beside the canonical body. The read adapter runs only
   after audience selection. It cannot authorize a command. The receipt
   witness represents an exact timer/case/command/event join, not a flag.
   The supporting value represents the complete retained supporting JSON. -/
namespace History

inductive Slot where
  | request | escalation
  deriving DecidableEq

structure Body where
  text : String
  support : Nat
  deriving DecidableEq

structure Witness where
  reference : CaseRef
  slot : Slot
  timer : Nat
  generation : Nat
  deriving DecidableEq

structure Stored where
  body : Body
  extraSummary : Option String
  verifiedOrigin : Option Witness
  deriving DecidableEq

def readOnly (expected : Witness) (stored : Stored) : Option Body :=
  match stored.extraSummary with
  | none => some stored.body
  | some copy =>
    if stored.verifiedOrigin = some expected ∧ copy = stored.body.text then some stored.body
    else none

theorem read_conditions (expected : Witness) (stored : Stored) :
    readOnly expected stored = some stored.body ↔
      stored.extraSummary = none ∨
      (stored.verifiedOrigin = some expected ∧ stored.extraSummary = some stored.body.text) := by
  cases h : stored.extraSummary <;> simp [readOnly, h]

theorem misbound_legacy_refused (expected actual : Witness) (b : Body)
    (unrelated : actual ≠ expected) :
    readOnly expected ⟨b,some b.text,some actual⟩ = none := by
  simp [readOnly, unrelated]

def legacy (w : Witness) (b : Body) : Stored := ⟨b,some b.text,some w⟩

def ownerRecord (actor : Nat) (owner : Option Nat) (w : Witness) (s : Stored) :
    Option (CaseRef × Body) := do
  let r ← ownerView actor (.pending w.reference owner)
  let b ← readOnly w s
  return (r,b)

theorem responsible_reader_unchanged (actor : Nat) (owner : Option Nat) (w : Witness) (b : Body) :
    ownerRecord actor owner w (legacy w b) = some (w.reference,b) ↔ owner = some actor := by
  cases owner with
  | none => simp [ownerRecord, ownerView]
  | some o =>
    by_cases h : actor = o
    · subst o
      simp [ownerRecord, ownerView, readOnly, legacy]
    · simp [ownerRecord, ownerView, h, Ne.symm h]

/- Both genuine current bodies and attested legacy bodies can occupy either
   slot. A single legacy row must not poison a mixed Owner page. -/
def encode (w : Witness) (b : Body) (old : Bool) : Stored :=
  if old then legacy w b else ⟨b,none,none⟩

theorem mixed_page_exact (rows : List (Witness × Body × Bool)) (owner : Nat) :
    rows.map (fun (w,b,old) => ownerRecord owner (some owner) w (encode w b old)) =
      rows.map (fun (w,b,_) => some (w.reference,b)) := by
  apply List.map_congr_left
  rintro ⟨w,b,old⟩ _
  cases old <;> simp [ownerRecord, ownerView, readOnly, encode, legacy]

theorem still_no_question (w : Witness) (b : Body) (a : Audience) (event rev : Nat) :
    readOnly w (legacy w b) = some b ∧
    eligible (.human a) ⟨.question w.reference a event rev false true true,true⟩ = false := by
  simp [readOnly, legacy, eligible]

#print axioms read_conditions
#print axioms responsible_reader_unchanged
#print axioms mixed_page_exact
#print axioms still_no_question
end History
end HumanInbox
