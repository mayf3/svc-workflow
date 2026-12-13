import Std

/- The old engine can discard, reorder, or duplicate a projection. None
   of these operators can introduce a case absent from every flat lens.
   This argument does not rely on counting the engine configurations. -/
set_option autoImplicit false
namespace Development

variable {R K : Type}

def preserves (key : R → Option K) (source out : List R) : Prop :=
  ∀ b ∈ out, ∃ a ∈ source, key b = key a

theorem through (key : R → Option K) {s t u : List R}
    (p : preserves key s t) (q : preserves key t u) : preserves key s u := by
  intro x hx
  obtain ⟨y,hy,e⟩ := q x hx
  obtain ⟨z,hz,d⟩ := p y hy
  exact ⟨z,hz,e.trans d⟩

theorem subset (key : R → Option K) {s t : List R}
    (sub : ∀ x ∈ t, x ∈ s) : preserves key s t :=
  fun x hx => ⟨x,sub x hx,rfl⟩

theorem filterKeys (key : R → Option K) (xs : List R) (ok : R → Bool) :
    preserves key xs (xs.filter ok) :=
  subset key (fun _ h => (List.mem_filter.mp h).1)

theorem outside (key : R → Option K) (s : List R)
    (missing : ∀ x ∈ s, key x = none) (goal : List R)
    (witness : ∃ y ∈ goal, ∃ k, key y = some k) :
    ∀ out, preserves key s out → out ≠ goal := by
  obtain ⟨y,hy,k,hk⟩ := witness
  intro out h equal
  subst out
  obtain ⟨z,hz,e⟩ := h y hy
  rw [hk,missing z hz] at e
  contradiction

theorem allPrograms {P : Type} (key : R → Option K) (xs : List R)
    (catalog : List P) (project : P → R → R) (run : P → List R → List R)
    (noneOf : ∀ p ∈ catalog, ∀ x ∈ xs, key (project p x) = none)
    (keep : ∀ p ∈ catalog, preserves key (xs.map (project p)) (run p xs))
    (goal : List R) (nonempty : ∃ y ∈ goal, ∃ k, key y = some k) :
    ∀ p ∈ catalog, run p xs ≠ goal := by
  intro p hp
  apply outside key (xs.map (project p)) _ goal nonempty _ (keep p hp)
  intro a ha
  obtain ⟨x,hx,rfl⟩ := List.mem_map.mp ha
  exact noneOf p hp x hx

/- In an empty-goal control, failure of the lenses alone is insufficient. -/
theorem emptyControl (key : R → Option K) (xs : List R) :
    preserves key xs [] := by simp [preserves]

/- A new representation is useful if decoding commutes with the old
   consumer on all actual rows. Tests do not establish this for an
   unrestricted model program. We restrict the source to projections. -/
theorem roundtrip {X Y : Type} (encode : X → Y) (decode : Y → X)
    (input : List X) (ok : ∀ x ∈ input, decode (encode x) = x) :
    (input.map encode).map decode = input := by
  induction input with
  | nil => rfl
  | cons x xs ih =>
    simp only [List.map_cons]
    rw [ok x (by simp), ih (by intro t ht; exact ok t (by simp [ht]))]

theorem restores {X Y A : Type} (encode : X → Y) (decode : Y → X)
    (input : List X) (consume : List X → A) (ok : ∀ x ∈ input, decode (encode x) = x) :
    consume ((input.map encode).map decode) = consume input :=
  congrArg consume (roundtrip encode decode input ok)

/- Weak proposer: the trusted judge, not generation, controls acceptance. -/
def select {C : Type} (judge : C → Bool) : List C → Option C
  | [] => none
  | x :: xs => if judge x then some x else select judge xs

variable {C : Type} (judge : C → Bool)

theorem checked {x : C} (xs : List C) (ok : select judge xs = some x) :
    x ∈ xs ∧ judge x = true := by
  induction xs with
  | nil => simp [select] at ok
  | cons y ys ih =>
    by_cases h : judge y = true
    · simp [select,h] at ok
      subst y
      exact ⟨by simp,h⟩
    · have hd := ih (by simpa [select,h] using ok)
      exact ⟨List.mem_cons_of_mem _ hd.1,hd.2⟩

theorem exhausted (xs : List C) :
    select judge xs = none ↔ ∀ x ∈ xs, judge x = false := by
  induction xs with
  | nil => simp [select]
  | cons y ys ih =>
    cases h : judge y <;> simp [select,h,ih]

theorem weak (bad : C) (h : judge bad = false) (fuel : Nat) :
    select judge (List.replicate fuel bad) = none := by
  apply (exhausted judge _).mpr
  intro x hx
  have e := (List.mem_replicate.mp hx).2
  exact e.symm ▸ h

theorem enough (xs : List C) (h : ∃ x ∈ xs, judge x = true) :
    ∃ x ∈ xs, select judge xs = some x ∧ judge x = true := by
  match he : select judge xs with
  | some x =>
    have p := checked judge xs he
    exact ⟨x,p.1,rfl,p.2⟩
  | none =>
    obtain ⟨y,hy,hd⟩ := h
    have k := (exhausted judge xs).mp he y hy
    simp [hd] at k

end Development
