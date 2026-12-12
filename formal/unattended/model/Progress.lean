import Agent.Stopping
import Agent.Selection
import Agent.Protocol

/- The adviser can always abstain, repeat an old proposal, or be wrong.
   A check is a bounded isolated trial followed by an independent test. No
   opaque external effect is retried by this search procedure. -/
set_option autoImplicit false
namespace Unattended.Search

structure Job where
  goal : Nat
  choices : List Nat
  deriving Repr, DecidableEq

abbrev Check := Nat → Nat → Bool
abbrev Advice := Option Nat
abbrev Queue := List Job

def eligible (check : Check) (job : Job) (choice : Nat) : Bool :=
  decide (choice ∈ job.choices) && check job.goal choice

def proposed (check : Check) (job : Job) (hint : Advice) : Bool :=
  hint.any (eligible check job)

def hit (check : Check) (job : Job) (hint : Advice) : Bool :=
  proposed check job hint || job.choices.head?.any (check job.goal)

/-- An unsuccessful trial consumes one position in the independently
    maintained frontier, even when the advice never changes. -/
def tick (check : Check) (hint : Advice) : Queue → Queue
  | [] => []
  | j :: js =>
      if hit check j hint then js else {j with choices := j.choices.drop 1} :: js

def Covered (check : Check) (q : Queue) : Prop :=
  ∀ j ∈ q, ∃ c ∈ j.choices, check j.goal c = true

def rank : Queue → Nat
  | [] => 0
  | j :: js => j.choices.length + rank js

theorem hit_witness (check : Check) (j : Job) (hint : Advice)
    (ok : hit check j hint = true) : ∃ c ∈ j.choices, check j.goal c = true := by
  simp only [hit, Bool.or_eq_true] at ok
  rcases ok with yes | yes
  · cases hint with
    | none => simp [proposed] at yes
    | some c =>
      refine ⟨c, ?_⟩
      simpa [proposed, eligible] using yes
  · cases h : j.choices with
    | nil => simp [h] at yes
    | cons x xs => exact ⟨x, by simp, by simpa [h] using yes⟩

/-- Even a perfect adviser cannot return an accepted choice absent from the
    inventory. Reusing T13, pick legality is a property of the controller. -/
theorem chosen_requires_coverage (check : Check) (candidates : Nat → List Nat)
    (judge : Agent.Selection.Judge Nat Nat) (goal : Nat) :
    Agent.Selection.hit check candidates judge goal = true →
    Agent.Selection.covered check candidates goal = true :=
  Agent.Selection.hit_covered check candidates judge goal

theorem sound_completion (check real : Check) (j : Job) (hint : Advice)
    (sound : ∀ g c, check g c = true → real g c = true)
    (ok : hit check j hint = true) : ∃ c ∈ j.choices, real j.goal c = true := by
  obtain ⟨c, allowed, yes⟩ := hit_witness check j hint ok
  exact ⟨c, allowed, sound _ _ yes⟩

theorem tick_progress (check : Check) (hint : Advice) (q : Queue)
    (cv : Covered check q) (hne : q ≠ []) :
    Covered check (tick check hint q) ∧ rank (tick check hint q) < rank q := by
  cases q with
  | nil => contradiction
  | cons j js =>
    have rest : Covered check js := fun k hk => cv k (List.mem_cons_of_mem _ hk)
    obtain ⟨c, hc, good⟩ := cv j (by simp)
    cases j with
    | mk g opts =>
      cases opts with
      | nil => simp at hc
      | cons x xs =>
        simp only [tick, rank, List.length_cons]
        split
        · exact ⟨rest, by omega⟩
        · rename_i miss
          have rejected : check g x = false := by
            simpa [hit] using (fun h : check g x = true => miss (by simp [hit, h]))
          have mem : c ∈ xs := by
            simp at hc
            rcases hc with eq | mem
            · subst c; simp [rejected] at good
            · exact mem
          constructor
          · intro k hk
            simp only [List.mem_cons] at hk
            rcases hk with rfl | hk
            · exact ⟨c, mem, good⟩
            · exact rest k hk
          · simp [rank]

variable {check : Check} {x : Nat → Queue}

