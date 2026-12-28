import Std

/-!
CTR-FRC-001..006. One original (instance, visit, activation, operation,
evidence class). A row serial is a rank assigned to each distinct committed
registration, NOT a database claim epoch. Actor 0 means no holder. The model
starts at the first insertion. Commands are ranked within this activation.
Each step linearizes at commit. Failed writes, reads without a legal action
and reopening a persistent database are stutters. A grant's enabled bit
abstracts the live-instance and lease predicate at lock time.

Only a native transition of the exact activation supplies the closure fact.
A responsibility ACK retires its row, not that activation. No completion
of the workflow, external delivery or deadline for unknown outcomes follows.
Assume no new defer, clock reversal, or other eligibility writer in a trace.
A move counts a future-to-due change, not an audit, invocation or delivery.
-/
namespace UnifiedLiveness

inductive Evidence | unknown | observed | missing | trusted deriving DecidableEq

structure State where
  serial : Nat := 1
  epoch : Nat := 0
  holder : Nat := 0
  live : Bool := true
  closed : Bool := false
  due : Bool := false
  moves : Nat := 0
  commands : List Nat := []
  audits : Nat := 0
  deriving DecidableEq

inductive Action
  | observe | restart | register | transition
  | claim (row expected actor : Nat) (enabled : Bool)
  | takeover (row actor : Nat) (expired : Bool)
  | ack (row epoch actor : Nat)
  | closeAC (row epoch : Nat)
  | rewind (row command : Nat)
  deriving DecidableEq

def grant (s : State) (row epoch actor : Nat) (enabled : Bool) : State :=
  if s.live && !s.closed && enabled && row == s.serial && epoch == s.epoch && actor > 0 then
    { s with epoch := s.epoch + 1, holder := actor, audits := s.audits + 1 }
  else s

def appendCommand (s : State) (cmd : Nat) : State :=
  { s with due := true, moves := s.moves + (!s.due).toNat, commands := cmd :: s.commands, audits := s.audits + 1 }

def step (ev : Evidence) (s : State) : Action → State
  | .observe => s
  | .restart => s
  | .register => if s.live then s else
      { s with serial := s.serial + 1, epoch := 0, holder := 0, live := true }
  | .transition => { s with closed := true }
  | .claim row epoch actor enabled => grant s row epoch actor enabled
  | .takeover row actor expired => grant s row s.epoch actor expired
  | .ack row epoch actor =>
      let applies := s.live && row == s.serial && epoch == s.epoch && actor > 0 && actor == s.holder
      { s with live := s.live && !applies, audits := s.audits + 1 }
  | .closeAC row epoch =>
      if s.live && row == s.serial && epoch == s.epoch && s.closed then
        { s with live := false, audits := s.audits + 1 }
      else s
  | .rewind row cmd =>
      if ev = .trusted ∧ s.live ∧ row = s.serial ∧ ¬s.closed ∧ cmd ∉ s.commands
      then appendCommand s cmd else s

def run (ev : Evidence) (s : State) : List Action → State
  | [] => s
  | a :: rest => run ev (step ev s a) rest

-- Potential consumed only by the first effective rewind. Independent of
-- the number of rows, transfer epochs, commands and connection losses.
def exposure (s : State) := s.moves + (!s.due).toNat

-- A keyset page visits a prefix of the ordered, unique, remaining keys.
-- Advancing past all observed rows includes locked and unsuccessful rows.
-- This is conditional on a finite stable feed and successful queries.
def scan (limit : Nat) : Nat → List Nat → List Nat
  | 0, _ => []
  | fuel + 1, xs => xs.take limit ++ scan limit fuel (xs.drop limit)

def cursorFilter (cursor : Nat) (xs : List Nat) := xs.filter (fun x => x > cursor)

-- A single existing eligible assistance case, distinct from its many
-- responsibility rows. Count committed local inserts only. The selector
-- also excludes earlier legacy wake keys. Never infer recipient delivery.
inductive WakeEvent | eligible | noTarget | rollback | restart | newRow deriving DecidableEq

def wakeCount (seen : Bool) : List WakeEvent → Nat
  | [] => 0
  | .eligible :: xs => (!seen).toNat + wakeCount true xs
  | _ :: xs => wakeCount seen xs

theorem observationsPreserveRow (ev : Evidence) (s : State) (xs : List Action)
    (live : s.live) (only : ∀ x ∈ xs, x = .observe ∨ x = .restart ∨ x = .register) :
    run ev s xs = s := by
  induction xs with
  | nil => rfl
  | cons x rest ih =>
    have tail := ih (fun a h => only a (List.mem_cons_of_mem _ h))
    rcases only x (List.mem_cons_self ..) with hx | hx | hx <;>
      simp [run, hx, step, live, tail]

theorem priorWake (xs : List WakeEvent) : wakeCount true xs = 0 := by
  induction xs with
  | nil => rfl
  | cons x rest ih => cases x <;> simp [wakeCount, ih]

