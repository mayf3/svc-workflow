import Std

/-!
Formal model of the 6-role cross-repo authority and revocation-epoch matrix for
`SVC_WORKFLOW_ASSISTANCE_DECISION_HANDOFF_V1` (CTR-ADH-002, CTR-ADH-003, CTR-ADH-005).

Run `lean -DwarningAsError=true formal/handoff/DecisionAuthority.lean` with Lean 4.19.

Models explicit roles (`human`, `personalObo`, `verifier`, `domainOwner`,
`managedReviewEffect`, `globalCoordinator`), principal enablement, revocation epochs,
and signed verifier proofs bound to `(qId, rev, human, answerDigest)`.
-/

namespace Proposed.DecisionAuthority

abbrev PrincipalId := Nat
abbrev Epoch := Nat

inductive Role where
  | human
  | personalObo
  | verifier
  | domainOwner
  | managedReviewEffect
  | globalCoordinator
  deriving DecidableEq, Repr

inductive Audience where
  | svcWorkflow
  | otherService
  deriving DecidableEq, Repr

structure PrincipalRecord where
  role : Role
  enabled : Bool
  currentEpoch : Epoch
  deriving DecidableEq, Repr

structure Designation where
  human : PrincipalId
  designationEpoch : Epoch
  active : Bool
  deriving DecidableEq, Repr

structure DirectoryState where
  principals : PrincipalId → PrincipalRecord
  domainOwner : PrincipalId
  designation : Option Designation
  managedCase : Bool
  startedReviewEffectValid : Bool

structure VerifierProof where
  qId : Nat
  rev : Nat
  human : PrincipalId
  answerDigest : Nat
  proofEpoch : Epoch
  designationEpoch : Epoch
  trustedIssuer : Bool
  deriving DecidableEq, Repr

structure AuthToken where
  actor : PrincipalId
  onBehalfOf : Option PrincipalId
  tokenEpoch : Epoch
  designationEpoch : Epoch
  audience : Audience
  verifierProof : Option VerifierProof
  deriving DecidableEq, Repr

/-- Extract the canonical human subject authenticated by a direct human or Personal OBO token. -/
def authenticatedHuman (dir : DirectoryState) (tok : AuthToken) : Option PrincipalId :=
  if tok.audience != .svcWorkflow then none
  else
    let actRec := dir.principals tok.actor
    if !actRec.enabled then none
    else
      match actRec.role, tok.onBehalfOf with
      | .human, none =>
          if tok.tokenEpoch == actRec.currentEpoch then some tok.actor else none
      | .personalObo, some h =>
          let hRec := dir.principals h
          if hRec.role == .human && hRec.enabled && tok.tokenEpoch == hRec.currentEpoch then
            some h
          else
            none
      | _, _ => none

/-- Guard for `GET /decision-questions` and `GET <Q>` (CTR-ADH-002). -/
def canReadPersonalQuestion (dir : DirectoryState) (tok : AuthToken) : Bool :=
  match authenticatedHuman dir tok, dir.designation with
  | some h, some d =>
      d.active && d.human == h && tok.designationEpoch == d.designationEpoch
  | _, _ => false

/-- Guard for `POST <Q>/answers` (CTR-ADH-003): requires canonical human + matching trusted verifier proof. -/
def canSubmitVerifiedAnswer (dir : DirectoryState) (tok : AuthToken)
    (qId rev digest : Nat) : Bool :=
  match authenticatedHuman dir tok, dir.designation, tok.verifierProof with
  | some h, some d, some vp =>
      let hRec := dir.principals h
      d.active &&
      d.human == h &&
      tok.designationEpoch == d.designationEpoch &&
      vp.trustedIssuer &&
      vp.qId == qId &&
      vp.rev == rev &&
      vp.human == h &&
      vp.answerDigest == digest &&
      vp.proofEpoch == hRec.currentEpoch &&
      vp.designationEpoch == d.designationEpoch
  | _, _, _ => false

/-- Guard for lawful Case resolution (CTR-ADH-005): strictly current Domain Owner, plus managed REVIEW effect if managed. -/
def canLawfulResolve (dir : DirectoryState) (tok : AuthToken) (viaManagedEffect : Bool) : Bool :=
  if tok.audience != .svcWorkflow then false
  else if tok.onBehalfOf.isSome then false
  else
    let actRec := dir.principals tok.actor
    if !actRec.enabled || actRec.role != .domainOwner || tok.actor != dir.domainOwner ||
       tok.tokenEpoch != actRec.currentEpoch then
      false
    else if dir.managedCase then
      viaManagedEffect && dir.startedReviewEffectValid
    else
      !viaManagedEffect

