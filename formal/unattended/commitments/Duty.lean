import Agent.Progress
import Joint.Intervention

/-!
A social commitment is to the original creditor and a particular deliverable.
An independent observation binds a scope, never just a node name. All trust
flags represent obligations on adapters, not user-settable assertion fields.
-/
set_option autoImplicit false
namespace Duty

structure Scope where
  root : Nat
  incarnation : Nat
  creditor : Nat
  goal : Nat
  condition : Nat
  revision : Nat
  target : Nat
  content : Nat
  operation : Nat
  deriving DecidableEq, Repr

structure Holder where
  scope : Scope
  debtor : Nat
  epoch : Nat
  movesLeft : Nat
  absoluteDue : Nat
  nextCheck : Nat
  deriving DecidableEq

structure Offer where
  bound : Scope
  expectedEpoch : Nat
  acceptedEpoch : Nat
  successor : Nat
  checkAt : Nat
  authorized : Bool
  ticket : Agent.Progress.Handoff

/-- CAS on the entire current binding. The old custodian remains responsible
until a verified acknowledgment of the new generation is all present. -/
def Valid (h : Holder) (o : Offer) (now : Nat) : Prop :=
  o.bound = h.scope ∧ o.expectedEpoch = h.epoch ∧ o.acceptedEpoch = h.epoch+1 ∧
  o.successor ≠ h.debtor ∧ o.authorized = true ∧
  Agent.Progress.retained h.scope.operation now o.ticket = true ∧
  o.ticket.acceptedBy = some o.successor ∧ o.ticket.condition = some h.scope.condition ∧
  o.ticket.reviewAt = some o.checkAt ∧ now < o.checkAt ∧
  o.checkAt ≤ h.absoluteDue ∧ 0 < h.movesLeft

instance (h : Holder) (o : Offer) (now : Nat) : Decidable (Valid h o now) := by
  unfold Valid
  infer_instance

def shift (h : Holder) (o : Offer) (now : Nat) : Holder :=
  if Valid h o now then
    { h with debtor := o.successor, epoch := h.epoch+1, movesLeft := h.movesLeft-1,
             nextCheck := o.checkAt }
  else h

theorem all_or_old (h : Holder) (o : Offer) (now : Nat) :
    (shift h o now = h) ∨
    (Valid h o now ∧ (shift h o now).debtor = o.successor ∧
      (shift h o now).epoch = o.acceptedEpoch ∧ (shift h o now).nextCheck = o.checkAt ∧
      (shift h o now).movesLeft + 1 = h.movesLeft) := by
  unfold shift
  split
  · rename_i hv
    have epoch := hv.2.2.1
    have hp := hv.2.2.2.2.2.2.2.2.2.2.2
    exact Or.inr ⟨hv, rfl, epoch.symm, rfl, by simp; omega⟩
  · exact Or.inl rfl

theorem immutable (h : Holder) (o : Offer) (now : Nat) :
    (shift h o now).scope = h.scope ∧ (shift h o now).absoluteDue = h.absoluteDue := by
  unfold shift
  split <;> exact ⟨rfl,rfl⟩

theorem stale_or_unaccepted (h : Holder) (o : Offer) (now : Nat)
    (bad : o.bound ≠ h.scope ∨ o.expectedEpoch ≠ h.epoch ∨
      o.ticket.acceptedBy ≠ some o.successor ∨ o.authorized = false ∨
      o.checkAt > h.absoluteDue ∨ h.movesLeft = 0) :
    shift h o now = h := by
  have no : ¬ Valid h o now := by
    rintro ⟨b,c,_,_,p,_,d,_,_,_,t,l⟩
    rcases bad with h1|h2|h3|h4|h5|h6
    · exact h1 b
    · exact h2 c
    · exact h3 d
    · simp [h4] at p
    · omega
    · omega
  exact if_neg no

theorem one_winner (h : Holder) (a b : Offer) (now later : Nat)
    (first : Valid h a now) (racing : b.expectedEpoch = h.epoch) :
    shift (shift h a now) b later = shift h a now := by
  apply stale_or_unaccepted
  right; left
  simp [shift, first, racing]

/-- A chain of committed transfers cannot renew its own budget. This does
not by itself ensure that a useful action will be available at exhaustion. -/
theorem finite_moves (x : Nat → Holder) (n : Nat)
    (steps : ∀ i, i < n → ∃ o t, x (i+1) = shift (x i) o t ∧ x (i+1) ≠ x i) :
    (x n).scope = (x 0).scope ∧ (x n).absoluteDue = (x 0).absoluteDue ∧
    (x n).movesLeft + n = (x 0).movesLeft := by
  induction n with
  | zero => simp
  | succ i ih =>
    obtain ⟨scope,due,debit⟩ := ih (fun j hj => steps j (by omega))
    obtain ⟨o,t,eq,ne⟩ := steps i (by omega)
    rw [eq] at ne ⊢
    have move := (all_or_old _ _ _).resolve_left ne
    obtain ⟨_,_,_,_,cost⟩ := move
    obtain ⟨sc,dt⟩ := immutable (x i) o t
    exact ⟨sc.trans scope,dt.trans due,by omega⟩