/-- Restarts may lose arbitrary uncommitted work but cannot undo a committed
    cursor. Fairness promises invocations, not that a trial succeeds. -/
def Persists (check : Check) (x : Nat → Queue) : Prop :=
  ∀ t, x (t+1) = x t ∨ ∃ h, x (t+1) = tick check h (x t)

def Scheduled (check : Check) (x : Nat → Queue) (gap : Nat) : Prop :=
  ∀ t, x t ≠ [] → ∃ k, t ≤ k ∧ k < t + gap ∧ ∃ h, x (k+1) = tick check h (x k)

theorem preserved (cv : Covered check (x 0)) (p : Persists check x) (t : Nat) :
    Covered check (x t) := by
  induction t with
  | zero => exact cv
  | succ t ih =>
    rcases p t with stay | ⟨h, step⟩
    · rwa [stay]
    · rw [step]
      by_cases empty : x t = []
      · simp [empty, tick, Covered]
      · exact (tick_progress check h (x t) ih empty).1

theorem nonincreasing (cv : Covered check (x 0)) (p : Persists check x)
    (i j : Nat) (le : i ≤ j) : rank (x j) ≤ rank (x i) := by
  induction le with
  | refl => exact Nat.le_refl _
  | step le ih =>
    rename_i t
    rcases p t with stay | ⟨h, step⟩
    · rwa [stay]
    · rw [step]
      by_cases empty : x t = []
      · simp [empty, tick, rank]
      · exact Nat.le_trans (Nat.le_of_lt (tick_progress check h _ (preserved cv p t) empty).2) ih

theorem bounded (cv : Covered check (x 0)) (p : Persists check x)
    (gap : Nat) (fair : Scheduled check x gap) :
    Agent.Stopping.BoundedDrop (fun t => rank (x t)) gap := by
  intro t pos
  have ne : x t ≠ [] := by intro e; simp [e, rank] at pos
  obtain ⟨k, low, high, h, step⟩ := fair t ne
  refine ⟨k+1, by omega, by omega, ?_⟩
  change rank (x (k+1)) < rank (x t)
  rw [step]
  by_cases empty : x k = []
  · simpa [empty, tick, rank] using pos
  · exact Nat.lt_of_lt_of_le (tick_progress check h _ (preserved cv p k) empty).2
      (nonincreasing cv p t k low)

theorem finishes (cv : Covered check (x 0)) (p : Persists check x)
    (gap : Nat) (fair : Scheduled check x gap) (budget : Nat)
    (funded : rank (x 0) * gap ≤ budget) :
    ∃ t, t ≤ budget ∧ x t = [] := by
  obtain ⟨t, time, zero⟩ := Agent.Stopping.deadline _ _ (bounded cv p gap fair) budget funded
  refine ⟨t, time, ?_⟩
  by_cases empty : x t = []
  · exact empty
  · have smaller := (tick_progress check none _ (preserved cv p t) empty).2
    omega

def second : Check := fun _ a => decide (a = 2)
def queue : Queue := [⟨9, [1, 2]⟩]

theorem weak_recover_and_reset_failure :
    tick second (some 1) queue ≠ [] ∧
    tick second (some 1) (tick second (some 1) queue) = [] ∧
    tick second (some 2) queue = [] ∧
    ¬ Scheduled second (fun _ => queue) 1 := by
  refine ⟨by decide, by decide, by decide, ?_⟩
  intro runs
  obtain ⟨k, _, _, h, same⟩ := runs 0 (by decide)
  have cv : Covered second queue := by
    intro j hj
    simp [queue] at hj
    subst j
    exact ⟨2, by simp, rfl⟩
  have drop := (tick_progress second h queue cv (by decide)).2
  rw [← same] at drop
  exact Nat.lt_irrefl _ drop

theorem missing_choice_stalls (hint : Advice) :
    tick second hint [⟨9, []⟩] = [⟨9, []⟩] := by
  cases hint <;> simp [tick, hit, proposed, eligible]

theorem false_positive_breaks_delivery :
    tick (fun _ _ => true) none [⟨9, [1]⟩] = [] ∧ second 9 1 = false := by decide

end Unattended.Search
