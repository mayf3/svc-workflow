import Std

/-!
Paths count committed business transitions, ignoring permissions, payloads and time.
Removing additional guards is a relaxation, so a lower bound remains necessary.
All normal, failure and return edges must occur in the supplied graph.
-/
set_option autoImplicit false
namespace Route

abbrev Graph := List (Nat × Nat)
abbrev Rank := Nat → Nat

inductive Walk (g : Graph) : Nat → Nat → Nat → Prop where
  | stay (s : Nat) : Walk g s s 0
  | take {s m t n : Nat} : (s,m) ∈ g → Walk g m t n → Walk g s t (n+1)

def check (g : Graph) (r : Rank) : Bool :=
  g.all fun e => decide (r e.1 ≤ r e.2 + 1)

theorem lower {g : Graph} {r : Rank} (valid : check g r = true)
    {s t n : Nat} (w : Walk g s t n) : r s ≤ r t + n := by
  induction w with
  | stay => simp
  | @take s m t n h _ ih =>
    have step : r s ≤ r m + 1 := of_decide_eq_true (List.all_eq_true.mp valid (s,m) h)
    omega

def trace (g : Graph) (t : Nat) : Nat → List Nat → Bool
  | s, [] => decide (s = t)
  | s, m::ms => decide ((s,m) ∈ g) && trace g t m ms

theorem trace_ok {g : Graph} {s t : Nat} {xs : List Nat}
    (cert : trace g t s xs = true) : Walk g s t xs.length := by
  induction xs generalizing s with
  | nil =>
    have eq : s = t := of_decide_eq_true cert
    subst t
    exact .stay _
  | cons m ms ih =>
    obtain ⟨edge, rest⟩ := Bool.and_eq_true _ _ |>.mp cert
    exact .take (of_decide_eq_true edge) (ih rest)

def Exact (g : Graph) (s t d : Nat) : Prop :=
  Walk g s t d ∧ ∀ n, Walk g s t n → d ≤ n

theorem exact_distance {g : Graph} {s t d : Nat} (r : Rank) (xs : List Nat)
    (start : r s = d) (finish : r t = 0) (edges : check g r = true)
    (path : trace g t s xs = true) (len : xs.length = d) : Exact g s t d := by
  refine ⟨len ▸ trace_ok path, ?_⟩
  intro n w
  have := lower edges w
  omega

/-- An open assistance case incurs one separate resolution in the ordinary
protocol. This counts logical effects, not seconds, transactions or workers. -/
inductive Ordinary (g : Graph) (s t : Nat) : Nat → Nat → Prop where
  | resolved {n extra : Nat} : Walk g s t n → Ordinary g s t n (1 + extra)

theorem resolved_bound {g : Graph} {s t n m d : Nat} (distance : Exact g s t d)
    (h : Ordinary g s t n m) : d ≤ n ∧ 1 ≤ m := by
  cases h with
  | resolved w => exact ⟨distance.2 _ w, by omega⟩

end Route
