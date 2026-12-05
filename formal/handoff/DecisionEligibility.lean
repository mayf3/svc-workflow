import Std

/-!
Investigation of proposed CTR-ADH-001..004. No Product Authority or production
conformance claim. Run `lean -DwarningAsError=true formal/handoff/DecisionEligibility.lean`
with Lean 4.19. Evidence is classified BEFORE any new HUMAN_REQUIRED Event,
HUMAN_GATE notification or Personal card. The input identifies the original
obligation and its current revision. A question keyed by an escalation Event
can only exist after a legal source commit. Already committed escalations keep
their pre-existing duties, notifications and deadlines outside this model.

Two abstract scopes, revisions and people suffice to expose mismatches. Evidence
fields denote independently verified facts, including authorization to read
those facts. They do not model credentials, signatures, or how a source proves
freshness. One packet refers to one unresolved blocker; unrelated simultaneous
work needs separate evidence. Ambiguous or incomplete packets retain the source
Owner's investigation duty. No classification can resolve or close a Case.
-/
namespace Proposed.DecisionEligibility

abbrev Person := Fin 2
structure Coordinates where
  scope : Fin 2
  revision : Fin 2
  deriving DecidableEq

inductive Prior where
  | notPresented | coverageUnknown | covers | verifiedGap
  deriving DecidableEq
inductive Reason where
  | newAuthorization | newChoice | recipientOnlyFact
  deriving DecidableEq
structure HumanEvidence where
  reason : Reason
  designatedHuman : Option Person    -- verified source designation for this obligation
  questionOptionsAndConsequences : Bool
  deriving DecidableEq
structure Evidence where
  coordinates : Coordinates
  active : Bool                     -- original obligation, Case and Visit still active
  basis : Bool                      -- readable original acceptance, attempts/results, owner and next step
  disputedOrIncomplete : Bool       -- any contradictions or outstanding necessary facts
  prior : Prior                     -- `covers` includes subject, scope, expiry and non-revocation
  authorizedRepair : Bool           -- original technical condition, actionable repair and owner
  originalEffectUnknown : Bool      -- original effect key, authoritative readback and uncertainty
  externalWait : Bool               -- verified dependency, follow-up owner and release condition
  human : Option HumanEvidence

inductive Ordinary where
  | reuse | repair | reconcile | followThirdParty
  deriving DecidableEq
inductive Disposition where
  | retain | ordinary (duty : Ordinary) | ask (recipient : Person) (reason : Reason)
  deriving DecidableEq

def ready (current : Coordinates) (e : Evidence) : Bool :=
  e.coordinates == current && e.active && e.basis && !e.disputedOrIncomplete && e.prior != .coverageUnknown

def ordinaryClaims (e : Evidence) : List Ordinary :=
  (if e.prior == .covers then [.reuse] else []) ++
  (if e.authorizedRepair then [.repair] else []) ++
  (if e.originalEffectUnknown then [.reconcile] else []) ++
  (if e.externalWait then [.followThirdParty] else [])

def fromHumanEvidence (e : Evidence) : Disposition :=
  match e.human with
  | some ⟨reason, some who, true⟩ => if e.prior = .verifiedGap then .ask who reason else .retain
  | _ => .retain

def classify (current : Coordinates) (e : Evidence) : Disposition :=
  if !ready current e then .retain else
  match ordinaryClaims e with
  | [] => fromHumanEvidence e
  | [duty] => if e.human.isNone then .ordinary duty else .retain
  | _ => .retain

theorem insufficient_or_disputed_retains (c : Coordinates) (e : Evidence)
    (h : ready c e = false) : classify c e = .retain := by simp [classify, h]

theorem sole_ordinary_stays_with_original_role (c : Coordinates) (e : Evidence) (d : Ordinary)
    (r : ready c e = true) (one : ordinaryClaims e = [d]) (noHuman : e.human = none) :
    classify c e = .ordinary d := by simp [classify, r, one, noHuman]

theorem competing_claims_retain (c : Coordinates) (e : Evidence) (d : Ordinary)
    (one : ordinaryClaims e = [d]) (h : e.human.isSome = true) : classify c e = .retain := by
  cases he : e.human <;> cases hr : ready c e <;> simp_all [classify]

theorem multiple_ordinary_claims_retain (c : Coordinates) (e : Evidence) (d f : Ordinary)
    (rest : List Ordinary) (claims : ordinaryClaims e = d :: f :: rest) : classify c e = .retain := by
  cases hr : ready c e <;> simp [classify, hr, claims]

theorem ask_requires_verified_new_reason (c : Coordinates) (e : Evidence) (p : Person) (r : Reason)
    (ask : classify c e = .ask p r) : ready c e = true ∧ ordinaryClaims e = [] ∧
    e.prior = .verifiedGap ∧ e.human = some ⟨r, some p, true⟩ := by
  cases hr : ready c e <;> simp [classify, hr] at ask
  cases hs : ordinaryClaims e with
  | cons d rest => cases rest <;> cases he : e.human <;> simp_all
  | nil =>
    simp [hs, fromHumanEvidence] at ask
    cases hh : e.human with
    | none => simp [hh] at ask
    | some h =>
      obtain ⟨why, who, options⟩ := h
      cases who <;> cases options <;> simp_all
      split at ask <;> simp_all