theorem oneCaseWake (xs : List WakeEvent) :
    wakeCount false xs = if .eligible ∈ xs then 1 else 0 := by
  induction xs with
  | nil => rfl
  | cons x rest ih => cases x <;> simp [wakeCount, priorWake, ih]

theorem originalClosure (ev : Evidence) (s : State) (xs : List Action) :
    (run ev s xs).closed = true ↔ s.closed ∨ Action.transition ∈ xs := by
  induction xs generalizing s with
  | nil => simp [run]
  | cons a xs ih =>
    rw [run, ih, List.mem_cons]
    cases a <;> simp [step, grant, appendCommand] <;> split <;> simp

theorem missingClosure (ev : Evidence) (s : State) (row epoch : Nat) (h : ¬s.closed) :
    step ev s (.closeAC row epoch) = s := by simp [step, h]

theorem sameEpochSingleWinner (s : State) (r e x y : Nat) (a b : Bool)
    (won : (grant s r e x a).epoch ≠ s.epoch) :
    (grant s r e x a).audits = s.audits + 1 ∧
    grant (grant s r e x a) r e y b = grant s r e x a := by
  have enabled : (s.live && !s.closed && a && r == s.serial && e == s.epoch && x > 0) = true := by
    cases h : (s.live && !s.closed && a && r == s.serial && e == s.epoch && x > 0) with
    | false => simp only [grant, h, Bool.false_eq_true, if_false] at won; exact (won rfl).elim
    | true => rfl
  have same : e = s.epoch := by simp at enabled; exact enabled.1.2
  simp only [grant, if_pos enabled]
  refine ⟨True.intro, ?_⟩
  apply if_neg
  intro h
  simp only [Bool.and_eq_true, beq_iff_eq] at h
  exact Nat.ne_of_lt (Nat.lt_succ_self s.epoch) (same.symm.trans h.1.2)

theorem wrongAck (ev : Evidence) (s : State) (r e x : Nat)
    (wrong : r ≠ s.serial ∨ e ≠ s.epoch ∨ x ≠ s.holder) :
    step ev s (.ack r e x) = { s with audits := s.audits + 1 } := by
  rcases wrong with h | h | h <;> simp [step, h]

theorem noEarlyTransfer (ev : Evidence) (s : State) (r x : Nat) :
    step ev s (.takeover r x false) = s := by simp [step, grant]

theorem exposureConserved (ev : Evidence) (s : State) (xs : List Action) :
    exposure (run ev s xs) = exposure s := by
  induction xs generalizing s with
  | nil => rfl
  | cons a xs ih =>
    rw [run, ih]
    cases a <;> simp [step, grant, exposure, appendCommand] <;> split <;> simp

theorem atMostOneEffectiveRelease (ev : Evidence) (s : State) (xs : List Action) :
    (run ev s xs).moves ≤ s.moves + (!s.due).toNat := by
  rw [← exposure, ← exposureConserved ev s xs]
  exact Nat.le_add_right _ _

theorem untrustedNeverRewinds (ev : Evidence) (s : State) (xs : List Action)
    (h : ev ≠ .trusted) :
    (run ev s xs).commands = s.commands ∧ (run ev s xs).moves = s.moves := by
  induction xs generalizing s with
  | nil => simp [run]
  | cons a xs ih =>
    rw [run, (ih _).1, (ih _).2]
    cases a <;> simp [step, grant, h] <;> split <;> simp

theorem replayIsStable (ev : Evidence) (s : State) (r cmd : Nat) (prior : cmd ∈ s.commands) :
    step ev s (.rewind r cmd) = s := by simp [step, prior]

theorem releaseIsReachable (s : State) (cmd : Nat)
    (openRow : s.live) (current : ¬s.closed) (deferred : ¬s.due) (fresh : cmd ∉ s.commands) :
    (step .trusted s (.rewind s.serial cmd)).moves = s.moves + 1 := by
  simp [step, appendCommand, openRow, current, deferred, fresh]

theorem fullPageShrinks (xs : List Nat) (n : Nat) (positive : 0 < n) (full : n ≤ xs.length) :
    (xs.drop n).length < xs.length := by simp; omega

theorem visitsEveryKey (xs : List Nat) (n fuel : Nat) (positive : 0 < n)
    (enough : xs.length ≤ fuel) : scan n fuel xs = xs := by
  induction fuel generalizing xs with
  | zero => simp at enough; simp [enough, scan]
  | succ f ih =>
    rw [scan, ih, List.take_append_drop]
    simp
    omega

theorem exclusiveCursor (k : Nat) (xs : List Nat) (ordered : ∀ x ∈ xs, k < x) :
    cursorFilter k (k :: xs) = xs := by
  simp [cursorFilter]
  exact ordered

end UnifiedLiveness
