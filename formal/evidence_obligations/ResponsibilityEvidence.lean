import TechnicalCustody

/-! A source-level investigation at 6ba7334. One external operation with one
deliverable. Identifiers, digests and authorities below are synthetic. -/
set_option autoImplicit false
namespace Research.ResponsibilityEvidence

structure Operation where
  domain : Nat
  instanceId : Nat
  visit : Nat
  command : Nat
  attempt : Nat
  payloadDigest : Nat
  deriving DecidableEq

structure Order where
  original : Operation
  criterion : Nat
  beneficiary : Nat
  host : Nat
  reviewer : Nat

inductive Status where | openRow | resolved deriving DecidableEq
inductive Knowledge where | unknown | observed | notExecuted | missingPrerequisite deriving DecidableEq
structure Row where
  original : Operation
  epoch : Nat
  holder : Option Nat
  leaseEnd : Option Nat
  createdAt : Nat
  knowledge : Knowledge
  status : Status
  deriving DecidableEq

inductive AckAudit where | applied | lateRejected deriving DecidableEq

/-- actor is recorded in the SQL audit. This helper's guard reads epoch and status. -/
def ack (r : Row) (epoch _actor : Nat) : Row × AckAudit :=
  if epoch = r.epoch ∧ r.status = .openRow then ({r with status := .resolved}, .applied)
  else (r, .lateRejected)

structure ClosureJoin where
  activationVisit : Nat
  activationId : Nat
  closureActivationId : Nat

def closeOnVisit (r : Row) (epoch : Nat) (join : ClosureJoin) : Row :=
  if r.status = .openRow ∧ r.epoch = epoch ∧ r.original.visit = join.activationVisit ∧
      join.activationId = join.closureActivationId then {r with status := .resolved} else r

def archiveFrozen (r : Row) (cutoff : Nat) : Row :=
  if r.status = .openRow ∧ r.knowledge = .unknown ∧ r.leaseEnd = none ∧
      r.holder = none ∧ r.createdAt < cutoff then {r with status := .resolved} else r

def takeOver (r : Row) (now next nextLease : Nat) : Row :=
  match r.leaseEnd with
  | some deadline =>
    if r.status = .openRow ∧ deadline < now then
      {r with epoch := r.epoch + 1, holder := some next, leaseEnd := some (now + nextLease)} else r
  | none => r

/-- issuer identifies the canonical journal used for the read, not a label
inside a caller's message. The store is an immutable partial map per snapshot. -/
structure Ref where
  issuer : Nat
  entry : Nat
  deriving DecidableEq

inductive Outcome where | unknown | sealedAbsent | produced (artifact : Nat) deriving DecidableEq
structure Effect where
  original : Operation
  outcome : Outcome
  deriving DecidableEq

inductive Verdict where | approved | rejected deriving DecidableEq
structure Review where
  original : Operation
  criterion : Nat
  beneficiary : Nat
  effectRef : Ref
  artifact : Nat
  verdict : Verdict
  deriving DecidableEq

structure Journals where
  effects : Ref → Option Effect
  reviews : Ref → Option Review

def readEffect (j : Journals) (o : Order) (ref : Ref) : Option Nat := do
  let effect ← j.effects ref
  if ref.issuer != o.host || effect.original != o.original then none else
    match effect.outcome with
    | .produced artifact => some artifact
    | _ => none

def accept (j : Journals) (o : Order) (effectRef reviewRef : Ref) : Option Nat := do
  let artifact ← readEffect j o effectRef
  let expected : Review := ⟨o.original, o.criterion, o.beneficiary, effectRef, artifact, .approved⟩
  if reviewRef.issuer = o.reviewer ∧ j.reviews reviewRef = some expected then some artifact else none

theorem effect_iff (j : Journals) (o : Order) (er : Ref) (d : Nat) :
    readEffect j o er = some d ↔ er.issuer = o.host ∧
      j.effects er = some ⟨o.original, .produced d⟩ := by
  cases he : j.effects er with
  | none => simp [readEffect, he]
  | some e =>
    obtain ⟨original, outcome⟩ := e
    cases outcome <;> by_cases hs : er.issuer = o.host <;>
      by_cases ho : original = o.original <;> simp_all [readEffect]

