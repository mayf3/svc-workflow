import Std

/-!
Single-visit projection of ordinary assignee assistance. The cut is a
durable pre-delivery workflow state version, not a timestamp. A joined
witness presupposes the scheduler read permission, matching identity,
successful event/receipt pairs and visible active intent. It says nothing
about whether a provider acted or whether the business result is correct.
-/
set_option autoImplicit false
namespace Resume

inductive Primary where
  | settled | evicted | restartLost | absent | pending
  deriving DecidableEq, Repr

def reconciled (primary : Primary) (fallback : Bool) : Bool :=
  match primary with
  | .settled => true
  | .pending => false
  | _ => fallback

def missing : Primary → Bool
  | .evicted | .restartLost | .absent => true
  | _ => false

theorem settlement (p : Primary) (b : Bool) :
    reconciled p b = true ↔ p = .settled ∨ (missing p = true ∧ b = true) := by
  cases p <;> simp [reconciled,missing]

structure Evidence where
  visit : Nat
  request : Nat
  resolution : Nat
  version : Nat
  joined : Bool

structure Attempt where
  visit : Nat
  baseline : Nat
  generation : Nat
  remaining : Nat
  review : Bool
  deriving DecidableEq

def supports (a : Attempt) (e : Evidence) : Bool :=
  e.joined && decide (a.visit = e.visit ∧ a.baseline < e.request ∧
    e.request < e.resolution ∧ e.resolution ≤ e.version)

def ready (a : Attempt) (e : Evidence) (p : Primary) (b due fresh : Bool) : Bool :=
  a.review && reconciled p b && due && fresh && supports a e

theorem necessary {a : Attempt} {e : Evidence} {p : Primary} {b d f : Bool}
    (h : ready a e p b d f = true) :
    a.review = true ∧ (p = .settled ∨ (missing p = true ∧ b = true)) ∧
    d = true ∧ f = true ∧ e.joined = true ∧ a.visit = e.visit ∧
    a.baseline < e.request ∧ e.request < e.resolution ∧ e.resolution ≤ e.version := by
  simp only [ready,supports,Bool.and_eq_true,decide_eq_true_eq,settlement] at h
  exact ⟨h.1.1.1.1,h.1.1.1.2,h.1.1.2,h.1.2,h.2.1,h.2.2⟩

theorem pendingWins (a : Attempt) (e : Evidence) (b d f : Bool) :
    ready a e .pending b d f = false := by simp [ready,reconciled]

theorem unresolved (a : Attempt) (e : Evidence) (p : Primary) (b f : Bool) :
    ready a e p b false f = false := by simp [ready]

theorem absentCannotResume (a : Attempt) (e : Evidence) (p : Primary)
    (h : missing p = true) : ready a e p false true true = false := by
  cases p <;> simp_all [missing,ready,reconciled]

-- Cut advanced and one generation admitted. After another failed turn,
-- even a restored review flag cannot make the same witness fresh again.
def consume (a : Attempt) (e : Evidence) : Attempt :=
  {a with baseline := e.version, generation := a.generation + 1, review := false}

theorem strictlyLater {a : Attempt} {e : Evidence} (h : supports a e = true) :
    a.baseline + 2 ≤ (consume a e).baseline := by
  simp only [supports,Bool.and_eq_true,decide_eq_true_eq] at h
  simp only [consume]
  omega

theorem noReuse {a next : Attempt} {e : Evidence}
    (h : supports a e = true) (k : (consume a e).baseline ≤ next.baseline) :
    supports next e = false := by
  simp only [supports,Bool.and_eq_true,decide_eq_true_eq] at h
  simp only [consume] at k
  have n : ¬ next.baseline < e.request := by omega
  simp [supports,n]

-- Conditional CAS model. The runtime tests exercise serialized ledger
-- reconstruction only. This is not a claim about concurrent writers.
def commit (actual expected : Attempt) (w : Evidence) : Attempt :=
  if actual = expected ∧ supports actual w = true then consume actual w else actual

theorem once (a x : Attempt) (w : Evidence) :
    commit (commit a x w) x w = commit a x w := by
  by_cases h : a = x ∧ supports a w = true
  · have n : consume a w ≠ x := by
      intro bad
      have eq := congrArg Attempt.generation bad
      simp [consume,h.1] at eq
    have fst : commit a x w = consume a w := if_pos h
    rw [fst]
    exact if_neg (fun g => n g.1)
  · simp [commit,h]

def stock (human current approved owner : Bool) := human && current && approved && owner

theorem noOwnerPendingAdoption (current approved owner : Bool) :
    stock false current approved owner = false := by simp [stock]

-- Each successful loop spends one assistance slot for this instance and
-- node definition (not just this particular visit). No business transition.
def loop (limit : Nat) (s : Nat × Attempt) : Nat × Attempt :=
  if s.1 < limit then
    (s.1+1,{s.2 with generation := s.2.generation+1, baseline := s.2.baseline+2, review := true})
  else s

def repeatLoop (limit : Nat) (s : Nat × Attempt) : Nat → Nat × Attempt
  | 0 => s
  | n+1 => loop limit (repeatLoop limit s n)

theorem exhausted (limit used : Nat) (a : Attempt) (h : limit ≤ used) (n : Nat) :
    repeatLoop limit (used,a) n = (used,a) := by
  induction n with
  | zero => rfl
  | succ n ih => simp [repeatLoop,ih,loop,Nat.not_lt.mpr h]

theorem loopBound (limit used : Nat) (a : Attempt) (n : Nat) :
    let s := repeatLoop limit (used,a) n
    s.1 = used + min n (limit-used) ∧
    s.2.generation = a.generation + min n (limit-used) ∧
    s.2.baseline = a.baseline + 2 * min n (limit-used) ∧
    s.2.remaining = a.remaining ∧ s.2.visit = a.visit := by
  induction n with
  | zero => simp [repeatLoop]
  | succ n ih =>
    simp only [repeatLoop,loop] at *
    split
    · simp only
      omega
    · omega

theorem noDischarge (limit used : Nat) (a : Attempt)
    (debt : 0 < a.remaining) (n : Nat) :
    0 < (repeatLoop limit (used,a) n).2.remaining := by
  rw [(loopBound limit used a n).2.2.2.1]
  exact debt

-- In the fixed six snapshots, successful request/resolution pairs occur at
-- phases 1/2 and 3/4. The positive witness is the earliest pair after cut.
def trial (p : Primary) (b : Bool) (phase : Nat) : Bool × Bool × Bool :=
  let a : Attempt := ⟨1,0,1,1,true⟩
  let e : Evidence := ⟨1,1,2,phase,decide (2 ≤ phase ∧ phase < 5)⟩
  let d := decide (phase < 5 ∧ phase % 2 = 0)
  (reconciled p b, d, ready a e p b d true)

end Resume
