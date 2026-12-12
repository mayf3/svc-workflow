import Std

/-! Independent observations stay live through the authoritative decision point.
    A phase-end test is an abstract instant, not a theorem about a physical clock. -/
set_option autoImplicit false
namespace Obligation.CommitBoundary

structure Window where
  observed : Nat
  expires : Nat
  deriving DecidableEq

def fresh (w : Window) (now : Nat) := decide (w.observed ≤ now ∧ now < w.expires)
def usable (windows : List Window) (issuedEpoch liveEpoch t : Nat) :=
  (issuedEpoch == liveEpoch) && windows.all (fun w => fresh w t)

theorem fresh_iff (ws : List Window) (initial final t : Nat) :
    usable ws initial final t = true ↔
      initial = final ∧ ∀ w ∈ ws, w.observed ≤ t ∧ t < w.expires := by
  simp [usable,fresh,List.all_eq_true]

theorem expired_dependency {ws : List Window} {w : Window} (h : w ∈ ws)
    {t : Nat} (late : w.expires ≤ t) (i j : Nat) : usable ws i j t = false := by
  cases p : usable ws i j t with
  | false => rfl
  | true => exact False.elim ((Nat.not_lt_of_ge late) ((((fresh_iff _ _ _ _).mp p).2 w h).2))

theorem guard_at_the_end (earlier now : Nat) (later : earlier < now) :
    ∃ fact grant : Window,
      usable [fact,grant] 1 1 earlier = true ∧ fresh grant now = true ∧
      usable [fact,grant] 1 1 now = false := by
  refine ⟨⟨earlier,now⟩,⟨earlier,now+1⟩,?_⟩
  simp [usable,fresh,later,Nat.le_of_lt later]
  omega

theorem changed_authority (windows : List Window) (a b now : Nat) (h : a ≠ b) :
    usable windows a b now = false := by simp [usable,h]

def ready (configuration stored triggered execution business source : Bool) :=
  configuration && stored && triggered && execution && business && source

theorem trigger_required (c s r b source : Bool) :
    ready c s false r b source = false := by simp [ready]

theorem ignoring_trigger_is_ambiguous :
    ¬ ∃ accept : Bool → Bool → Bool → Bool → Bool → Bool,
      ∀ c s t r b src, accept c s r b src = ready c s t r b src := by
  rintro ⟨f,h⟩
  have h₁ := h true true true true true true
  have h₂ := h true true false true true true
  exact Bool.noConfusion (h₁.symm.trans h₂)

structure Receipt where
  root : Nat
  assisted : Bool
  observed : Nat
  deriving DecidableEq

/-- The first number is the (possibly wrong) outer row. Only validated
    observations bound by the issuer to their actual root are input here. -/
abbrev Envelope := Nat × Receipt
def personal (roots : List Nat) (rows : List Envelope) :=
  rows.any (fun x => roots.contains x.2.root && x.2.assisted)

theorem any_recovered (roots : List Nat) (rows : List Envelope) :
    personal roots rows = true ↔
      ∃ x ∈ rows, x.2.root ∈ roots ∧ x.2.assisted = true := by
  simp [personal,List.any_eq_true]

theorem moving_cannot_hide (roots : List Nat) (xs : List Envelope) (f : Nat → Nat) :
    personal roots (xs.map (fun x => (f x.1,x.2))) = personal roots xs := by
  induction xs with
  | nil => rfl
  | cons a xs ih => simp [personal] at ih ⊢; exact congrArg (fun b => _ || b) ih

def byOuter (x : Envelope) := (x.1 == x.2.root) && x.2.assisted
theorem misplaced :
    byOuter (2,⟨1,true,10⟩) = false ∧
    personal [1,2] [(2,⟨1,true,10⟩)] = true := by decide

def spans (facts : List Nat) (untilTime : Nat) :=
  facts.all (fun t => decide (t ≤ untilTime))

theorem cover_every_input (facts : List Nat) (untilTime : Nat) :
    spans facts untilTime = true ↔ ∀ t ∈ facts, t ≤ untilTime := by
  simp [spans,List.all_eq_true]

theorem late_consumer : spans [7,8,9] 9 = true ∧ spans [7,8,9,10] 9 = false := by decide

theorem adding_cannot_hide (facts extra : List Nat) (t : Nat)
    (gap : spans facts t = false) : spans (facts ++ extra) t = false := by
  simp [spans] at gap ⊢
  obtain ⟨x,m,late⟩ := gap
  exact fun all => False.elim ((Nat.not_lt_of_ge (all x m)) late)

/-- A test observer may total the residuals of fully independently assessed
    domains. Missing information is not treated as an empty domain. -/
def total (left right : Option Nat) : Option Nat := do
  let l ← left
  let r ← right
  return l+r

theorem both_closed (l r : Option Nat) :
    total l r = some 0 ↔ l = some 0 ∧ r = some 0 := by
  cases l <;> cases r <;> simp [total]

theorem missing_domain (r : Option Nat) : total none r = none := by rfl

end Obligation.CommitBoundary
