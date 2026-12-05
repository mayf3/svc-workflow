import Std

/-!
Formal composition proof reconciling shipped WPBC-T7 (`src/t7_oracle.rs`) with
proposed `SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1` CTR-ADH-007 six-way
pre-escalation classification (`formal/handoff/DecisionEligibility.lean`).

Run `lean -DwarningAsError=true formal/handoff/T7ClassificationComposition.lean` with Lean 4.19.

Key findings proved formally:
1. Legacy WPBC-T7 alone has TWO human-spam counterexamples:
   - `rounds >= kMax` on a `pureInternal` technical failure returns `Allow` and leaks into `HUMAN_REQUIRED`.
   - Oracle binary unavailable returns `Unavailable` (fail-open) and leaks into `HUMAN_REQUIRED`.
2. In the unified composed gate:
   - Retry exhaustion (`rounds >= kMax`) and oracle outage NEVER witness `PERSONAL_DECISION`
     and NEVER create a `HUMAN_REQUIRED` Event or Personal Assistant decision card.
   - All non-personal failures preserve `OWNER_PENDING` custody (`repair` / `reconcile` /
     `reuse` / `followThirdParty` / `retain`).
   - Conversely, a verified `PERSONAL_DECISION` with lawful Owner commit immediately opens
     `HUMAN_REQUIRED` and surfaces a Personal Assistant decision card without waiting for
     pointless `kMax` retries.
-/

namespace Proposed.T7ClassificationComposition

-- ─── Shipped WPBC-T7 Oracle Model (`src/t7_oracle.rs`) ────────────────────────

inductive NodeEffect where
  | pureInternal
  | irreversibleExternal
  deriving DecidableEq, Repr

inductive T7Verdict where
  | allow
  | locked
  | unavailable
  deriving DecidableEq, Repr

/-- Exact model of `src/t7_oracle.rs` (`check_escalate`). -/
def t7Oracle (effect : NodeEffect) (rounds kMax : Nat) (oracleAvailable : Bool) : T7Verdict :=
  if !oracleAvailable then
    .unavailable
  else if effect == .irreversibleExternal || rounds ≥ kMax then
    .allow
  else
    .locked

/-- Shipped handler rule: `Allow` and `Unavailable` (fail-open) proceed; only `Locked` returns 422. -/
def legacyT7AllowsEscalation (v : T7Verdict) : Bool :=
  v != .locked

-- ─── Proposed CTR-ADH-007 Six-Way Classification (aligned with DecisionEligibility.lean) ─

abbrev Person := Fin 2

inductive Prior where
  | notPresented | coverageUnknown | covers | verifiedGap
  deriving DecidableEq, Repr

inductive Reason where
  | newAuthorization | newChoice | recipientOnlyFact
  deriving DecidableEq, Repr

structure HumanEvidence where
  reason : Reason
  designatedHuman : Option Person
  questionOptionsAndConsequences : Bool
  deriving DecidableEq, Repr

structure ClassificationPacket where
  coordinatesMatch : Bool
  active : Bool
  basis : Bool
  disputedOrIncomplete : Bool
  prior : Prior
  authorizedRepair : Bool
  originalEffectUnknown : Bool
  externalWait : Bool
  human : Option HumanEvidence
  deriving DecidableEq, Repr

inductive OrdinaryLane where
  | reuse | repair | reconcile | followThirdParty
  deriving DecidableEq, Repr

inductive Disposition where
  | retain
  | ordinary (lane : OrdinaryLane)
  | ask (recipient : Person) (reason : Reason)
  deriving DecidableEq, Repr

def packetReady (p : ClassificationPacket) : Bool :=
  p.coordinatesMatch && p.active && p.basis && !p.disputedOrIncomplete && p.prior != .coverageUnknown

def ordinaryClaims (p : ClassificationPacket) : List OrdinaryLane :=
  (if p.prior == .covers then [.reuse] else []) ++
  (if p.authorizedRepair then [.repair] else []) ++
  (if p.originalEffectUnknown then [.reconcile] else []) ++
  (if p.externalWait then [.followThirdParty] else [])

