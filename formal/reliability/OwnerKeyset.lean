import Std

namespace SvcWorkflow.Reliability.OwnerKeyset

/- Keys are order-preserving ranks in a fixed finite UUID universe. Candidate
   membership may change between passes; the tracked target remains present.
   Each nondecreasing list is one SQL read before keyset/limit; duplicates are
   allowed. The initial read and optional wrap read are independent samples,
   not one snapshot. -/

def after (cursor : Option Nat) (key : Nat) : Bool :=
  match cursor with
  | none => true
  | some c => decide (c < key)

def query (limit : Nat) (cursor : Option Nat) (rows : List Nat) : List Nat :=
  (rows.filter (after cursor)).take limit

def wraps (limit : Nat) (cursor : Option Nat) (rows : List Nat) : Prop :=
  query limit cursor rows = [] ∧ cursor ≠ none

instance (limit : Nat) (cursor : Option Nat) (rows : List Nat) :
    Decidable (wraps limit cursor rows) := inferInstanceAs (Decidable (_ ∧ _))

def selected (limit : Nat) (cursor : Option Nat) (rows wrapRows : List Nat) : List Nat :=
  if wraps limit cursor rows then query limit none wrapRows else query limit cursor rows

def advance (limit : Nat) (cursor : Option Nat) (rows wrapRows : List Nat) : Option Nat :=
  (selected limit cursor rows wrapRows).getLast?

def queryCount (limit : Nat) (cursor : Option Nat) (rows : List Nat) : Nat :=
  if wraps limit cursor rows then 2 else 1

def rank (bound target : Nat) (cursor : Option Nat) : Nat :=
  match cursor with
  | none => target + 1
  | some c => if c < target then target - c else bound - c + target + 1

theorem query_without_cursor (limit : Nat) (rows : List Nat) :
    query limit none rows = rows.take limit := by
  change (rows.filter (fun _ => true)).take limit = rows.take limit
  have h : rows.filter (fun _ => true) = rows := List.filter_eq_self.mpr (by
    intro _ _
    rfl)
  rw [h]

theorem query_rows_are_authoritative (limit : Nat) (cursor : Option Nat)
    (rows : List Nat) (key : Nat) (h : key ∈ query limit cursor rows) : key ∈ rows := by
  exact (List.mem_filter.mp (List.mem_of_mem_take h)).1

theorem selected_rows_come_from_one_read (limit : Nat) (cursor : Option Nat)
    (rows wrapRows : List Nat) (key : Nat) (h : key ∈ selected limit cursor rows wrapRows) :
    key ∈ rows ∨ key ∈ wrapRows := by
  unfold selected at h
  split at h
  · exact Or.inr (query_rows_are_authoritative limit none wrapRows key h)
  · exact Or.inl (query_rows_are_authoritative limit cursor rows key h)

theorem selected_page_is_bounded (limit : Nat) (cursor : Option Nat) (rows wrapRows : List Nat) :
    (selected limit cursor rows wrapRows).length ≤ limit := by
  unfold selected
  split <;> exact List.length_take_le _ _

theorem at_most_one_wrap_query (limit : Nat) (cursor : Option Nat) (rows : List Nat) :
    1 ≤ queryCount limit cursor rows ∧ queryCount limit cursor rows ≤ 2 := by
  unfold queryCount
  split <;> omega

theorem empty_start_does_not_wrap (limit : Nat) :
    selected limit none [] [] = [] ∧ advance limit none [] [] = none ∧
    queryCount limit none [] = 1 := by simp [selected, advance, queryCount, wraps, query, after]

theorem empty_tail_wraps_once (limit c : Nat) :
    selected limit (some c) [] [] = [] ∧ advance limit (some c) [] [] = none ∧
    queryCount limit (some c) [] = 2 := by simp [selected, advance, queryCount, wraps, query, after]

theorem prefix_missing_target_is_before_target (limit target key : Nat) (rows : List Nat)
    (sorted : rows.Pairwise (· ≤ ·)) (present : target ∈ rows)
    (missing : target ∉ rows.take limit) (picked : key ∈ rows.take limit) : key < target := by
  have hsplit : target ∈ rows.take limit ++ rows.drop limit := by
    simpa only [List.take_append_drop] using present
  have hdrop : target ∈ rows.drop limit := (List.mem_append.mp hsplit).resolve_left missing
  have le := sorted.rel_of_mem_take_of_mem_drop picked hdrop
  have ne : key ≠ target := by
    intro same
    exact missing (same ▸ picked)
  omega

theorem take_positive_is_nonempty (limit target : Nat) (rows : List Nat)
    (positive : 0 < limit) (present : target ∈ rows) : rows.take limit ≠ [] := by
  intro empty
  rcases List.take_eq_nil_iff.mp empty with zero | nil
  · omega
  · simp [nil] at present

