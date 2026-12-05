import FiveState

namespace Proposed.FiveState

/-- Each key names one original business task. Several execution instances can belong to it. -/
def inKind {ι : Type} (roster : List ι) (classify : ι → Kind) (k : Kind) : Nat :=
  roster.countP (fun id => decide (classify id = k))

theorem five_counts_sum {ι : Type} (roster : List ι) (f : ι → Kind) :
    inKind roster f .inProgress + inKind roster f .waitingHuman +
    inKind roster f .completed + inKind roster f .deferred + inKind roster f .cancelled =
    roster.length := by
  induction roster with
  | nil => simp [inKind]
  | cons id ids ih =>
    unfold inKind at *
    cases h : f id <;> simp [List.countP_cons, h] <;> omega

theorem unique_kind {ι : Type} (f : ι → Kind) (id : ι) (a b : Kind)
    (ha : f id = a) (hb : f id = b) : a = b := ha.symm.trans hb

theorem counts_for_sixty {ι : Type} (roster : List ι) (f : ι → Kind)
    (h : roster.length = 60) :
    inKind roster f .inProgress + inKind roster f .waitingHuman +
    inKind roster f .completed + inKind roster f .deferred + inKind roster f .cancelled = 60 :=
  (five_counts_sum roster f).trans h

/-- The roster comes from the original intake ledger independently of the report under test.
    Unknown or unverifiable rows cannot establish this relation. -/
def Faithful {ι : Type} (roster : List ι) (f : ι → Kind) (rows : List (ι × Kind)) : Prop :=
  roster.Nodup ∧ (rows.map Prod.fst).Perm roster ∧ ∀ row ∈ rows, row.2 = f row.1

theorem faithful_includes_original {ι : Type} {roster : List ι} {f : ι → Kind}
    {rows : List (ι × Kind)} (ok : Faithful roster f rows) {id : ι} (h : id ∈ roster) :
    (id, f id) ∈ rows := by
  have hm : id ∈ rows.map Prod.fst := ok.2.1.mem_iff.mpr h
  obtain ⟨⟨i, k⟩, hr, heq⟩ := List.mem_map.mp hm
  change i = id at heq
  subst i
  have hk : k = f id := ok.2.2 _ hr
  simpa [hk] using hr

theorem faithful_has_unique_ids {ι : Type} {roster : List ι} {f : ι → Kind}
    {rows : List (ι × Kind)} (ok : Faithful roster f rows) : (rows.map Prod.fst).Nodup :=
  ok.2.1.nodup_iff.mpr ok.1

theorem rows_match_original_statuses {ι : Type} {roster : List ι} {f : ι → Kind}
    {rows : List (ι × Kind)} (ok : Faithful roster f rows) :
    rows.Perm (roster.map (fun i => (i, f i))) := by
  have perm := ok.2.1.map (fun i => (i, f i))
  rw [List.map_map] at perm
  have same : rows.map ((fun i => (i, f i)) ∘ Prod.fst) = rows := by
    calc
      _ = rows.map id := by
        apply List.map_congr_left
        intro ⟨i, k⟩ member
        have h : k = f i := ok.2.2 _ member
        simp [Function.comp_def, h]
      _ = rows := List.map_id _
  rwa [same] at perm

theorem sixty_verified_rows {ι : Type} {roster : List ι} {f : ι → Kind} {rows : List (ι × Kind)}
    (ok : Faithful roster f rows) (total : roster.length = 60) :
    inKind rows Prod.snd .inProgress + inKind rows Prod.snd .waitingHuman +
    inKind rows Prod.snd .completed + inKind rows Prod.snd .deferred + inKind rows Prod.snd .cancelled = 60 := by
  apply counts_for_sixty
  simpa using ok.2.1.length_eq.trans total

theorem report_cannot_omit_original {ι : Type} {roster : List ι} {f : ι → Kind}
    {rows : List (ι × Kind)} {id : ι} (member : id ∈ roster) (absent : id ∉ rows.map Prod.fst) :
    ¬ Faithful roster f rows := fun ok => absent (ok.2.1.mem_iff.mpr member)

theorem report_cannot_invent_status {ι : Type} {roster : List ι} {f : ι → Kind}
    {rows : List (ι × Kind)} {id : ι} {k : Kind} (occurs : (id, k) ∈ rows) (wrong : k ≠ f id) :
    ¬ Faithful roster f rows := fun ok => wrong (ok.2.2 _ occurs)

theorem canonical_report_is_faithful {ι : Type} (roster : List ι) (f : ι → Kind)
    (h : roster.Nodup) : Faithful roster f (roster.map (fun i => (i, f i))) := by
  refine ⟨h, ?_, ?_⟩
  · simp [List.map_map, Function.comp_def]
  · intro row member
    obtain ⟨i, _, rfl⟩ := List.mem_map.mp member
    rfl

/-- Validate full frozen task bindings before reducing the report to IDs and counts. -/
def PreservesRegister (registered : List Task) (actual : List State) : Prop :=
  (registered.map Task.id).Nodup ∧ (actual.map State.task).Perm registered

theorem same_id_substitution_breaks_register {registered : List Task} {actual : List State}
    {row : State} (present : row ∈ actual) (unregistered : row.task ∉ registered) :
    ¬ PreservesRegister registered actual := by
  intro ok
  exact unregistered (ok.2.mem_iff.mp (List.mem_map.mpr ⟨row, present, rfl⟩))

theorem all_traces_preserve_register (registered : List Task) (e : Evidence)
    (history : Task → List Event) (distinct : (registered.map Task.id).Nodup) :
    PreservesRegister registered (registered.map fun t => run e (initial t) (history t)) := by
  refine ⟨distinct, ?_⟩
  simp [List.map_map, Function.comp_def, task_identity_stable]

/-- Classify the actual result of a separate event history for each original key. -/
theorem census_after_traces {ι : Type} (roster : List ι) (e : Evidence) (s : ι → State)
    (events : ι → List Event) :
    let f := fun i => (run e (s i) (events i)).phase.kind
    inKind roster f .inProgress + inKind roster f .waitingHuman + inKind roster f .completed +
    inKind roster f .deferred + inKind roster f .cancelled = roster.length :=
  five_counts_sum roster _

/-- Read IDs from the resulting task states themselves, including archived states.
    An original's canonical definition and event history are looked up by its own key. -/
theorem original_ids_survive_all_histories (roster : List Nat) (e : Evidence)
    (tasks : Nat → Task) (history : Nat → List Event) (distinct : roster.Nodup)
    (binding : ∀ i ∈ roster, (tasks i).id = i) :
    let result := fun i => run e (initial (tasks i)) (history i)
    Faithful roster (fun i => (result i).phase.kind)
      (roster.map fun i => ((result i).task.id, (result i).phase.kind)) := by
  dsimp only
  have rows : (roster.map fun i =>
      ((run e (initial (tasks i)) (history i)).task.id, (run e (initial (tasks i)) (history i)).phase.kind)) =
      (roster.map fun i => (i, (run e (initial (tasks i)) (history i)).phase.kind)) := by
    apply List.map_congr_left
    intro i hi
    rw [task_identity_stable, binding i hi]
  rw [rows]
  exact canonical_report_is_faithful _ _ distinct

/-- A queue can retain two rows and still lose an original if it substitutes a different ID. -/
example : ¬ Faithful [1, 2] (fun _ : Nat => .inProgress)
    [(1, .inProgress), (3, .inProgress)] := by
  apply report_cannot_omit_original (id := 2) <;> decide

end Proposed.FiveState
