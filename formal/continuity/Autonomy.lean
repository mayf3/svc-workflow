import Std
/-!
A bound for processing a fixed, already admitted batch after the issuer
leaves. The source of eligible calls is an explicit premise. Closing a
laboratory check is deliberately different from delivering an obligation.
The two identity lists contain one element per independent observed fact.
Rereads of a fact have already been checked for exact agreement.
-/
set_option autoImplicit false
namespace Obligation.Autonomy

/-- UUIDs are indexed injectively within each table. -/
def distinct (cmd evt : List Nat) : Bool :=
  decide cmd.Nodup && decide evt.Nodup

theorem distinctIff (a b : List Nat) :
    distinct a b = true ↔ a.Nodup ∧ b.Nodup := by simp [distinct]

theorem disjointPeriods (old fresh : List Nat)
    (h : (old ++ fresh).Nodup) (k : Nat) (prior : k ∈ old) :
    k ∉ fresh := by
  induction old with
  | nil => simp at prior
  | cons x xs ih =>
    simp only [List.cons_append, List.nodup_cons] at h
    rcases List.mem_cons.mp prior with hx | later
    · subst k
      exact fun inside => h.1 (List.mem_append_right xs inside)
    · exact ih h.2 later

theorem commandCollision (old next events : List Nat) (k : Nat)
    (a : k ∈ old) (b : k ∈ next) :
    distinct (old ++ next) events = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  exact disjointPeriods old next ((distinctIff _ _).mp h).1 k a b

theorem eventCollision (old next commands : List Nat) (k : Nat)
    (a : k ∈ old) (b : k ∈ next) :
    distinct commands (old ++ next) = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  exact disjointPeriods old next ((distinctIff _ _).mp h).2 k a b

theorem namespaces (k : Nat) : distinct [k] [k] = true := by simp [distinct]

theorem localOnlyInsufficient :
    distinct [1,2] [7] = true ∧ distinct [2,3] [8] = true ∧
    distinct ([1,2] ++ [2,3]) ([7] ++ [8]) = false := by decide

/-- Zero denotes a missing or noncanonical name in the finite dictionary. -/
def recorded (a b : List Nat) :=
  !a.isEmpty && !b.isEmpty && decide (0 ∉ a) && decide (0 ∉ b) && distinct a b

theorem recordedIff (a b : List Nat) :
    recorded a b = true ↔ a ≠ [] ∧ b ≠ [] ∧ 0 ∉ a ∧ 0 ∉ b ∧ a.Nodup ∧ b.Nodup := by
  simp [recorded, distinctIff, and_assoc]

theorem noDuplicateRecord (a b : List Nat) (h : recorded a b = true) :
    a.Nodup ∧ b.Nodup := ((recordedIff a b).mp h).2.2.2.2

structure Start where
  issuer : Nat
  worker : Nat
  parent : Nat
  session : Nat
  closedInput : Bool
  sealed : Bool

/-- macOS fixture. PID 1 adoption plus a new session, closed stdin and the
    same frozen inputs. An OS process report is a premise, not an attestation. -/
def detached (s : Start) : Bool :=
  decide (1 < s.issuer) && decide (1 < s.worker) && decide (s.issuer ≠ s.worker) &&
  decide (s.parent = 1) && decide (s.session = s.worker) && s.closedInput && s.sealed

theorem detachedIff (s : Start) : detached s = true ↔
    1 < s.issuer ∧ 1 < s.worker ∧ s.issuer ≠ s.worker ∧ s.parent = 1 ∧
    s.session = s.worker ∧ s.closedInput = true ∧ s.sealed = true := by
  simp [detached, and_assoc]

theorem issuerCannotDrive (s : Start) (h : detached s) : s.parent ≠ s.issuer := by
  have v := (detachedIff s).mp h
  omega

/-- The worker can only consume the fixed next obligation. Idle polls,
    failures before a durable readback and issuer calls are excluded. -/
inductive Tick
  | idle | failed | issuer | verified
  deriving DecidableEq

def useful : List Tick → Nat
  | [] => 0
  | a :: as => (if a = .verified then 1 else 0) + useful as

def drain (pending : List Nat) : List Tick → List Nat
  | [] => pending
  | t :: ts => drain (if t = .verified then pending.tail else pending) ts

theorem exactRemaining (queue : List Nat) (calls : List Tick) :
    drain queue calls = queue.drop (useful calls) := by
  induction calls generalizing queue with
  | nil => simp [drain, useful]
  | cons a xs ih =>
    rw [drain, ih, useful]
    cases a <;> simp [Nat.add_comm]

theorem sufficientCalls (queue : List Nat) (calls : List Tick) :
    drain queue calls = [] ↔ queue.length ≤ useful calls := by
  rw [exactRemaining]
  simp

theorem noSuccessor (queue : List Nat) (n : Nat) :
    drain queue (List.replicate n .idle) = queue := by
  induction n with
  | zero => rfl
  | succ n ih => simpa [List.replicate_succ, drain] using ih

theorem repeatedFailures (queue : List Nat) (n : Nat) :
    drain queue (List.replicate n .failed) = queue := by
  induction n with
  | zero => rfl
  | succ n ih => simpa [List.replicate_succ, drain] using ih

def independent (s : Start) (q : List Nat) (ts : List Tick) : Bool :=
  detached s && !q.isEmpty && decide (Tick.issuer ∉ ts) && (drain q ts).isEmpty

theorem independentIff (s : Start) (q : List Nat) (ts : List Tick) :
    independent s q ts = true ↔
    detached s = true ∧ q ≠ [] ∧ Tick.issuer ∉ ts ∧ q.length ≤ useful ts := by
  simp [independent, sufficientCalls, and_assoc]

theorem noIssuerAssist (s : Start) (q : List Nat) (ts : List Tick)
    (h : Tick.issuer ∈ ts) : independent s q ts = false := by simp [independent, h]

theorem launchAlone (s : Start) (q : List Nat) (n : Nat) :
    independent s q (List.replicate n .idle) = false := by
  cases q <;> simp [independent, noSuccessor]

/-- Nonzero debt is compatible with a genuinely unattended measurement. -/
def fulfilled (s : Start) (q : List Nat) (ts : List Tick) (owed : Nat) :=
  independent s q ts && decide (owed = 0)

theorem noClearOnDebt (s : Start) (q : List Nat) (ts : List Tick) (n : Nat) :
    fulfilled s q ts (n + 1) = false := by simp [fulfilled]

theorem completedControlStillOwes :
    let s : Start := ⟨2,3,1,3,true,true⟩
    independent s [4] [.idle,.failed,.verified] = true ∧
    fulfilled s [4] [.idle,.failed,.verified] 4 = false := by decide

end Obligation.Autonomy
