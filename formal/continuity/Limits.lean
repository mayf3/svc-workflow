import Std

/-!
  Limits of recovery from partial observations. All populations, counters and
  identities are mathematical parameters. No theorem confers live authority.
-/
set_option autoImplicit false

namespace Obligation.Limits

/-- A decision cannot recover a distinction lost by its observation. -/
theorem indistinguishable {S T : Type} (view : S → T) (p : S → Prop)
    (a b : S) (h : view a = view b) (ha : p a) (hb : ¬ p b) :
    ¬ ∃ decideFrom : T → Prop, ∀ s, decideFrom (view s) ↔ p s := by
  rintro ⟨f, hf⟩
  have hfa := (hf a).2 ha
  rw [h] at hfa
  exact hb ((hf b).1 hfa)

/-- Hot includes any contiguous eviction watermark the old reader knows.
    Sparse is the independent archive's maximum issued generation. -/
structure Index where
  hot : Nat
  sparse : Nat

def high (i : Index) := max i.hot i.sparse

theorem old_reader_exact (i : Index) : i.hot = high i ↔ i.sparse ≤ i.hot := by
  unfold high
  omega

theorem next_safe_iff (i : Index) (seen : Nat) :
    high i < seen + 1 ↔ i.hot ≤ seen ∧ i.sparse ≤ seen := by
  unfold high
  omega

theorem archive_loss :
    ¬ ∃ f : Nat → Prop, ∀ i : Index, f i.hot ↔ high i < 2 := by
  exact indistinguishable Index.hot (fun i => high i < 2)
    ⟨1,0⟩ ⟨1,2⟩ rfl (by decide) (by decide)

theorem no_regression {r : Nat → Nat} (step : ∀ n, r n ≤ r (n+1)) :
    ∀ m n, m ≤ n → r m ≤ r n := by
  intro m n h
  induction h with
  | refl => exact Nat.le_refl _
  | step _ ih => exact Nat.le_trans ih (step _)

structure Archived where
  stored : Index
  settled : Bool
  readable : Bool

def current (a : Archived) := high a.stored

theorem watermark_not_termination :
    ¬ ∃ f : Nat → Prop, ∀ a : Archived, f (current a) ↔ a.settled = true := by
  exact indistinguishable current (fun a => a.settled = true)
    ⟨⟨1,2⟩,true,false⟩ ⟨⟨1,2⟩,false,false⟩ rfl rfl (by decide)

theorem rollback_not_reentry :
    ∃ a : Archived, a.stored.hot < current a ∧ current a = 2 ∧
      a.settled = true ∧ a.readable = false :=
  ⟨⟨⟨1,2⟩,true,false⟩, by decide⟩

/-- Two slots are each served once every two checks. -/
def visit (tick : Nat) := tick % 2
def feasible (tick candidate : Nat) := candidate < 2 ∧ candidate ≠ visit tick

theorem fair_rotation (t i : Nat) (hi : i < 2) :
    ∃ n, t ≤ n ∧ n < t+2 ∧ visit n = i := by
  unfold visit
  by_cases h : t % 2 = i
  · exact ⟨t, by omega⟩
  · exact ⟨t+1, by omega⟩

theorem always_a_choice (t : Nat) : ∃ i, feasible t i := by
  exact ⟨1 - visit t, by unfold feasible visit; omega⟩

theorem fair_miss : ∀ t, ¬ feasible t (visit t) := fun _ h => h.2 rfl

theorem rotating_miss_forever :
    (∀ t, ∃ i, feasible t i) ∧
    (∀ t i, i < 2 → ∃ n, t ≤ n ∧ n < t+2 ∧ visit n = i) ∧
    ¬ ∃ t, feasible t (visit t) :=
  ⟨always_a_choice, fair_rotation, fun ⟨t,h⟩ => fair_miss t h⟩

theorem stable_window {A : Type} (pick : Nat → A) (ok : Nat → A → Prop)
    (t w cost : Nat) (a : A)
    (coverage : ∃ n, t ≤ n ∧ n < t+w ∧ pick n = a)
    (stable : ∀ j, t ≤ j → j < t+w+cost → ok j a) :
    ∃ n, t ≤ n ∧ n < t+w ∧ ∀ j, n ≤ j → j ≤ n+cost → ok j (pick n) := by
  obtain ⟨n,l,u,e⟩ := coverage
  exact ⟨n,l,u,fun j q r => by rw [e]; exact stable j (by omega) (by omega)⟩

/-- The HR projection cannot witness absence in the entire business population. -/
structure Population where
  activeAgent : Nat
  activeHuman : Nat
  alreadyDelivered : Nat
  unknownEffects : Nat