/-- A Global Coordinator token can never read personal decision questions, submit answers, or resolve Cases. -/
theorem global_coordinator_has_zero_decision_authority
    (dir : DirectoryState) (tok : AuthToken) (qId rev digest : Nat) (viaManaged : Bool)
    (hRole : (dir.principals tok.actor).role = .globalCoordinator) :
    canReadPersonalQuestion dir tok = false ∧
    canSubmitVerifiedAnswer dir tok qId rev digest = false ∧
    canLawfulResolve dir tok viaManaged = false := by
  have hAuth : authenticatedHuman dir tok = none := by
    simp [authenticatedHuman, hRole]
  simp [canReadPersonalQuestion, canSubmitVerifiedAnswer, canLawfulResolve, hAuth, hRole]

/-- A Domain Owner principal cannot forge a personal decision answer or read another human's personal question. -/
theorem domain_owner_cannot_forge_human_answer
    (dir : DirectoryState) (tok : AuthToken) (qId rev digest : Nat)
    (hRole : (dir.principals tok.actor).role = .domainOwner) :
    canReadPersonalQuestion dir tok = false ∧
    canSubmitVerifiedAnswer dir tok qId rev digest = false := by
  have hAuth : authenticatedHuman dir tok = none := by
    simp [authenticatedHuman, hRole]
  simp [canReadPersonalQuestion, canSubmitVerifiedAnswer, hAuth]

/-- Neither a Human nor Personal OBO can directly invoke lawful Case resolution. -/
theorem human_or_personal_obo_cannot_resolve
    (dir : DirectoryState) (tok : AuthToken) (viaManaged : Bool)
    (hRole : (dir.principals tok.actor).role = .human ∨ (dir.principals tok.actor).role = .personalObo) :
    canLawfulResolve dir tok viaManaged = false := by
  rcases hRole with hr | hr <;> simp [canLawfulResolve, hr]

/-- A token without a signed verifier proof can never submit a verified answer (blocks machine-only tokens). -/
theorem missing_verifier_proof_blocks_answer
    (dir : DirectoryState) (tok : AuthToken) (qId rev digest : Nat)
    (hNoProof : tok.verifierProof = none) :
    canSubmitVerifiedAnswer dir tok qId rev digest = false := by
  simp [canSubmitVerifiedAnswer, hNoProof]

/-- Untrusted verifier issuer or any mismatch in `qId`, `rev`, or `answerDigest` rejects answer submission. -/
theorem verifier_proof_mismatch_rejects_answer
    (dir : DirectoryState) (tok : AuthToken) (qId rev digest : Nat) (vp : VerifierProof)
    (hProof : tok.verifierProof = some vp)
    (hBad : vp.trustedIssuer = false ∨ vp.qId ≠ qId ∨ vp.rev ≠ rev ∨ vp.answerDigest ≠ digest) :
    canSubmitVerifiedAnswer dir tok qId rev digest = false := by
  simp only [canSubmitVerifiedAnswer, hProof]
  cases authenticatedHuman dir tok with
  | none => rfl
  | some h =>
      cases dir.designation with
      | none => rfl
      | some d =>
          rcases hBad with h | h | h | h <;> simp [h]

/-- Rotating/revoking the human's epoch immediately invalidates both read and answer with a stale token. -/
theorem revoked_human_epoch_invalidates_read_and_answer
    (dir : DirectoryState) (tok : AuthToken) (qId rev digest : Nat)
    (hStale : ∀ h, (dir.principals h).role = .human → tok.tokenEpoch ≠ (dir.principals h).currentEpoch) :
    canReadPersonalQuestion dir tok = false ∧
    canSubmitVerifiedAnswer dir tok qId rev digest = false := by
  have hAuth : authenticatedHuman dir tok = none := by
    unfold authenticatedHuman
    dsimp only
    split
    · rfl
    · split
      · rfl
      · cases hr : (dir.principals tok.actor).role with
        | human =>
            cases ho : tok.onBehalfOf with
            | none =>
                have hne := hStale tok.actor hr
                simp [hne]
            | some _ => rfl
        | personalObo =>
            cases ho : tok.onBehalfOf with
            | none => rfl
            | some h =>
                by_cases hrh : (dir.principals h).role = .human
                · have hne := hStale h hrh
                  simp [hrh, hne]
                · simp [hrh]
        | _ => rfl
  simp [canReadPersonalQuestion, canSubmitVerifiedAnswer, hAuth]

