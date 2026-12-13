import Std
/-!
A scoped native observation and its process record. A natural number is an
injective index into one finite table of canonical, typed observations. The
table is rebuilt for each comparison. No assumption about hash injectivity
is needed here. SQL facts, the graph, the selected grants and the independent
supervisor's sealed readbacks remain premises, outside the candidate.
-/
set_option autoImplicit false
namespace Obligation.Lineup

/-- The rest of an activation includes visit, principal, intent and three timestamps. -/
abbrev Due := Nat × Nat

inductive Face
  | absent
  | former (subject : Nat)
  | shown (subject visit operations : Nat)
  deriving DecidableEq, Repr

structure Facts where
  root : Nat
  subject : Nat
  activation : Nat
  visit : Nat
  sameVisit : Bool
  sameActor : Bool
  currentOwns : Bool
  originalOwns : Bool
  pending : Bool
  terminal : Bool
  /- Immutable action lists rendered for this case and this graph. -/
  held : Nat
  active : Nat
  cancel : Nat
  archive : Nat
  empty : Nat

structure View where
  originalDue : Option Due
  currentDue : Option Due
  original : Face
  current : Face
  owner : Nat
  deriving DecidableEq, Repr

def visible (s : Facts) : Option Due :=
  if s.pending || s.terminal then none else some (s.root, s.activation)

def scope (s : Facts) : Nat :=
  if s.pending then s.held
  else if s.terminal then s.archive
  else if s.currentOwns then s.active else s.cancel

def actor (s : Facts) : Face :=
  if s.terminal then .absent else
    .shown s.subject s.visit (if s.pending then
        if s.currentOwns then s.held else s.empty
      else s.active)

def project (s : Facts) : View :=
  ⟨if s.sameVisit then visible s else none, visible s,
    if s.sameActor then actor s else
      if s.originalOwns then .shown s.subject s.visit (scope s)
      else .former s.subject,
    actor s, scope s⟩

def check (s : Facts) (v : View) : Bool := decide (project s = v)

theorem sound (s : Facts) (v : View) : check s v = true ↔ v = project s := by
  simp [check, eq_comm]

theorem oneView (s : Facts) (v w : View) (a : check s v) (b : check s w) : v = w :=
  ((sound s v).mp a).trans ((sound s w).mp b).symm

theorem noForeignActivation (s : Facts) (v : View) (d : Due)
    (a : check s v) (seen : v.currentDue = some d) :
    d = (s.root, s.activation) ∧ s.pending = false ∧ s.terminal = false := by
  rw [(sound s v).mp a] at seen
  cases h : s.pending <;> cases k : s.terminal <;>
    simp [project, visible, h, k] at seen ⊢
  exact seen.symm

theorem originalDueBound (s : Facts) (v : View) (d : Due)
    (a : check s v) (seen : v.originalDue = some d) :
    s.sameVisit = true ∧ v.currentDue = some d := by
  rw [(sound s v).mp a] at seen ⊢
  cases h : s.sameVisit <;> simp [project, h] at seen ⊢
  exact seen

theorem pendingIsNotDispatch (s : Facts) (v : View) (a : check s v)
    (p : s.pending = true) :
    v.originalDue = none ∧ v.currentDue = none ∧ v.owner = s.held := by
  rw [(sound s v).mp a]
  simp [project, visible, scope, p]

theorem disjointFormer (s : Facts) (v : View) (a : check s v)
    (changed : s.sameActor = false) (noRole : s.originalOwns = false) :
    v.original = .former s.subject := by
  rw [(sound s v).mp a]
  simp [project, changed, noRole]

theorem immutableFace (s : Facts) (v : View) (a : check s v)
    (inst visit ops : Nat) (seen : v.current = .shown inst visit ops) :
    inst = s.subject ∧ visit = s.visit := by
  rw [(sound s v).mp a] at seen
  cases h : s.terminal <;> simp [project, actor, h] at seen
  exact ⟨seen.1.symm, seen.2.1.symm⟩

/-- A coarse test compared presence and privileges, ignoring the actual binding. -/
def coarse (v : View) := (v.originalDue.isSome, v.currentDue.isSome, v.owner)

theorem coarseCollision (s : Facts) (p : s.pending = false) (live : s.terminal = false) :
    ∃ v, coarse v = coarse (project s) ∧ check s v = false := by
  let v := {project s with currentDue := some (s.root + 1, s.activation)}
  refine ⟨v, by simp [v, coarse, project, visible, p, live], ?_⟩
  cases h : check s v
  · rfl
  · have bad := noForeignActivation s v (s.root + 1, s.activation) h rfl
    simp at bad

/-- A terminal comparison is necessary. Prefix acceptance alone loses
    both withheld commands and commands deleted after the last read. -/
def replay : List Nat → List Nat → Bool
  | [], [] => true
  | x :: xs, y :: ys => decide (x = y) && replay xs ys
  | _, _ => false

theorem replayExact (plan trace : List Nat) :
    replay plan trace = true ↔ trace = plan := by
  induction plan generalizing trace with
  | nil => cases trace <;> simp [replay]
  | cons x xs ih =>
    cases trace with
    | nil => simp [replay]
    | cons y ys => simp only [replay, Bool.and_eq_true, decide_eq_true_eq, ih, List.cons.injEq, eq_comm (a := x)]

theorem noSuffix (plan : List Nat) (extra : Nat) (tail : List Nat) :
    replay plan (plan ++ extra :: tail) = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  have wrong := congrArg List.length ((replayExact _ _).mp h)
  simp at wrong

theorem noOmission (before after : List Nat) (step : Nat) :
    replay (before ++ step :: after) (before ++ after) = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  have wrong := congrArg List.length ((replayExact _ _).mp h)
  simp at wrong

theorem noSwap (before after : List Nat) (a b : Nat) (ne : a ≠ b) :
    replay (before ++ a :: b :: after) (before ++ b :: a :: after) = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  have wrong := (replayExact _ _).mp h
  simp [ne] at wrong

/-- Each planned entry is one granted resolve followed by its advance.
    Read-only observations are checked separately against the full trace. -/
def commands : List (Nat × Nat) → List Nat
  | [] => []
  | (a,b) :: xs => a :: b :: commands xs

def audit (grants : List (Nat × Nat)) (plan trace writes : List Nat) : Bool :=
  replay plan trace && replay (commands grants) writes

theorem auditExact (grants : List (Nat × Nat)) (plan trace writes : List Nat) :
    audit grants plan trace writes = true ↔ trace = plan ∧ writes = commands grants := by
  simp [audit, replayExact]

theorem noHiddenWrite (plan trace writes : List Nat) (ok : audit [] plan trace writes) :
    writes = [] := ((auditExact _ _ _ _).mp ok).2

theorem counted (grants : List (Nat × Nat)) :
    (commands grants).length = 2 * grants.length := by
  induction grants with
  | nil => rfl
  | cons a tail ih => simp [commands, ih, Nat.mul_add]

theorem allGrants (grants : List (Nat × Nat)) (plan trace writes : List Nat)
    (ok : audit grants plan trace writes) : writes.length = 2 * grants.length := by
  rw [((auditExact _ _ _ _).mp ok).2, counted]

theorem readOnlyCollision (x y : Nat) (reads : List Nat) :
    replay reads reads = true ∧ audit [(x,y)] reads reads [] = false ∧
      audit [] reads reads [x,y] = false := by
  simp [audit, commands, replay, (replayExact reads reads).mpr rfl]

end Obligation.Lineup
