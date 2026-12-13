import Strategy

set_option autoImplicit false
namespace Ranking
open Strategy
variable {S A : Type} (g : Game S A) (rank : S → Nat)

/-- A certificate over *all* possible returned outcomes, using a single
    lawful action at each nonterminal observation. -/
def decreases : Prop :=
  ∀ s, g.done s = false → ∃ a, valid g s a ∧ ∀ t ∈ g.after s a, rank t < rank s

theorem bounded (h : decreases g rank) (n : Nat) (s : S) (limit : rank s ≤ n) :
    win g n s := by
  induction n generalizing s with
  | zero =>
    cases e : g.done s with
    | true => exact e
    | false =>
      obtain ⟨a,v,p⟩ := h s e
      obtain ⟨t,mem⟩ := List.exists_mem_of_ne_nil _ v.2
      have := p t mem
      omega
  | succ n ih =>
    rw [win]
    cases e : g.done s with
    | true => exact Or.inl rfl
    | false =>
      obtain ⟨a,v,p⟩ := h s e
      refine Or.inr ⟨a,v,?_⟩
      intro t ht
      have := p t ht
      exact ih t (by omega)

/-- To prove a matching lower bound it suffices that every action can
    produce one slow outcome. It is not necessary that all of them do. -/
def slow : Prop :=
  (∀ s, g.done s = true → rank s = 0) ∧
    ∀ s a, valid g s a → ∃ t ∈ g.after s a, rank s ≤ rank t + 1

theorem necessary (lo : slow g rank) (n : Nat) (s : S) (h : win g n s) :
    rank s ≤ n := by
  induction n generalizing s with
  | zero => exact Nat.le_of_eq (lo.1 s h)
  | succ n ih =>
    rw [win] at h
    rcases h with hd|⟨a,v,p⟩
    · rw [lo.1 s hd]
      exact Nat.zero_le _
    · obtain ⟨t,mem,lower⟩ := lo.2 s a v
      exact Nat.le_trans lower (Nat.succ_le_succ (ih t (p t mem)))

theorem exactBudget (h : decreases g rank) (lo : slow g rank)
    (n : Nat) (s : S) : (∃ p, follows g p n s) ↔ rank s ≤ n := by
  rw [← realizable, solve_iff]
  exact ⟨necessary g rank lo n s,bounded g rank h n s⟩

/-- A real clock bound additionally needs a bound on each charged
    transition, including all waits, restarts and observation time. -/
theorem elapsed (clock : Nat → Nat) (n cap : Nat)
    (step : ∀ i, i < n → clock (i+1) ≤ clock i + cap) :
    clock n ≤ clock 0 + n * cap := by
  induction n with
  | zero => simp
  | succ n ih =>
    have prev := ih fun i l => step i (by omega)
    have last := step n (Nat.lt_succ_self _)
    rw [Nat.succ_mul]
    omega

end Ranking
