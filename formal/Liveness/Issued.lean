import Std

/- An authenticated exact self-read. Numbers denote canonical values
   and subject identities, not hashes assumed injective. A complete
   command is checked against the stored evidence and event chain.
   The input is one publication snapshot; durable audit and locking
   are refinement assumptions tested at the PostgreSQL boundary. -/
namespace Issued

structure Request where
  actor : Nat
  key : Nat
  body : Nat
  deriving DecidableEq, Repr

structure Reply where
  request : Request
  caseId : Nat
  owner : Nat
  version : Nat
  event : Nat
  deriving DecidableEq, Repr

structure Link where
  outer : Nat
  inner : Nat
  subject : Nat
  caseId : Nat
  deriving DecidableEq, Repr

-- Active means this Visit is still open. Integrity requires one
-- coherent, digest-verified command, case, receipt and event chain.
structure Snapshot where
  receipt : Reply
  commandId : Nat
  inner : Link
  caseCommand : Nat
  eventCommand : Nat
  actor : Nat
  detail : Nat
  active : Bool
  pending : Bool
  turn : Nat
  currentOwner : Nat
  integrity : Bool
  issued : Bool
  business : Bool
  privateCohort : Nat
  deriving Repr

structure Gate where
  direct : Bool
  scope : Bool
  bound : Bool
  enabled : Bool
  durableAudit : Bool
  barrier : Bool
  deriving Repr

def permit (g : Gate) :=
  g.direct && g.scope && g.bound && g.enabled && g.durableAudit && g.barrier

def linked (q : Request) (s : Snapshot) : Bool :=
  decide (s.receipt.request = q) && s.issued && s.integrity && s.detail == q.body &&
  s.inner.subject == q.actor && s.actor == q.actor && s.inner.outer == s.commandId &&
  s.inner.inner == s.caseCommand && s.inner.inner == s.eventCommand &&
  s.inner.caseId == s.receipt.caseId

def live (s : Snapshot) : Bool :=
  s.business && s.active && s.pending && s.turn == s.receipt.version &&
  s.receipt.event == s.turn && s.currentOwner == s.receipt.owner

inductive Published
  | blocked
  | empty
  | evidence (r : Reply)
  deriving DecidableEq, Repr

def read (q : Request) (g : Gate) (s : Snapshot) : Published :=
  if permit g then
    if linked q s && live s then .evidence s.receipt else .empty
  else .blocked

theorem noRelease (q : Request) (g : Gate) (s : Snapshot) :
    read q g s = .blocked ↔ g.direct = false ∨ g.scope = false ∨ g.bound = false ∨
      g.enabled = false ∨ g.durableAudit = false ∨ g.barrier = false := by
  unfold read
  have e : permit g = false ↔ g.direct = false ∨ g.scope = false ∨ g.bound = false ∨
      g.enabled = false ∨ g.durableAudit = false ∨ g.barrier = false := by
    simp only [permit, Bool.and_eq_false_iff, or_assoc]
  rw [← e]
  cases h : permit g <;> simp
  split <;> simp

theorem release (q : Request) (g : Gate) (s : Snapshot) (r : Reply) :
    read q g s = .evidence r ↔
    permit g = true ∧ linked q s = true ∧ live s = true ∧ s.receipt = r := by
  unfold read
  cases h : permit g <;> cases h₁ : linked q s <;> cases h₂ : live s <;> simp

theorem self (q : Request) (g : Gate) (s : Snapshot) (r : Reply)
    (h : read q g s = .evidence r) :
    r.request = q ∧ s.issued = true ∧ s.integrity = true ∧ s.detail = q.body ∧
    s.inner.subject = q.actor ∧ s.actor = q.actor ∧ s.inner.outer = s.commandId ∧
    s.inner.inner = s.caseCommand ∧ s.inner.inner = s.eventCommand ∧ s.inner.caseId = r.caseId := by
  obtain ⟨_, matchesSlot, _, rfl⟩ := (release _ _ _ _).mp h
  simpa [linked, and_assoc] using matchesSlot

theorem unchanged (q : Request) (g : Gate) (s : Snapshot) (r : Reply)
    (h : read q g s = .evidence r) :
    s.business = true ∧ s.active = true ∧ s.pending = true ∧ s.turn = r.version ∧ r.event = s.turn ∧ s.currentOwner = r.owner := by
  obtain ⟨_, _, now, rfl⟩ := (release _ _ _ _).mp h
  simpa [live, and_assoc] using now

-- A different internal command identifier on an otherwise equally
-- coherent chain, or any private cohort, cannot be told apart externally.
def relabel (s : Snapshot) (i c : Nat) : Snapshot :=
  { s with inner := { s.inner with inner := i }, caseCommand := i, eventCommand := i, privateCohort := c }

theorem privateView (q : Request) (g : Gate) (s : Snapshot) (i c : Nat)
    (ok : s.inner.inner = s.caseCommand) (ev : s.inner.inner = s.eventCommand) :
    read q g (relabel s i c) = read q g s := by
  simp [read, relabel, linked, live, ← ok, ← ev]

theorem revoked (q : Request) (g : Gate) (s : Snapshot)
    (h : g.durableAudit = false ∨ g.barrier = false) :
    read q g s = .blocked := by
  rw [noRelease]
  exact Or.inr (Or.inr (Or.inr (Or.inr h)))

theorem otherKey (q : Request) (g : Gate) (s : Snapshot) (a : permit g = true)
    (h : q.key ≠ s.receipt.request.key) : read q g s = .empty := by
  have different : s.receipt.request ≠ q := fun he => h (congrArg Request.key he.symm)
  simp [read, a, linked, different]

end Issued