def classifyPacket (p : ClassificationPacket) : Disposition :=
  if !packetReady p then .retain
  else
    match ordinaryClaims p with
    | [] =>
        match p.human with
        | some ⟨r, some who, true⟩ =>
            if p.prior == .verifiedGap then .ask who r else .retain
        | _ => .retain
    | [lane] => if p.human.isNone then .ordinary lane else .retain
    | _ => .retain

-- ─── Unified Composed Gate (Server-Authoritative CTR-ADH-007 + Broker Fast-Reject) ─

inductive RouteOutcome where
  | stayOwnerPending (custody : Disposition)
  | escalateToPersonalCard (recipient : Person) (reason : Reason)
  deriving DecidableEq, Repr

/--
Unified server-side gate for managed cohort:
- `t7Oracle` is NOT permitted to unlock `HUMAN_REQUIRED` on `rounds >= kMax` or `unavailable`.
- Only a verified `PERSONAL_DECISION` (`classifyPacket p = .ask who r`) plus lawful
  `ownerCommit = true` produces `escalateToPersonalCard`.
- Every non-`ask` disposition stays in `OWNER_PENDING` custody regardless of `rounds`, `kMax`,
  `effect`, or `oracleAvailable`.
-/
def composedEscalationRoute
    (_effect : NodeEffect) (_rounds _kMax : Nat) (_oracleAvailable : Bool)
    (p : ClassificationPacket) (ownerCommit : Bool) : RouteOutcome :=
  match classifyPacket p, ownerCommit with
  | .ask who r, true => .escalateToPersonalCard who r
  | d, _ => .stayOwnerPending d

/-- Broker pre-routing fast-reject for raw unclassified agent calls (never grants escalation). -/
def brokerPreRoutingFastReject (effect : NodeEffect) (rounds kMax : Nat)
    (hasVerifiedPersonalDecision : Bool) : Bool :=
  !hasVerifiedPersonalDecision && effect == .pureInternal && rounds < kMax

-- ─── Legacy Counterexamples ───────────────────────────────────────────────────

/-- Legacy T7 counterexample 1: retry exhaustion (`rounds >= kMax`) allows a pure-internal technical failure to spam human. -/
theorem legacy_t7_allows_technical_retry_exhaustion (kMax : Nat) :
    legacyT7AllowsEscalation (t7Oracle .pureInternal kMax kMax true) = true := by
  simp [t7Oracle, legacyT7AllowsEscalation]

/-- Legacy T7 counterexample 2: oracle outage fails open and allows an unverified technical failure to spam human. -/
theorem legacy_t7_fails_open_on_oracle_outage (rounds kMax : Nat) :
    legacyT7AllowsEscalation (t7Oracle .pureInternal rounds kMax false) = true := by
  simp [t7Oracle, legacyT7AllowsEscalation]

-- ─── Composed Safety & Liveness Theorems ──────────────────────────────────────

/-- Retry exhaustion (`rounds >= kMax`), even when legacy T7 returns `Allow`, NEVER creates a personal card without verified `PERSONAL_DECISION`. -/
theorem rounds_exhaustion_never_creates_personal_card
    (effect : NodeEffect) (rounds kMax : Nat) (avail ownerCommit : Bool)
    (p : ClassificationPacket)
    (hNoPersonal : ∀ who r, classifyPacket p ≠ .ask who r) :
    ∀ who r, composedEscalationRoute effect rounds kMax avail p ownerCommit ≠ .escalateToPersonalCard who r := by
  intro who r
  unfold composedEscalationRoute
  cases hc : classifyPacket p with
  | retain => cases ownerCommit <;> simp
  | ordinary lane => cases ownerCommit <;> simp
  | ask w reason => exact absurd hc (hNoPersonal w reason)