def clearToCheck (s : Population) :=
  s.activeAgent + s.activeHuman + s.alreadyDelivered + s.unknownEffects = 0

theorem hr_empty_not_complete :
    ¬ ∃ f : Nat → Prop, ∀ s : Population, f s.activeAgent ↔ clearToCheck s := by
  exact indistinguishable Population.activeAgent clearToCheck
    ⟨0,0,0,0⟩ ⟨0,1,0,0⟩ rfl (by unfold clearToCheck; decide)
      (by unfold clearToCheck; decide)

theorem absence_iff (s : Population) : clearToCheck s ↔
    s.activeAgent = 0 ∧ s.activeHuman = 0 ∧
    s.alreadyDelivered = 0 ∧ s.unknownEffects = 0 := by
  unfold clearToCheck
  omega

/-- Linearization at the write, assuming every producer uses this same key. -/
def createIfAbsent (count : Nat) := if count = 0 then 1 else count

theorem serial_idempotent (n : Nat) :
    createIfAbsent (createIfAbsent n) = createIfAbsent n := by
  unfold createIfAbsent
  split <;> simp_all

theorem split_read_duplicate : createIfAbsent 0 + createIfAbsent 0 ≠
    createIfAbsent (createIfAbsent 0) := by decide

structure Pin where
  repository : Nat
  commitId : Nat
  path : Nat
  deriving DecidableEq

/-- A nonempty declaration still may not resolve at the declared revision. -/
theorem same_path_different_revision :
    ∃ table : Pin → Option Nat, ∃ old new : Pin,
    old.path = new.path ∧ old.path ≠ 0 ∧ old.repository = new.repository ∧
    table old = none ∧ table new = some 3 := by
  exact ⟨fun p => if p.commitId = 2 then some 3 else none,
         ⟨1,1,1⟩,⟨1,2,1⟩,rfl,by decide,rfl,rfl,rfl⟩

theorem declaration_not_object :
    ¬ ∃ f : Pin → Prop, ∀ s : Pin × Option Nat, f s.1 ↔ s.2.isSome = true := by
  exact indistinguishable Prod.fst (fun s : Pin × Option Nat => s.2.isSome = true)
    (⟨1,2,3⟩,some 3) (⟨1,2,3⟩,none) rfl rfl (by decide)

/-- Even a retry in the same chain is a different occurrence. -/
structure Run where
  job : Nat
  revision : Nat
  occurrence : Nat
  runId : Nat
  request : Nat
  payload : Nat
  parentOrSlot : Nat
  deriving DecidableEq

def expected : Run := ⟨1,2,3,4,5,6,7⟩

theorem job_payload_not_run :
    ¬ ∃ f : Nat × Nat → Prop, ∀ s : Run,
      f (s.job,s.payload) ↔ s = expected := by
  apply indistinguishable (fun s : Run => (s.job,s.payload))
    (fun s => s = expected) expected { expected with occurrence := 8 }
  · rfl
  · rfl
  · decide

theorem succeeded_not_delivered :
    ¬ ∃ f : Run × Bool → Prop, ∀ s : (Run × Bool) × Bool,
       f s.1 ↔ s.2 = true := by
  exact indistinguishable Prod.fst (fun s : (Run × Bool) × Bool => s.2 = true)
    ((expected,true),true) ((expected,true),false) rfl rfl (by decide)

structure Seal where
  original : Nat
  highWater : Nat
  spent : Nat
  active : Nat
  serial : Nat
  debt : Nat
  deriving DecidableEq

/-- Anchoring the active bundle alone cannot detect a rolled-back ledger. -/
theorem active_aba :
    ¬ ∃ f : Nat → Prop, ∀ s : Seal, f s.active ↔ s.spent < 1 := by
  exact indistinguishable Seal.active (fun s => s.spent < 1)
    ⟨7,2,0,0,1,4⟩ ⟨7,3,1,0,3,4⟩ rfl (by decide) (by decide)

def replace (s : Seal) (item : Nat) : Seal :=
  {s with serial := s.serial + 1, active := item, spent := s.spent + 1}

def revertTo (s : Seal) (previous : Nat) : Seal :=
  {s with serial := s.serial + 1, active := previous}

theorem restore_keeps_debt (s : Seal) (item : Nat) :
    let t := revertTo (replace s item) s.active
    t.original = s.original ∧ t.active = s.active ∧ t.spent = s.spent+1 ∧
      t.highWater = s.highWater ∧ t.debt = s.debt ∧ t.serial = s.serial+2 ∧ t ≠ s := by
  dsimp [replace,revertTo]
  refine ⟨rfl,rfl,rfl,rfl,rfl,rfl,?_⟩
  intro h
  have e := congrArg Seal.serial h
  simp at e
  omega

end Obligation.Limits