theorem acceptance_iff (j : Journals) (o : Order) (er vr : Ref) (d : Nat) :
    accept j o er vr = some d ↔
      (er.issuer = o.host ∧ j.effects er = some ⟨o.original, .produced d⟩) ∧
      vr.issuer = o.reviewer ∧ j.reviews vr = some ⟨o.original, o.criterion, o.beneficiary, er, d, .approved⟩ := by
  rw [← effect_iff]
  cases he : readEffect j o er with
  | none => simp [accept, he]
  | some a =>
    by_cases h : vr.issuer = o.reviewer ∧ j.reviews vr = some ⟨o.original, o.criterion, o.beneficiary, er, a, .approved⟩
    · by_cases eq : a = d <;> simp_all [accept]
    · by_cases eq : a = d <;> simp_all [accept]

theorem takeover_rejects_old_ack (r : Row) (now deadline old next lease : Nat)
    (opened : r.status = .openRow)
    (timed : r.leaseEnd = some deadline) (expired : deadline < now) :
    let after := takeOver r now next lease
    after.holder = some next ∧ after.original = r.original ∧ after.knowledge = r.knowledge ∧
      ack after r.epoch old = (after, .lateRejected) := by
  have ne : r.epoch ≠ r.epoch + 1 := Nat.ne_of_lt (Nat.lt_succ_self _)
  simp only [takeOver, timed, if_pos (And.intro opened expired), ack, ne, false_and,
    if_false, true_and]

/-- Only the four local row writes above. Full SQL refinement, creation of
another row, and other lifecycle transitions are not assumed. -/
inductive Change where
  | acknowledge (epoch actor : Nat)
  | close (epoch : Nat) (join : ClosureJoin)
  | archive (cutoff : Nat)
  | takeover (now next lease : Nat)

def update (r : Row) : Change → Row
  | .acknowledge epoch actor => (ack r epoch actor).1
  | .close epoch join => closeOnVisit r epoch join
  | .archive cutoff => archiveFrozen r cutoff
  | .takeover now next lease => takeOver r now next lease