/-- Technical failure (`authorizedRepair = true`) stays in `OWNER_PENDING` custody even at `rounds >= kMax` or oracle outage. -/
theorem technical_failure_stays_owner_pending_despite_kmax_or_outage
    (effect : NodeEffect) (rounds kMax : Nat) (avail ownerCommit : Bool)
    (p : ClassificationPacket) (hTech : p.authorizedRepair = true) :
    ∃ d, composedEscalationRoute effect rounds kMax avail p ownerCommit = .stayOwnerPending d := by
  have hNotAsk : ∀ who r, classifyPacket p ≠ .ask who r := by
    intro who r hAsk
    unfold classifyPacket at hAsk
    cases hr : packetReady p with
    | false => simp [hr] at hAsk
    | true =>
        simp [hr] at hAsk
        cases hClaims : ordinaryClaims p with
        | nil =>
            simp [ordinaryClaims, hTech] at hClaims
        | cons x xs =>
            cases xs <;> cases hh : p.human <;> simp_all
  unfold composedEscalationRoute
  cases hc : classifyPacket p with
  | retain => exact ⟨.retain, by cases ownerCommit <;> rfl⟩
  | ordinary lane => exact ⟨.ordinary lane, by cases ownerCommit <;> rfl⟩
  | ask w reason => exact absurd hc (hNotAsk w reason)

/-- Oracle outage (`oracleAvailable = false`) fails closed for incomplete/disputed packets. -/
theorem oracle_outage_fails_closed_for_unverified_packets
    (effect : NodeEffect) (rounds kMax : Nat) (ownerCommit : Bool)
    (p : ClassificationPacket) (hNotReady : packetReady p = false) :
    composedEscalationRoute effect rounds kMax false p ownerCommit = .stayOwnerPending .retain := by
  simp [composedEscalationRoute, classifyPacket, hNotReady]

/-- Positive liveness: a verified `PERSONAL_DECISION` with Owner commit ALWAYS produces a Personal Assistant card even when `rounds < kMax`. -/
theorem verified_personal_decision_reaches_personal_card_immediately
    (effect : NodeEffect) (rounds kMax : Nat) (avail : Bool)
    (p : ClassificationPacket) (who : Person) (r : Reason)
    (hReady : packetReady p = true)
    (hNoOrd : ordinaryClaims p = [])
    (hGap : p.prior = .verifiedGap)
    (hHuman : p.human = some ⟨r, some who, true⟩) :
    composedEscalationRoute effect rounds kMax avail p true = .escalateToPersonalCard who r := by
  simp [composedEscalationRoute, classifyPacket, hReady, hNoOrd, hGap, hHuman]

/-- Broker pre-routing fast-reject never blocks a verified `PERSONAL_DECISION`. -/
theorem broker_fast_reject_never_blocks_verified_personal
    (effect : NodeEffect) (rounds kMax : Nat) :
    brokerPreRoutingFastReject effect rounds kMax true = false := by
  simp [brokerPreRoutingFastReject]

/-- Concrete witnesses contrasting legacy T7 failure vs composed gate soundness. -/
private def techRetryPacket : ClassificationPacket :=
  ⟨true, true, true, false, .notPresented, true, false, false, none⟩

private def personalChoicePacket : ClassificationPacket :=
  ⟨true, true, true, false, .verifiedGap, false, false, false, some ⟨.newChoice, some 1, true⟩⟩

theorem concrete_reconciliation_witnesses :
    legacyT7AllowsEscalation (t7Oracle .pureInternal 5 5 true) = true ∧
    composedEscalationRoute .pureInternal 5 5 true techRetryPacket true = .stayOwnerPending (.ordinary .repair) ∧
    composedEscalationRoute .pureInternal 1 5 true personalChoicePacket true = .escalateToPersonalCard 1 .newChoice ∧
    brokerPreRoutingFastReject .pureInternal 1 5 false = true ∧
    brokerPreRoutingFastReject .pureInternal 1 5 true = false := by
  decide

#print axioms legacy_t7_allows_technical_retry_exhaustion
#print axioms legacy_t7_fails_open_on_oracle_outage
#print axioms rounds_exhaustion_never_creates_personal_card
#print axioms technical_failure_stays_owner_pending_despite_kmax_or_outage
#print axioms oracle_outage_fails_closed_for_unverified_packets
#print axioms verified_personal_decision_reaches_personal_card_immediately
#print axioms broker_fast_reject_never_blocks_verified_personal
#print axioms concrete_reconciliation_witnesses

end Proposed.T7ClassificationComposition