theorem ordinary_evidence_excludes_personal (c : Coordinates) (e : Evidence) (p : Person) (r : Reason)
    (ordinary : e.prior = .covers ∨ e.authorizedRepair = true ∨ e.originalEffectUnknown = true ∨ e.externalWait = true) :
    classify c e ≠ .ask p r := by
  intro ask
  obtain ⟨_, noOthers, gap, _⟩ := ask_requires_verified_new_reason c e p r ask
  rcases ordinary with cover | repair | unknown | external
  · simp_all
  · simp [ordinaryClaims, repair] at noOthers
  · simp [ordinaryClaims, unknown] at noOthers
  · simp [ordinaryClaims, external] at noOthers

theorem scoped_positive (c : Coordinates) (e : Evidence) (p : Person) (r : Reason)
    (hr : ready c e = true) (noOther : ordinaryClaims e = []) (gap : e.prior = .verifiedGap)
    (who : e.human = some ⟨r, some p, true⟩) : classify c e = .ask p r := by
  simp [classify, hr, noOther, fromHumanEvidence, gap, who]

theorem stale_or_foreign_evidence (c : Coordinates) (e : Evidence) (other : e.coordinates ≠ c) :
    classify c e = .retain := by simp [classify, ready, other]

/-- Each `some` denotes one new escalation and its existing notification duty,
conditioned on the Owner's lawful explicit source commit for these coordinates. -/
def newEscalation : Disposition → Bool → Option (Person × Reason)
  | .ask p r, true => some (p,r)
  | _, _ => none

def cardFor (event : Option (Person × Reason)) (authenticated : Option Person) (freshVisible : Bool) : Bool :=
  match event with
  | some (p,_) => freshVisible && authenticated == some p
  | none => false

theorem ordinary_or_unclassified_creates_no_escalation (d : Ordinary) (commit : Bool) :
    newEscalation (.ordinary d) commit = none ∧ newEscalation .retain commit = none := by cases commit <;> simp [newEscalation]

theorem card_requires_exact_person_and_source_commit (c : Coordinates) (e : Evidence)
    (p : Person) (commit visible : Bool)
    (shown : cardFor (newEscalation (classify c e) commit) (some p) visible = true) :
    commit = true ∧ visible = true ∧ ∃ r, classify c e = .ask p r ∧
    e.prior = .verifiedGap ∧ e.human = some ⟨r, some p, true⟩ := by
  cases hc : classify c e with
  | retain => cases commit <;> simp_all [newEscalation, cardFor]
  | ordinary d => cases commit <;> simp_all [newEscalation, cardFor]
  | ask who r =>
    cases commit <;> simp_all [cardFor, newEscalation]
    obtain ⟨_,_,gap,human⟩ := ask_requires_verified_new_reason c e who r hc
    exact ⟨gap, by simpa [shown.2] using human⟩

/-- Reachable cases against concrete inputs guard against a policy that always retains. -/
private def current : Coordinates := ⟨0,1⟩
private def ordinaryBasis : Evidence := ⟨current, true, true, false, .notPresented, false, false, false, none⟩
private def needsChoice : Evidence :=
  {ordinaryBasis with prior := .verifiedGap, human := some ⟨.newChoice, some 1, true⟩}

theorem ordinary_lanes_are_reachable :
    classify current {ordinaryBasis with prior := .covers} = .ordinary .reuse ∧
    classify current {ordinaryBasis with authorizedRepair := true} = .ordinary .repair ∧
    classify current {ordinaryBasis with originalEffectUnknown := true} = .ordinary .reconcile ∧
    classify current {ordinaryBasis with externalWait := true} = .ordinary .followThirdParty := by decide

theorem personal_card_and_near_misses :
    let project := fun (e : Evidence) (viewer : Person) =>
      cardFor (newEscalation (classify current e) true) (some viewer) true
    project needsChoice 1 = true ∧ project needsChoice 0 = false ∧
    project {needsChoice with coordinates := ⟨0,0⟩} 1 = false ∧
    project {needsChoice with authorizedRepair := true} 1 = false ∧
    project {needsChoice with prior := .coverageUnknown} 1 = false := by decide

/- One trusted source serializes a single (Q, revision) slot. Both channels
have already verified the human and semantic digest. Different request IDs
are in scope here; authenticating exact replay of a reused request ID and
atomicity across actual services require separate implementation evidence. -/
inductive Channel where | web | message deriving DecidableEq
inductive Choice where | choose | decline deriving DecidableEq
structure Answer where
  channel : Channel
  choice : Choice
  deriving DecidableEq
inductive Result where | recorded | sameDecision | conflict deriving DecidableEq

def receive (slot : Option Answer) (answer : Answer) : Option Answer × Result :=
  match slot with
  | none => (some answer, .recorded)
  | some old => (slot, if old.choice = answer.choice then .sameDecision else .conflict)

theorem same_decision_reuses_first_receipt (first other : Answer) (same : first.choice = other.choice) :
    receive (receive none first).1 other = (some first, .sameDecision) := by simp [receive, same]

theorem opposite_channels_cannot_overwrite (first other : Answer) (opposed : first.choice ≠ other.choice) :
    receive (receive none first).1 other = (some first, .conflict) ∧
    receive (receive none other).1 first = (some other, .conflict) := by simp [receive, opposed, Ne.symm opposed]

end Proposed.DecisionEligibility
