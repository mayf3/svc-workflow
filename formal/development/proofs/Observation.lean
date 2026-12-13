import Strategy

/- An abstract plan is useful only under a correspondence to the concrete
   service. In particular it must not drop a possible error or an active
   alternative. Timing, permissions and audit coverage are obligations on
   this correspondence, not consequences of a successful model check. -/
set_option autoImplicit false
namespace Observation
open Strategy

structure World (W A : Type) where
  safe : W → Prop
  delivered : W → Prop
  lawful : W → A → Prop
  outcome : W → A → W → Prop

variable {S A W : Type} (g : Game S A) (w : World W A)
variable (possible : S → W → Prop) (update : S → A → W → S)

structure Covers : Prop where
  invariant : ∀ s x, possible s x → w.safe x
  post : ∀ s x, possible s x → g.done s = true → w.delivered x
  permit : ∀ s x a, possible s x → valid g s a → w.lawful x a
  returns : ∀ s x a, possible s x → valid g s a → ∃ y, w.outcome x a y
  allBranches : ∀ s x a y, possible s x → valid g s a → w.outcome x a y →
    update s a y ∈ g.after s a ∧ possible (update s a y) y

/-- The observer updates from a sensor only. The control cannot inspect
    the hidden concrete state at the decision point. -/
def implements (p : Policy S A) : Nat → S → W → Prop
  | 0, _, x => w.safe x ∧ w.delivered x
  | k+1, s, x => w.safe x ∧
    (w.delivered x ∧ g.done s = true ∨
      ∃ a, p (k+1) s = some a ∧ w.lawful x a ∧ (∃ y, w.outcome x a y) ∧
        ∀ y, w.outcome x a y → implements p k (update s a y) y)

theorem transfer (cov : Covers g w possible update)
    (p : Policy S A) (n : Nat) (s : S) (x : W)
    (rep : possible s x) (ok : follows g p n s) :
    implements g w update p n s x := by
  induction n generalizing s x with
  | zero => exact ⟨cov.invariant s x rep, cov.post s x rep ok⟩
  | succ n ih =>
    refine ⟨cov.invariant s x rep,?_⟩
    rw [follows] at ok
    rcases ok with h|⟨a,chosen,v,post⟩
    · exact Or.inl ⟨cov.post s x rep h,h⟩
    right
    refine ⟨a,chosen,cov.permit s x a rep v,cov.returns s x a rep v,?_⟩
    intro y hy
    obtain ⟨edge,repr⟩ := cov.allBranches s x a y rep v hy
    exact ih _ y repr (post _ edge)

variable {O : Type}

def via (sensor : W → O) (refresh : S → A → O → S) (s : S) (a : A) (x : W) : S :=
  refresh s a (sensor x)

theorem certified (sensor : W → O) (refresh : S → A → O → S)
    (cov : Covers g w possible (via sensor refresh))
    (n : Nat) (s : S) (x : W) (rep : possible s x) (h : solve g n s = true) :
    implements g w (via sensor refresh) (choose g) n s x :=
  transfer g w possible _ cov _ _ _ x rep
    (synthesize g n s ((solve_iff g n s).mp h))

theorem mustNotDistinguish (sensor : W → O)
    (refresh : S → A → O → S) (s : S) (a : A) (x y : W)
    (p : Policy S A) (n : Nat) (e : sensor x = sensor y) :
    p n (via sensor refresh s a x) = p n (via sensor refresh s a y) := by
  simp only [via,e]

/-- If all common actions fail in some compatible world, separately
    choosing a witness in each world does not give a common decision. -/
theorem noCommonMove (s : S) (x : W) (hx : possible s x)
    (hx' : ¬ w.delivered x) (pending : g.done s = false)
    (no : ∀ a, ∃ y, possible s y ∧ ¬ w.lawful y a)
    (n : Nat) (p : Policy S A) :
    ¬ ∀ y, possible s y → implements g w update p n s y := by
  intro h
  cases n with
  | zero => exact hx' (h x hx).2
  | succ n =>
    obtain ⟨a,chosen,_⟩ := ((h x hx).2.resolve_left fun t => hx' t.1)
    obtain ⟨y,hy,denied⟩ := no a
    rcases (h y hy).2 with fin|⟨b,ch,lawful,_⟩
    · exact Bool.noConfusion (pending.symm.trans fin.2)
    · have ab := Option.some.inj (chosen.symm.trans ch)
      subst b
      exact denied lawful

end Observation
