import Strategy

/- Separate the evidence for a positive guarantee from that required to
   establish impossibility. Neither abstraction can be inferred from an
   incomplete snapshot alone. -/
set_option autoImplicit false
namespace Uncertainty
open Strategy

variable {S A : Type} (p q : Game S A)

/-- The harder game must include all risks of the easier one, for every
    action it offers. More actions or fewer outcomes can help the actor. -/
structure Easier : Prop where
  finish : ∀ s, p.done s = true → q.done s = true
  permit : ∀ s a, valid p s a → valid q s a
  risks : ∀ s a, valid p s a → ∀ t ∈ q.after s a, t ∈ p.after s a

theorem preserve (e : Easier p q) (n : Nat) (s : S) (f : Policy S A) :
    follows p f n s → follows q f n s := by
  induction n generalizing s with
  | zero => exact e.finish s
  | succ n ih =>
    rw [follows,follows]
    rintro (h|⟨a,chosen,v,post⟩)
    · exact Or.inl (e.finish s h)
    · exact Or.inr ⟨a,chosen,e.permit s a v,
        fun t ht => ih t (post t (e.risks s a v t ht))⟩

theorem propagateTrap (e : Easier p q) {bad : S → Prop} (t : trap q bad) :
    trap p bad := by
  intro s hs
  obtain ⟨pending,stay⟩ := t s hs
  constructor
  · exact Bool.eq_false_iff.mpr fun h => Bool.noConfusion (pending.symm.trans (e.finish s h))
  intro a v
  obtain ⟨u,hu,bu⟩ := stay a (e.permit s a v)
  exact ⟨u,e.risks s a v u hu,bu⟩

theorem positive (e : Easier p q) (n : Nat) (s : S) (h : solve p n s = true) :
    follows q (choose p) n s :=
  preserve _ _ e n s _ (synthesize p _ _ ((solve_iff _ _ _).mp h))

theorem negative (e : Easier p q) (s : S) {bad : S → Prop}
    (t : trap q bad) (hs : bad s) : ¬ ∃ n f, follows p f n s :=
  (dichotomy p s).mpr ⟨bad,propagateTrap p q e t,hs⟩

/-- Both services can produce exactly the same finite history of reads.
    The unseen intake in one service is usable. The other lacks it. -/
def observed (intake : Bool) : Game Bool Bool where
  done s := s
  choices _ := if intake then [false,true] else [false]
  after s a := [s || a]

theorem ordered : Easier (observed false) (observed true) := by
  refine ⟨fun _ => id,?_,fun _ _ _ _ => id⟩
  intro s a v
  simp [valid,observed] at v ⊢

theorem indistinguishableReads (k : Nat) :
    Nat.repeat (fun s => (observed true).after s false |>.headD false) k false =
    Nat.repeat (fun s => (observed false).after s false |>.headD false) k false := by
  rfl

theorem twoCompletions :
    (∀ n, ¬ win (observed false) n false) ∧ win (observed true) 1 false := by
  constructor
  · have t : trap (observed false) (fun s => s = false) := by
      rintro s rfl
      refine ⟨rfl,?_⟩
      intro a v
      simp [valid,observed] at v
      subst a
      exact ⟨false,by decide,rfl⟩
    exact fun n => excluded _ t n false rfl
  · exact (solve_iff _ _ _).mp (by decide)

/-- Giving both systems the same action list is insufficient for a
    negative claim. Adding a fictitious stall changes the verdict. -/
def delayRisk (stall : Bool) : Game Bool Unit where
  done s := s
  choices _ := [()]
  after s _ := if stall then [s,true] else [true]

theorem inventedFailure :
    (delayRisk true).choices = (delayRisk false).choices ∧
    win (delayRisk false) 1 false ∧
    (∀ n, ¬ win (delayRisk true) n false) ∧
    ¬ Easier (delayRisk false) (delayRisk true) := by
  have t : trap (delayRisk true) (fun x => x = false) := by
    rintro s rfl
    exact ⟨rfl,fun a _ => ⟨false,by simp [delayRisk],rfl⟩⟩
  refine ⟨rfl,(solve_iff _ _ _).mp (by decide),fun n => excluded _ t n _ rfl,?_⟩
  intro e
  have h := e.risks false () (by simp [valid,delayRisk]) false (by simp [delayRisk])
  simp [delayRisk] at h

end Uncertainty
