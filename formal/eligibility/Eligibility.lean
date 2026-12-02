import Std

/-!
Time projection in SVC_WORKFLOW_WORK_ELIGIBILITY_PROJECTION_V2 §2.
Run with Lean 4.19.0: lean -DwarningAsError=true formal/eligibility/Eligibility.lean

The input is the current visit at a single query snapshot. Its constructors represent
the result of matching the visit's activation and checking its closure. For an open
dispatch activation, the event list contains all and only its matching events, already
ordered by (created_at DESC, eligibility_event_id DESC). Timestamps are integer ticks
in a common clock and event IDs are order ranks in PostgreSQL's UUID order. Migration
0023 requires the initial timestamp for dispatch and a new timestamp for every event.

The theorem relates the specified time projection to an abstraction of the selected
SQL fields and the Rust classifier in src/application/workflow_instance/eligibility.rs.
Execution of the joins, snapshot consistency, HTTP serialization and prerequisite
admission are outside this model.
-/
namespace SvcWorkflow.Eligibility

structure Event where
  activationId : Nat
  createdAt : Int
  eventId : Nat
  newTime : Int

def Newer (first second : Event) : Prop :=
  second.createdAt < first.createdAt ∨
    (first.createdAt = second.createdAt ∧ second.eventId < first.eventId)

structure Dispatch where
  activationId : Nat
  initial : Int
  events : List Event
  sameActivation : ∀ event ∈ events, event.activationId = activationId
  newestFirst : events.Pairwise Newer

inductive CurrentVisit where
  | missing
  | closed
  | openHuman
  | openDispatch (facts : Dispatch)

inductive Eligibility where
  | actionableNow
  | waitingForTime (nextEligibleAt : Int)
  deriving DecidableEq

/-- Per §2, use the newest matching event if present, then the initial fact. -/
def effective (facts : Dispatch) : Int :=
  match facts.events with
  | [] => facts.initial
  | newest :: _ => newest.newTime

theorem head_is_latest_matching (facts : Dispatch) (event : Event) (older : List Event)
    (h : facts.events = event :: older) :
    event.activationId = facts.activationId ∧ (∀ other ∈ older, Newer event other) := by
  constructor
  · exact facts.sameActivation event (by simp [h])
  · have ordered := facts.newestFirst
    rw [h] at ordered
    exact (List.pairwise_cons.mp ordered).1

def required (visit : CurrentVisit) (now : Int) : Eligibility :=
  match visit with
  | .openDispatch facts =>
    if effective facts ≤ now then .actionableNow else .waitingForTime (effective facts)
  | _ => .actionableNow

/-- NULL from the lateral LEFT JOIN when the ordered LIMIT 1 returns no row. -/
def lateralTime (facts : Dispatch) : Option Int :=
  facts.events.head?.map Event.newTime

/-- Classifier after open-id and DISPATCH_INTENT guards have matched. -/
def classifyDispatch (effectiveTime : Option Int) (now : Int) : Eligibility :=
  match effectiveTime with
  | some time => if time > now then .waitingForTime time else .actionableNow
  | none => .actionableNow

/-- SELECT COALESCE(eff.effective_next_eligible_at, a_open.initial_next_eligible_at)
followed by the existing Rust open-id, kind and time checks. -/
def projected (visit : CurrentVisit) (now : Int) : Eligibility :=
  match visit with
  | .openDispatch facts =>
    classifyDispatch ((lateralTime facts).orElse (fun _ => some facts.initial)) now
  | _ => .actionableNow

theorem coalesced_time_is_effective (facts : Dispatch) :
    (lateralTime facts).orElse (fun _ => some facts.initial) = some (effective facts) := by
  cases h : facts.events <;> simp [lateralTime, effective, h, Option.orElse]

theorem projection_agrees (visit : CurrentVisit) (now : Int) :
    projected visit now = required visit now := by
  cases visit with
  | missing | closed | openHuman => rfl
  | openDispatch facts =>
    simp only [projected, coalesced_time_is_effective, classifyDispatch, required]
    by_cases h : effective facts ≤ now
    · simp [h, show ¬effective facts > now by omega]
    · simp [h, show effective facts > now by omega]

/-- Both the waiting classification and the exact timestamp carried by it. -/
theorem waiting_iff (facts : Dispatch) (now t : Int) :
    projected (.openDispatch facts) now = .waitingForTime t ↔
      effective facts = t ∧ now < t := by
  rw [projection_agrees]
  by_cases h : effective facts ≤ now
  · simp only [required, if_pos h, reduceCtorEq, false_iff, not_and]
    intro heq
    omega
  · simp only [required, if_neg h, Eligibility.waitingForTime.injEq]
    constructor
    · intro heq
      exact ⟨heq, by omega⟩
    · exact And.left

/-- Even a due initial value cannot override a future event, and the initial
value cannot postpone an already-due newest event. -/
theorem newest_event_decides (facts : Dispatch) (event : Event) (older : List Event)
    (h : facts.events = event :: older) (now : Int) :
    projected (.openDispatch facts) now =
      (if event.newTime ≤ now then .actionableNow else .waitingForTime event.newTime) := by
  simp [projection_agrees, required, effective, h]

def noEvents (initial : Int) : Dispatch :=
  { activationId := 0, initial := initial, events := [],
    sameActivation := by simp, newestFirst := by simp }

/-- At ad24b568 the shared select returned only eff.effective_next_eligible_at. -/
theorem historical_empty_join_loses_future_initial (now initial : Int) (h : now < initial) :
    classifyDispatch (lateralTime (noEvents initial)) now = .actionableNow ∧
    required (.openDispatch (noEvents initial)) now = .waitingForTime initial := by
  simp [classifyDispatch, lateralTime, noEvents, required, effective, show ¬ initial ≤ now by omega]

/-- The upper endpoint is actionable when the server clock reaches it. -/
theorem actionable_at_effective (facts : Dispatch) :
    projected (.openDispatch facts) (effective facts) = .actionableNow := by
  simp [projection_agrees, required]

end SvcWorkflow.Eligibility