structure Support where
  bound : Scope
  evidence : Agent.Progress.Readback
  complete : Bool
  revoked : Bool
  inconsistent : Bool
  deriving DecidableEq

def stable (s : Scope) (u : Support) :=
  decide (s = u.bound) && u.complete && !u.revoked && !u.inconsistent

def observed (s : Scope) (u : Support) : Option Bool :=
  if stable s u then Agent.Progress.result s.operation u.evidence else none

theorem observation_iff (s : Scope) (u : Support) (b : Bool) :
    observed s u = some b ↔
      s = u.bound ∧ u.complete = true ∧ u.revoked = false ∧ u.inconsistent = false ∧
      u.evidence.trusted = true ∧ u.evidence.key = s.operation ∧ u.evidence.applied = b := by
  unfold observed
  split
  · rename_i h
    simp [stable] at h
    rw [Agent.Progress.result_iff]
    exact ⟨fun hr => ⟨h.1.1.1, h.1.1.2, h.1.2, h.2, hr⟩, fun hr => hr.2.2.2.2⟩
  · rename_i h
    simp [stable] at h
    simp only [reduceCtorEq, false_iff]
    rintro ⟨a,c,d,e,_⟩
    have f := h a c d
    rw [e] at f
    contradiction

theorem invalidated (s : Scope) (u : Support)
    (bad : u.revoked = true ∨ u.inconsistent = true ∨ u.complete = false ∨ s ≠ u.bound) :
    observed s u = none := by
  rcases bad with h|h|h|h <;> simp [observed,stable,h]

/-- Permissions at action time are separate from evidence at review time.
Recovery for a possibly applied side effect always reads first. -/
structure Mandate where
  bound : Scope
  verified : Bool
  permits : Bool
  validFrom : Nat
  expires : Nat
  revoked : Bool
  deriving DecidableEq

def allowed (s : Scope) (now : Nat) (g : Mandate) :=
  decide (s = g.bound) && g.verified && g.permits && !g.revoked &&
    decide (g.validFrom ≤ now ∧ now < g.expires)

def retry (s : Scope) (now : Nat) (g : Mandate) (u : Support) (fenced : Bool) :=
  allowed s now g && fenced && decide (observed s u = some false)

theorem retry_iff (s : Scope) (now : Nat) (g : Mandate) (u : Support) (fenced : Bool) :
    retry s now g u fenced = true ↔
      s = g.bound ∧ g.verified = true ∧ g.permits = true ∧ g.revoked = false ∧
      g.validFrom ≤ now ∧ now < g.expires ∧ fenced = true ∧ observed s u = some false := by
  simp [retry, allowed, and_assoc]

theorem lost_evidence_blocks_retry (s : Scope) (now : Nat) (g : Mandate)
    (u : Support) (fenced : Bool) :
    observed s {u with revoked := true} = none ∧
    retry s now g {u with revoked := true} fenced = false := by
  simp [retry, observed, stable]

/-- Exact consent question is already bound by its key and revision. -/
def ask (s : Scope) (e : Joint.Intervention.Evidence) (st : Joint.Readiness.Stage)
    (hint : Option Bool) :=
  Joint.Intervention.prompt s.operation s.revision e ⟨"reserved",none,true,1⟩ st hint

theorem ask_iff (s : Scope) (e : Joint.Intervention.Evidence) (st : Joint.Readiness.Stage)
    (hint : Option Bool) :
    ask s e st hint = true ↔ e.trusted = true ∧ e.key = s.operation ∧
      e.revision = s.revision ∧ e.ownerRequired = true ∧ e.substitute = some false ∧
      Joint.Readiness.ready st = true :=
  Joint.Intervention.prompt_iff _ _ _ _ _ _ (Or.inl rfl)

theorem hint_independent (s : Scope) (e : Joint.Intervention.Evidence)
    (st : Joint.Readiness.Stage) (x y : Option Bool) : ask s e st x = ask s e st y := rfl

theorem unknown_substitute_holds (s : Scope) (e : Joint.Intervention.Evidence)
    (st : Joint.Readiness.Stage) (x : Option Bool) (unproven : e.substitute = none) :
    ask s e st x = false := by
  cases h : ask s e st x with
  | false => rfl
  | true =>
    have bad := ((ask_iff s e st x).mp h).2.2.2.2.1
    rw [unproven] at bad
    contradiction

end Duty
