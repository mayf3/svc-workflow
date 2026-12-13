import Std

/- The tape describes external service opportunities in discrete slots.
   While work is pending, a true slot guarantees real progress. Once a
   job is done, its virtual extension is only a counting device, never
   evidence of additional service or events. -/
set_option autoImplicit false
namespace ServiceTime

def count (tape : Nat → Bool) : Nat → Nat
  | 0 => 0
  | n+1 => count tape n + (tape n).toNat

def Fair (tape : Nat → Bool) :=
  ∀ fromSlot, ∃ i, fromSlot ≤ i ∧ tape i = true

def Capped (tape : Nat → Bool) (cap : Nat) :=
  ∀ fromSlot, ∃ i, fromSlot ≤ i ∧ i < fromSlot + cap ∧ tape i = true

variable (tape : Nat → Bool)

theorem mono {m n : Nat} (h : m ≤ n) : count tape m ≤ count tape n := by
  induction h with
  | refl => exact Nat.le_refl _
  | step _ ih => rw [count]; omega

theorem eventually (fair : Fair tape) (needed : Nat) :
    ∃ n, needed ≤ count tape n := by
  induction needed with
  | zero => exact ⟨0,Nat.zero_le _⟩
  | succ needed ih =>
    obtain ⟨n,h⟩ := ih
    obtain ⟨i,hi,served⟩ := fair n
    have := mono tape hi
    exact ⟨i+1,by rw [count,served]; exact Nat.succ_le_succ (Nat.le_trans h this)⟩

theorem bounded (cap : Nat) (service : Capped tape cap) (needed : Nat) :
    needed ≤ count tape (needed * cap) := by
  induction needed with
  | zero => exact Nat.zero_le _
  | succ needed ih =>
    obtain ⟨i,hi,short,yes⟩ := service (needed*cap)
    have earlier := mono tape hi
    have late := mono tape (show i+1 ≤ (needed+1)*cap by rw [Nat.succ_mul]; omega)
    rw [count,yes] at late
    exact Nat.le_trans (Nat.succ_le_succ (Nat.le_trans ih earlier)) late

def delayed (n i : Nat) := decide (n ≤ i)

theorem arbitraryDelay (n : Nat) :
    Fair (delayed n) ∧ count (delayed n) n = 0 := by
  constructor
  · exact fun k => ⟨max k n,Nat.le_max_left _ _,decide_eq_true (Nat.le_max_right _ _)⟩
  · suffices ∀ m ≤ n, count (delayed n) m = 0 from this n (Nat.le_refl _)
    intro m
    induction m with
    | zero => exact fun _ => rfl
    | succ m ih =>
      intro limit
      simp [count,ih (by omega),delayed,show ¬n ≤ m by omega]

theorem noUniversalWait :
    ¬ ∃ t, ∀ job, Fair job → 1 ≤ count job t := by
  rintro ⟨t,h⟩
  obtain ⟨fair,zero⟩ := arbitraryDelay t
  have step := h _ fair
  omega


/-- Work is an upper bound on outstanding productive steps for one
    original obligation. Zero is absorbing. Other slots cannot add debt. -/
def serves (work : Nat → Nat) : Prop :=
  ∀ i, work (i+1) ≤ work i - (tape i).toNat

def extend (work : Nat → Nat) (i : Nat) :=
  decide (work i = 0) || tape i

theorem remaining (work : Nat → Nat) (real : serves tape work) (n : Nat) :
    work n ≤ work 0 - count (extend tape work) n := by
  induction n with
  | zero => simp [count]
  | succ n ih =>
    have step := real n
    rw [count]
    by_cases done : work n = 0
    · have : work (n+1) = 0 := by omega
      rw [this]
      exact Nat.zero_le _
    · simp only [extend,decide_eq_false done,Bool.false_or]
      omega

theorem finiteEnd (work : Nat → Nat) (real : serves tape work)
    (fair : ∀ i, 0 < work i → ∃ j, i ≤ j ∧ tape j = true) :
    ∃ n, work n = 0 := by
  have f : Fair (extend tape work) := by
    intro i
    by_cases d : work i = 0
    · exact ⟨i,Nat.le_refl _,by simp [extend,d]⟩
    · obtain ⟨j,l,t⟩ := fair i (by omega)
      exact ⟨j,l,by simp [extend,t]⟩
  obtain ⟨n,h⟩ := eventually _ f (work 0)
  have := remaining tape work real n
  exact ⟨n,by omega⟩

theorem finiteDeadline (work : Nat → Nat) (real : serves tape work) (cap : Nat)
    (service : ∀ i, 0 < work i → ∃ j, i ≤ j ∧ j < i+cap ∧ tape j = true)
    (positive : 0 < cap) : work (work 0 * cap) = 0 := by
  have f : Capped (extend tape work) cap := by
    intro i
    by_cases d : work i = 0
    · exact ⟨i,Nat.le_refl _,by omega,by simp [extend,d]⟩
    · obtain ⟨j,l,u,t⟩ := service i (by omega)
      exact ⟨j,l,u,by simp [extend,t]⟩
  have := remaining tape work real (work 0 * cap)
  have lower := bounded _ cap f (work 0)
  omega

/-- Cumulative service from time zero need not extend to every window. -/
def burst (i : Nat) := decide (i ≠ 2 ∧ i ≠ 3)

theorem sufficientOnly :
    (∀ n, n ≤ count burst (n*2)) ∧ ¬ Capped burst 2 := by
  have tail : ∀ i, count burst (i+4) = i+2 := by
    intro i
    induction i with
    | zero => rfl
    | succ i ih =>
      rw [show i+1+4 = i+4+1 by omega,count,ih]
      have b : burst (i+4) = true := by simp [burst]
      rw [b]
      rfl
  constructor
  · intro n
    match n with
    | 0 => decide
    | 1 => decide
    | k+2 =>
      rw [show (k+2)*2 = k*2 + 4 by omega,tail]
      omega
  · intro h
    obtain ⟨i,l,r,t⟩ := h 2
    have f : i = 2 ∨ i = 3 := by omega
    rcases f with rfl|rfl <;> contradiction

end ServiceTime