theorem local_writes_preserve (r : Row) (xs : List Change) :
    let t := xs.foldl update r
    r.epoch ≤ t.epoch ∧ t.original = r.original ∧ t.knowledge = r.knowledge := by
  induction xs generalizing r with
  | nil => exact ⟨Nat.le_refl _, rfl, rfl⟩
  | cons a xs ih =>
    have step : r.epoch ≤ (update r a).epoch ∧ (update r a).original = r.original ∧
        (update r a).knowledge = r.knowledge := by
      cases a <;> simp only [update, ack, closeOnVisit, archiveFrozen, takeOver] <;>
        (repeat' split) <;> simp
    obtain ⟨le, op, k⟩ := ih (update r a)
    exact ⟨Nat.le_trans step.1 le, op.trans step.2.1, k.trans step.2.2⟩

/-- A delayed ACK for any pre-cutover epoch stays stale after arbitrary
replays, further takeovers and closures. The lookup identity survives. -/
theorem stale_after_any_suffix (r : Row) (now deadline next lease epoch actor : Nat)
    (opened : r.status = .openRow) (timed : r.leaseEnd = some deadline)
    (expired : deadline < now) (old : epoch ≤ r.epoch) (xs : List Change)
    (j : Journals) (o : Order) (er : Ref) :
    let t := xs.foldl update (takeOver r now next lease)
    ack t epoch actor = (t, .lateRejected) ∧
    readEffect j {o with original := t.original} er =
      readEffect j {o with original := r.original} er := by
  let start := takeOver r now next lease
  have cut : start.epoch = r.epoch + 1 ∧ start.original = r.original := by
    simp [start, takeOver, timed, opened, expired]
  obtain ⟨le, op, _⟩ := local_writes_preserve start xs
  have stale : epoch ≠ (xs.foldl update start).epoch := by
    rw [cut.1] at le
    omega
  change ack (xs.foldl update start) epoch actor = (xs.foldl update start, .lateRejected) ∧ _
  exact ⟨by simp [ack, stale], by rw [op.trans cut.2]⟩

private def original : Operation := ⟨1, 2, 3, 4, 5, 6⟩
private def order : Order := ⟨original, 17, 41, 31, 32⟩
private def hostRef : Ref := ⟨31, 50⟩
private def reviewRef : Ref := ⟨32, 51⟩
private def recordedEffect : Effect := ⟨original, .produced 42⟩
private def approval : Review := ⟨original, 17, 41, hostRef, 42, .approved⟩
private def journal (effect : Option Effect) (review : Option Review) : Journals :=
  ⟨fun k => if k = hostRef then effect else none, fun k => if k = reviewRef then review else none⟩
private def claimed : Row := ⟨original, 7, some 10, some 20, 0, .unknown, .openRow⟩
private def frozen : Row := {claimed with holder := none, leaseEnd := none}
private def visitClosed : Row := closeOnVisit claimed 7 ⟨3, 8, 8⟩

theorem three_resolved_paths :
    (ack claimed 7 10).1.status = .resolved ∧ visitClosed.status = .resolved ∧
      (archiveFrozen frozen 1).status = .resolved ∧
      (archiveFrozen frozen 1).knowledge = .unknown := by decide

/-- These worlds share the original operation. Even an identical local row
can coexist with a missing business review or with both canonical records. -/
theorem local_row_cannot_decide_delivery (classify : Row → Option Nat) :
    ¬ (classify visitClosed = accept (journal (some recordedEffect) none) order hostRef reviewRef ∧
       classify visitClosed = accept (journal (some recordedEffect) (some approval)) order hostRef reviewRef) := by
  intro ⟨withoutReview, withReview⟩
  have impossible : (none : Option Nat) = some 42 := withoutReview.symm.trans withReview
  cases impossible

theorem equal_status_different_acceptance :
    (archiveFrozen frozen 1).status = visitClosed.status ∧
      accept (journal none none) order hostRef reviewRef = none ∧
      accept (journal (some recordedEffect) (some approval)) order hostRef reviewRef = some 42 := by decide

theorem after_cutover_stale_ack_and_readback :
    let after := takeOver claimed 21 11 10
    let j := journal (some recordedEffect) none
    after.holder = some 11 ∧ after.epoch = 8 ∧ ack after 7 10 = (after, .lateRejected) ∧
      readEffect j {order with original := after.original} hostRef = some 42 ∧
      accept j order hostRef reviewRef = none ∧
      accept (journal (some recordedEffect) (some approval))
        {order with original := after.original} hostRef reviewRef = some 42 := by decide

theorem mismatched_or_inconclusive_sources :
    let j := journal (some recordedEffect) (some approval)
    readEffect j {order with host := 99} hostRef = none ∧
    readEffect j {order with original := {original with attempt := 99}} hostRef = none ∧
    readEffect (journal (some ⟨original, .unknown⟩) none) order hostRef = none ∧
    readEffect (journal (some ⟨original, .sealedAbsent⟩) none) order hostRef = none ∧
    accept j {order with reviewer := 99} hostRef reviewRef = none ∧
    accept j {order with beneficiary := 99} hostRef reviewRef = none ∧
    accept (journal (some recordedEffect) (some {approval with artifact := 43})) order hostRef reviewRef = none ∧
    accept j {order with criterion := 99} hostRef reviewRef = none ∧
    accept (journal (some recordedEffect) (some {approval with effectRef := ⟨31, 99⟩})) order hostRef reviewRef = none ∧
    accept (journal (some recordedEffect) (some {approval with verdict := .rejected})) order hostRef reviewRef = none := by decide

open Proposed.TechnicalCustody in
/-- The existing handoff theorem supplies the actual receipt despite loss of
the ACK. A receiver can have precisely this receipt and no observed effect. -/
theorem accepted_custody_with_no_delivery (op : Operation) (owner next rev tx : Nat) :
    let o : Offer := ⟨⟨op.domain, op.instanceId, op.visit, 1, rev⟩, owner, next, 9,
                       .readOriginal op.command op.attempt op.payloadDigest⟩
    let s := run o (initial o) [.commit next ⟨next, o⟩ tx, .restart, .settle]
    HeldBy o s next ∧ discover o s o.key = some (.accepted next o.work tx) ∧
      accept (journal none none) {order with original := op} hostRef reviewRef = none := by
  dsimp only
  have persisted := lost_ack_preserves_two_records_one_custodian
    (⟨⟨op.domain, op.instanceId, op.visit, 1, rev⟩, owner, next, 9,
       .readOriginal op.command op.attempt op.payloadDigest⟩ : Offer) tx
  exact ⟨persisted.2.2.1, persisted.2.2.2, rfl⟩

end Research.ResponsibilityEvidence