theorem target_present_means_nonempty_page (limit target : Nat) (cursor : Option Nat)
    (rows wrapRows : List Nat) (positive : 0 < limit)
    (present : target ∈ rows) (presentWrap : target ∈ wrapRows) :
    selected limit cursor rows wrapRows ≠ [] := by
  cases cursor with
  | none =>
      simpa [selected, wraps, query_without_cursor] using
        take_positive_is_nonempty limit target rows positive present
  | some c =>
      by_cases empty : query limit (some c) rows = []
      · simpa [selected, wraps, empty, query_without_cursor] using
          take_positive_is_nonempty limit target wrapRows positive presentWrap
      · simp [selected, wraps, empty]

theorem last_selected_key_comes_from_one_read (limit : Nat) (cursor : Option Nat)
    (rows wrapRows : List Nat) (key : Nat)
    (h : advance limit cursor rows wrapRows = some key) : key ∈ rows ∨ key ∈ wrapRows := by
  exact selected_rows_come_from_one_read limit cursor rows wrapRows key (List.mem_of_getLast? h)

theorem rank_is_positive (bound target : Nat) (cursor : Option Nat) :
    0 < rank bound target cursor := by
  cases cursor with
  | none => simp [rank]
  | some c => simp only [rank]; split <;> omega

theorem rank_is_bounded_by_universe (bound target : Nat) (cursor : Option Nat)
    (h : target ≤ bound) : rank bound target cursor ≤ bound + 1 := by
  cases cursor with
  | none => simp [rank]; omega
  | some c => simp only [rank]; split <;> omega

theorem missed_target_strictly_decreases_rank
    (limit bound target : Nat) (cursor : Option Nat) (rows wrapRows : List Nat)
    (positive : 0 < limit) (sorted : rows.Pairwise (· ≤ ·))
    (sortedWrap : wrapRows.Pairwise (· ≤ ·))
    (bounded : ∀ key ∈ rows, key ≤ bound) (boundedWrap : ∀ key ∈ wrapRows, key ≤ bound)
    (present : target ∈ rows) (presentWrap : target ∈ wrapRows)
    (missing : target ∉ selected limit cursor rows wrapRows) :
    rank bound target (advance limit cursor rows wrapRows) < rank bound target cursor := by
  have nonempty := target_present_means_nonempty_page limit target cursor rows wrapRows
    positive present presentWrap
  let key := (selected limit cursor rows wrapRows).getLast nonempty
  have last : advance limit cursor rows wrapRows = some key := List.getLast?_eq_getLast nonempty
  have picked : key ∈ selected limit cursor rows wrapRows := List.getLast_mem nonempty
  have keyBound : key ≤ bound := by
    rcases selected_rows_come_from_one_read limit cursor rows wrapRows key picked with h | h
    · exact bounded key h
    · exact boundedWrap key h
  rw [last]
  cases cursor with
  | none =>
      have page : selected limit none rows wrapRows = rows.take limit := by
        simp [selected, wraps, query_without_cursor]
      have before : key < target := prefix_missing_target_is_before_target
        limit target key rows sorted present (page ▸ missing) (page ▸ picked)
      simp only [rank, if_pos before]
      omega
  | some c =>
      by_cases empty : query limit (some c) rows = []
      · have page : selected limit (some c) rows wrapRows = wrapRows.take limit := by
          simp [selected, wraps, empty, query_without_cursor]
        have before : key < target := prefix_missing_target_is_before_target
          limit target key wrapRows sortedWrap presentWrap (page ▸ missing) (page ▸ picked)
        have notBefore : ¬ c < target := by
          intro hc
          have targetFiltered : target ∈ rows.filter (after (some c)) := by
            simp [List.mem_filter, present, after, hc]
          exact take_positive_is_nonempty limit target (rows.filter (after (some c)))
            positive targetFiltered empty
        simp only [rank, if_pos before, if_neg notBefore]
        omega
      · have page : selected limit (some c) rows wrapRows = query limit (some c) rows := by
          simp [selected, wraps, empty]
        have pickedQuery : key ∈ query limit (some c) rows := page ▸ picked
        have afterCursor : c < key := by
          have h := (List.mem_filter.mp (List.mem_of_mem_take pickedQuery)).2
          simpa [after] using h
        by_cases beforeCursor : c < target
        · have targetFiltered : target ∈ rows.filter (after (some c)) := by
            simp [List.mem_filter, present, after, beforeCursor]
          have missingQuery : target ∉ query limit (some c) rows := page ▸ missing
          have before : key < target := prefix_missing_target_is_before_target
            limit target key (rows.filter (after (some c))) (sorted.filter _)
            targetFiltered missingQuery pickedQuery
          simp only [rank, if_pos beforeCursor, if_pos before]
          omega
        · have notBefore : ¬ key < target := by omega
          simp only [rank, if_neg beforeCursor, if_neg notBefore]
          omega

