import Std

/-!
CTR-FRC-003/006 and CTR-DKC-002/004. We project one active intent, after the
writer has acquired the instance lock and verified the trusted evidence and
original visit. The activation and command are UUID order ranks. Times are
PostgreSQL integer microseconds. The input key is the newest matching event's
new time or the initial time when no event exists. Appending a command fact
and its audit is a single committed step. Only the effective key is compared
for pagination. The event timestamp may still change.

The stability statement assumes a normally functioning authoritative clock
as in WDS §6. The non-reexposure statement needs no clock assumption. A
deferred writer racing a commit across the old deadline is outside this model
and remains subject to CTR-WDS-004. The SQL ordering, lock, replay lookup,
audit atomicity and snapshot implementation are tested separately.
-/
namespace RewindCursor

structure Key where
  due : Int
  activation : Nat
  deriving DecidableEq

structure State where
  key : Key
  commands : List Nat
  deriving DecidableEq

def after (cursor row : Key) : Prop :=
  cursor.due < row.due ∨ (cursor.due = row.due ∧ cursor.activation < row.activation)

def rewindTime (previous stamp : Int) : Int := min previous stamp

def applyCommand (s : State) (cmd : Nat) (stamp : Int) : State :=
  if cmd ∈ s.commands then s else
    ⟨⟨rewindTime s.key.due stamp, s.key.activation⟩, cmd :: s.commands⟩

def run (s : State) : List (Nat × Int) → State
  | [] => s
  | (cmd, stamp) :: rest => run (applyCommand s cmd stamp) rest

theorem fresh_fact (s : State) (cmd : Nat) (stamp : Int) (h : cmd ∉ s.commands) :
    (applyCommand s cmd stamp).commands = cmd :: s.commands := by
  simp [applyCommand, h]

theorem command_replayed (s : State) (cmd : Nat) (stamp later : Int) :
    applyCommand (applyCommand s cmd stamp) cmd later = applyCommand s cmd stamp := by
  by_cases h : cmd ∈ s.commands <;> simp [applyCommand, h]

theorem future_becomes_due (s : State) (cmd : Nat) (stamp : Int)
    (fresh : cmd ∉ s.commands) (future : stamp < s.key.due) :
    (applyCommand s cmd stamp).key = ⟨stamp, s.key.activation⟩ := by
  simp [applyCommand, fresh, rewindTime, Int.min_eq_right (Int.le_of_lt future)]

theorem due_key_stable (s : State) (cmd : Nat) (stamp : Int)
    (due : s.key.due ≤ stamp) : (applyCommand s cmd stamp).key = s.key := by
  by_cases h : cmd ∈ s.commands <;> simp [applyCommand, h, rewindTime, Int.min_eq_left due]

theorem stable_across_commands (s : State) (trace : List (Nat × Int))
    (clock : ∀ step ∈ trace, s.key.due ≤ step.2) : (run s trace).key = s.key := by
  induction trace generalizing s with
  | nil => rfl
  | cons step rest ih =>
    obtain ⟨cmd, stamp⟩ := step
    have stable := due_key_stable s cmd stamp (clock _ (List.mem_cons_self ..))
    rw [run, ih, stable]
    intro p hp
    rw [stable]
    exact clock _ (List.mem_cons_of_mem _ hp)

theorem no_reexposure_in_sweep (s : State) (cursor : Key)
    (consumed : ¬ after cursor s.key) (trace : List (Nat × Int)) :
    ¬ after cursor (run s trace).key := by
  induction trace generalizing s with
  | nil => exact consumed
  | cons step rest ih =>
    obtain ⟨cmd, stamp⟩ := step
    rw [run]
    apply ih
    by_cases h : cmd ∈ s.commands
    · simpa [applyCommand, h] using consumed
    · simp only [applyCommand, if_neg h, after, rewindTime] at *
      omega

theorem old_writer_reexposes (s : State) (stamp : Int) (late : s.key.due < stamp) :
    after s.key ⟨stamp, s.key.activation⟩ := Or.inl late

end RewindCursor