/-- Revoking designation (`active = false` or incremented `designationEpoch`) immediately blocks read and answer. -/
theorem revoked_designation_invalidates_read_and_answer
    (dir : DirectoryState) (tok : AuthToken) (qId rev digest : Nat)
    (hRev : match dir.designation with
            | none => True
            | some d => d.active = false ∨ tok.designationEpoch ≠ d.designationEpoch) :
    canReadPersonalQuestion dir tok = false ∧
    canSubmitVerifiedAnswer dir tok qId rev digest = false := by
  cases hd : dir.designation with
  | none => simp [canReadPersonalQuestion, canSubmitVerifiedAnswer, hd]
  | some d =>
      rw [hd] at hRev
      rcases hRev with hAct | hEp
      · constructor
        · cases ha : authenticatedHuman dir tok <;> simp [canReadPersonalQuestion, hd, ha, hAct]
        · cases ha : authenticatedHuman dir tok <;> cases hp : tok.verifierProof <;>
            simp [canSubmitVerifiedAnswer, hd, ha, hp, hAct]
      · constructor
        · cases ha : authenticatedHuman dir tok <;> simp [canReadPersonalQuestion, hd, ha, hEp]
        · cases ha : authenticatedHuman dir tok <;> cases hp : tok.verifierProof <;>
            simp [canSubmitVerifiedAnswer, hd, ha, hp, hEp]

/-- Managed Cases reject ordinary (non-managed-effect) resolution attempts. -/
theorem managed_case_rejects_ordinary_resolve (dir : DirectoryState) (tok : AuthToken)
    (hManaged : dir.managedCase = true) :
    canLawfulResolve dir tok false = false := by
  unfold canLawfulResolve
  dsimp only
  simp [hManaged]

/-- Managed Cases without a valid STARTED REVIEW effect reject resolution even via managed path. -/
theorem managed_case_without_valid_effect_rejects_resolve (dir : DirectoryState) (tok : AuthToken)
    (hManaged : dir.managedCase = true) (hNoEff : dir.startedReviewEffectValid = false) :
    canLawfulResolve dir tok true = false := by
  unfold canLawfulResolve
  dsimp only
  simp [hManaged, hNoEff]

/-- Positive reachability witness: valid Personal OBO read/answer and Domain Owner resolve all succeed. -/
private def sampleDir : DirectoryState :=
  { principals := fun p =>
      if p == 1 then ⟨.human, true, 5⟩
      else if p == 2 then ⟨.personalObo, true, 1⟩
      else if p == 3 then ⟨.domainOwner, true, 9⟩
      else ⟨.globalCoordinator, true, 1⟩
  , domainOwner := 3
  , designation := some ⟨1, 7, true⟩
  , managedCase := true
  , startedReviewEffectValid := true }

theorem positive_authorized_paths_reachable :
    let personalTok : AuthToken :=
      ⟨2, some 1, 5, 7, .svcWorkflow, some ⟨100, 1, 1, 999, 5, 7, true⟩⟩
    let ownerTok : AuthToken := ⟨3, none, 9, 0, .svcWorkflow, none⟩
    canReadPersonalQuestion sampleDir personalTok = true ∧
    canSubmitVerifiedAnswer sampleDir personalTok 100 1 999 = true ∧
    canLawfulResolve sampleDir ownerTok true = true ∧
    canLawfulResolve sampleDir ownerTok false = false ∧
    canLawfulResolve sampleDir personalTok true = false := by
  decide

#print axioms global_coordinator_has_zero_decision_authority
#print axioms domain_owner_cannot_forge_human_answer
#print axioms human_or_personal_obo_cannot_resolve
#print axioms missing_verifier_proof_blocks_answer
#print axioms verifier_proof_mismatch_rejects_answer
#print axioms revoked_human_epoch_invalidates_read_and_answer
#print axioms revoked_designation_invalidates_read_and_answer
#print axioms managed_case_rejects_ordinary_resolve
#print axioms managed_case_without_valid_effect_rejects_resolve
#print axioms positive_authorized_paths_reachable

end Proposed.DecisionAuthority