theorem target_selected_within_initial_rank
    (limit bound target : Nat) (cursors : Nat → Option Nat)
    (candidates wrapCandidates : Nat → List Nat)
    (positive : 0 < limit)
    (sorted : ∀ n, (candidates n).Pairwise (· ≤ ·))
    (sortedWrap : ∀ n, (wrapCandidates n).Pairwise (· ≤ ·))
    (bounded : ∀ n key, key ∈ candidates n → key ≤ bound)
    (boundedWrap : ∀ n key, key ∈ wrapCandidates n → key ≤ bound)
    (present : ∀ n, target ∈ candidates n)
    (presentWrap : ∀ n, target ∈ wrapCandidates n)
    (transition : ∀ n, cursors (n + 1) = advance limit (cursors n) (candidates n) (wrapCandidates n)) :
    ∃ n, n < rank bound target (cursors 0) ∧
      target ∈ selected limit (cursors n) (candidates n) (wrapCandidates n) := by
  classical
  by_cases hit : ∃ n, n < rank bound target (cursors 0) ∧
      target ∈ selected limit (cursors n) (candidates n) (wrapCandidates n)
  · exact hit
  · have missing : ∀ n, n < rank bound target (cursors 0) →
        target ∉ selected limit (cursors n) (candidates n) (wrapCandidates n) := by
      intro n hn hm
      exact hit ⟨n, hn, hm⟩
    have decreases : ∀ n, n ≤ rank bound target (cursors 0) →
        rank bound target (cursors n) + n ≤ rank bound target (cursors 0) := by
      intro n
      induction n with
      | zero => simp
      | succ n ih =>
          intro hn
          have hprev := ih (by omega)
          have hstep := missed_target_strictly_decreases_rank limit bound target
            (cursors n) (candidates n) (wrapCandidates n) positive
            (sorted n) (sortedWrap n) (bounded n) (boundedWrap n) (present n) (presentWrap n)
            (missing n (by omega))
          rw [← transition n] at hstep
          omega
    have hfinal := decreases (rank bound target (cursors 0)) (Nat.le_refl _)
    have hpositive := rank_is_positive bound target (cursors (rank bound target (cursors 0)))
    omega

theorem target_selected_within_finite_universe
    (limit bound target : Nat) (cursors : Nat → Option Nat)
    (candidates wrapCandidates : Nat → List Nat)
    (positive : 0 < limit)
    (sorted : ∀ n, (candidates n).Pairwise (· ≤ ·))
    (sortedWrap : ∀ n, (wrapCandidates n).Pairwise (· ≤ ·))
    (bounded : ∀ n key, key ∈ candidates n → key ≤ bound)
    (boundedWrap : ∀ n key, key ∈ wrapCandidates n → key ≤ bound)
    (present : ∀ n, target ∈ candidates n)
    (presentWrap : ∀ n, target ∈ wrapCandidates n)
    (transition : ∀ n, cursors (n + 1) = advance limit (cursors n) (candidates n) (wrapCandidates n)) :
    ∃ n, n ≤ bound ∧ target ∈ selected limit (cursors n) (candidates n) (wrapCandidates n) := by
  obtain ⟨n, hn, hmem⟩ := target_selected_within_initial_rank limit bound target
    cursors candidates wrapCandidates positive sorted sortedWrap bounded boundedWrap present presentWrap transition
  have hr := rank_is_bounded_by_universe bound target (cursors 0) (bounded 0 target (present 0))
  exact ⟨n, by omega, hmem⟩

theorem failed_prefix_progress_vector :
    advance 64 none (List.range' 1 65) (List.range' 1 65) = some 64 ∧
    selected 64 (some 64) (List.range' 1 65) (List.range' 1 65) = [65] := by decide

theorem low_key_insertion_is_seen_on_wrap_vector :
    selected 64 (some 65) [1, 66] [1] = [66] ∧
    selected 64 (some 66) [1, 66] [1] = [1] ∧
    queryCount 64 (some 66) [1, 66] = 2 := by decide

theorem wrap_uses_an_independent_second_read_vector :
    selected 64 (some 66) [1, 66] [1, 2, 3] = [1, 2, 3] ∧
    advance 64 (some 66) [1, 66] [1, 2, 3] = some 3 := by decide

def resetEveryPass (_ : Nat) : List Nat :=
  selected 64 none (List.range' 1 65) (List.range' 1 65)

theorem restart_every_pass_can_starve_the_tail : ∀ n, 65 ∉ resetEveryPass n := by
  intro n
  simp only [resetEveryPass]
  decide

end SvcWorkflow.Reliability.OwnerKeyset
