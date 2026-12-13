import Std

/- States carry all information that the acting side may actually use,
   including durable evidence, the remaining budget and any relevant history.
   The action list contains only jointly authorized options without the
   initiator. The result relation must cover every permitted outcome.
   A stalled or crashed call must be modelled, never just left out. -/
set_option autoImplicit false
namespace Strategy

structure Game (S A : Type) where
  done : S → Bool
  choices : S → List A
  after : S → A → List S

variable {S A : Type} (g : Game S A)

def valid (s : S) (a : A) : Prop :=
  a ∈ g.choices s ∧ g.after s a ≠ []

def win : Nat → S → Prop
  | 0, s => g.done s = true
  | n+1, s => g.done s = true ∨
      ∃ a, valid g s a ∧ ∀ t ∈ g.after s a, win n t

abbrev Policy (S A : Type) := Nat → S → Option A

/-- The choice must be made before seeing the next outcome. -/
def follows (p : Policy S A) : Nat → S → Prop
  | 0, s => g.done s = true
  | n+1, s => g.done s = true ∨
      ∃ a, p (n+1) s = some a ∧ valid g s a ∧ ∀ t ∈ g.after s a, follows p n t

def good (rest : S → Bool) (s : S) (a : A) : Bool :=
  !(g.after s a).isEmpty && (g.after s a).all rest

def solve : Nat → S → Bool
  | 0, s => g.done s
  | n+1, s => g.done s || (g.choices s).any (good g (solve n) s)

def choose : Policy S A
  | 0, _ => none
  | n+1, s => if g.done s then none else
      (g.choices s).find? (good g (solve g n) s)

theorem good_iff (rest : S → Bool) (s : S) (a : A) :
    good g rest s a = true ↔ g.after s a ≠ [] ∧ ∀ t ∈ g.after s a, rest t = true := by
  simp [good, List.isEmpty_eq_false_iff]

theorem solve_iff (n : Nat) (s : S) : solve g n s = true ↔ win g n s := by
  induction n generalizing s with
  | zero => simp [solve,win]
  | succ n ih =>
    simp only [solve, Bool.or_eq_true,List.any_eq_true,good_iff,ih,win,valid,and_assoc]

theorem sound (p : Policy S A) (n : Nat) (s : S) :
    follows g p n s → win g n s := by
  induction n generalizing s with
  | zero => simp [follows,win]
  | succ n ih =>
    intro h
    rw [follows] at h
    rw [win]
    rcases h with h | ⟨a,_,v,post⟩
    · exact Or.inl h
    · exact Or.inr ⟨a,v,fun t ht => ih t (post t ht)⟩

theorem synthesize (n : Nat) (s : S) :
    win g n s → follows g (choose g) n s := by
  induction n generalizing s with
  | zero => simp [follows,win]
  | succ n ih =>
    intro h
    rw [follows]
    by_cases terminal : g.done s = true
    · exact Or.inl terminal
    right
    have ok := (solve_iff g (n+1) s).mpr h
    rw [solve,Bool.or_eq_true] at ok
    have yes := List.any_eq_true.mp (ok.resolve_left terminal)
    have found := List.find?_isSome.mpr yes
    cases e : (g.choices s).find? (good g (solve g n) s) with
    | none => simp [e] at found
    | some a =>
      have pair := (good_iff g _ s a).mp (List.find?_some e)
      exact ⟨a,by simp [choose,terminal,e],⟨List.mem_of_find?_eq_some e,pair.1⟩,
        fun t ht => ih t ((solve_iff g _ _).mp (pair.2 t ht))⟩

theorem realizable (n : Nat) (s : S) :
    solve g n s = true ↔ ∃ p, follows g p n s := by
  rw [solve_iff]
  exact ⟨fun h => ⟨choose g,synthesize g _ _ h⟩,fun ⟨p,h⟩ => sound g p n s h⟩

theorem monotoneStep (n : Nat) (s : S) : win g n s → win g (n+1) s := by
  induction n generalizing s with
  | zero =>
    intro h
    exact Or.inl h
  | succ n ih =>
    intro h
    rw [win] at h ⊢
    rcases h with term | ⟨a,v,post⟩
    · exact Or.inl term
    · exact Or.inr ⟨a,v,fun t ht => ih t (post t ht)⟩

theorem monotone {m n : Nat} (s : S) (h : m ≤ n) : win g m s → win g n s := by
  induction h with
  | refl => exact id
  | step _ ih => exact fun w => monotoneStep g _ _ (ih w)

theorem uniform (xs : List S) (h : ∀ t ∈ xs, ∃ n, win g n t) :
    ∃ n, ∀ t ∈ xs, win g n t := by
  induction xs with
  | nil => exact ⟨0,by simp⟩
  | cons x xs ih =>
    obtain ⟨m,hm⟩ := h x (by simp)
    obtain ⟨n,hn⟩ := ih fun y hy => h y (List.mem_cons_of_mem _ hy)
    refine ⟨max m n,?_⟩
    intro t ht
    rcases List.mem_cons.mp ht with rfl|tail
    · exact monotone g t (Nat.le_max_left m n) hm
    · exact monotone g t (Nat.le_max_right m n) (hn t tail)

/-- A trap excludes delivery. For every usable response the environment
    can select a successor that stays inside. A dead end also qualifies. -/
def trap (bad : S → Prop) : Prop :=
  ∀ s, bad s → g.done s = false ∧
    ∀ a, valid g s a → ∃ t ∈ g.after s a, bad t

theorem excluded {bad : S → Prop} (t : trap g bad) (n : Nat) (s : S) (hs : bad s) :
    ¬ win g n s := by
  induction n generalizing s with
  | zero => simp [win,(t s hs).1]
  | succ n ih =>
    rw [win]
    rintro (h | ⟨a,v,post⟩)
    · exact Bool.noConfusion ((t s hs).1.symm.trans h)
    · obtain ⟨y,hy,by'⟩ := (t s hs).2 a v
      exact ih y by' (post y hy)

/-- Finite branching is essential here. The state space can be infinite. -/
theorem noBoundFormsTrap : trap g (fun s => ¬ ∃ n, win g n s) := by
  intro s hs
  constructor
  · cases h : g.done s with
    | false => rfl
    | true => exact (hs ⟨0,by simp [win,h]⟩).elim
  intro a ha
  apply Classical.byContradiction
  intro no
  have all : ∀ t ∈ g.after s a, ∃ n, win g n t := by
    intro t ht
    exact Classical.byContradiction fun h => no ⟨t,ht,h⟩
  obtain ⟨n,hn⟩ := uniform g _ all
  exact hs ⟨n+1,by rw [win]; exact Or.inr ⟨a,ha,hn⟩⟩

theorem dichotomy (s : S) :
    (¬ ∃ n p, follows g p n s) ↔ ∃ bad, trap g bad ∧ bad s := by
  constructor
  · intro h
    exact ⟨_,noBoundFormsTrap g, fun ⟨n,hn⟩ => h ⟨n,_,synthesize g n s hn⟩⟩
  · rintro ⟨_,t,hs⟩ ⟨n,p,hp⟩
    exact excluded g t n s hs (sound g p n s hp)

end Strategy
