import Agent.Scope
import Human.Attention
import Joint.Scope
import Recovery

set_option autoImplicit false
namespace Unattended.Scope

/- A controlled two-candidate example. Trial 1 is wrong, 2 is correct.
   Each trial uses one tick. Resolution and final submission each cost one
   more. Scope is the explicit contrast set below, not a population model. -/
structure Run where
  accurate : Bool := false
  interrupted : Bool := true
  covered : Bool := true
  sound : Bool := true
  durable : Bool := true
  scheduled : Bool := true
  authorized : Bool := true
  budget : Nat := 4
  assisted : Bool := false
  deriving DecidableEq

def weak : Run := {}
def best : Run := { accurate := true, interrupted := false }
def assisted : Run := { weak with assisted := true }

def sample := [best, weak, assisted,
  {weak with covered := false}, {weak with sound := false},
  {weak with durable := false}, {weak with scheduled := false},
  {weak with authorized := false}, {weak with budget := 2}]

inductive Key
  | accurate | noCrash | covered | sound | durable | scheduled
  | authorized | closeBudget | noHelp
  deriving DecidableEq, Repr

def offered : List Key := [.accurate, .noCrash, .covered, .sound, .durable, .scheduled,
                            .authorized, .closeBudget, .noHelp]

def holds (k : Key) (w : Run) : Bool :=
  match k with
  | .accurate => w.accurate
  | .noCrash => !w.interrupted
  | .covered => w.covered
  | .sound => w.sound
  | .durable => w.durable
  | .scheduled => w.scheduled
  | .authorized => w.authorized
  | .closeBudget => decide (4 ≤ w.budget)
  | .noHelp => !w.assisted

-- Return the selected candidate and actual number of trials.
def result (w : Run) : Option (Nat × Nat) :=
  let candidates := if w.covered then [1,2] else [1]
  let check : Search.Check := fun _ i => decide (i = 2) || !w.sound
  let j : Search.Job := ⟨9,candidates⟩
  let hint := if w.accurate then 2 else 1
  if Search.eligible check j hint then some (hint,1)
  else if Search.eligible check j 1 then some (1,1)
  else
    let resume := if w.interrupted && !w.durable then [j]
                  else Search.tick check (some hint) [j]
    if w.scheduled && (Search.tick check (some hint) resume).isEmpty then some (2,2)
    else none

def written (w : Run) : Bool := (result w).any fun p => decide (p.2 ≤ w.budget)
def delivered (w : Run) : Bool := (result w).any fun p =>
  decide (p.1 = 2) && w.authorized && decide (p.2 + 2 ≤ w.budget)
def autonomous (w : Run) : Bool := delivered w && !w.assisted

open Joint.Scope

def keep (q : Run → Bool) := prune holds sample q true offered offered

set_option maxRecDepth 5000
set_option maxHeartbeats 1500000

theorem for_write :
    keep written = [.covered, .durable, .scheduled] := by decide

theorem for_delivery :
    keep delivered = [.covered, .sound, .durable, .scheduled, .authorized, .closeBudget] := by decide

theorem for_autonomy :
    keep autonomous = [.covered, .sound, .durable, .scheduled, .authorized, .closeBudget, .noHelp] := by
  decide

theorem each_retained_has_contrast :
    assess autonomous (possible holds sample (keep autonomous)) = .determined true ∧
    ∀ fewer : List Key, (∀ k ∈ fewer, k ∈ keep autonomous) →
      (∃ k ∈ keep autonomous, k ∉ fewer) →
      assess autonomous (possible holds sample fewer) = .unresolved :=
  minimal holds sample autonomous true offered (by decide)

-- The observable includes final delivery and the selected proposal.
-- Indistinguishability persists even if those two fields are perfect.
def receipt (r : Run) := (delivered r, result r)

theorem delivery_does_not_identify_autonomy :
    ¬ Agent.Scope.Answers sample receipt autonomous := by
  intro enough
  have same := (Agent.Scope.enough sample receipt autonomous).mp enough
    weak (by simp [sample]) assisted (by simp [sample]) rfl
  exact (by decide : autonomous weak ≠ autonomous assisted) same

theorem adding_provenance_suffices :
    Agent.Scope.Answers sample (fun r => (receipt r, r.assisted)) autonomous :=
  ⟨fun pair => pair.1.1 && !pair.2, fun _ _ => rfl⟩

theorem empty_is_not_success (q : Run → Bool) :
    assess q [] = .inconsistent := (inconsistent_iff ..).mpr rfl

/-- A cleared list may have been withdrawn, or actually processed. -/
theorem empty_inbox_does_not_measure_service :
    Human.Attention.Accounted 6 6 6 0 ∧ Human.Attention.Accounted 6 6 0 0 := by
  constructor <;> rw [Human.Attention.range_iff] <;> decide

end Unattended.Scope

#print axioms Unattended.Scope.for_write
#print axioms Unattended.Scope.for_delivery
#print axioms Unattended.Scope.for_autonomy
#print axioms Unattended.Scope.each_retained_has_contrast
#print axioms Unattended.Scope.delivery_does_not_identify_autonomy
#print axioms Unattended.Scope.adding_provenance_suffices
#print axioms Unattended.Scope.empty_is_not_success
#print axioms Unattended.Scope.empty_inbox_does_not_measure_service
