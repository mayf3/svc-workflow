import Observation

/- One original operation. The atomic provider admits a new effect only
   when the old one is fenced and positively absent. These are assumptions
   in this finite example. They are not attributed to either real platform. -/
set_option autoImplicit false
namespace Readback
open Strategy Observation

inductive Action where
  | query | applyOnce | confirm
  deriving DecidableEq, Repr

inductive Actual where
  | absent | happened | accepted | duplicate
  deriving DecidableEq, Repr

inductive View where
  | unknown | clear | live | final
  deriving DecidableEq, Repr

inductive Service where
  | conclusive | mayMiss | unavailable
  deriving DecidableEq

def sense : Actual → View
  | .absent => .clear
  | .happened => .live
  | .accepted => .final
  | .duplicate => .unknown

def represents : View → Actual → Prop
  | .unknown, x => x = .absent ∨ x = .happened
  | .clear, x => x = .absent
  | .live, x => x = .happened
  | .final, x => x = .accepted

def perform (x : Actual) : Action → Actual
  | .query => x
  | .confirm => if x = .happened then .accepted else x
  | .applyOnce => if x = .absent then .accepted else .duplicate

def world (canRead : Bool) : World Actual Action where
  safe x := x ≠ .duplicate
  delivered x := x = .accepted
  lawful x a := match a with
    | .query => canRead = true
    | .confirm => x = .happened
    | .applyOnce => x = .absent
  outcome x a y := y = perform x a

def refresh (_ : View) (_ : Action) (o : View) := o

def plan (service : Service) : Game View Action where
  done s := decide (s = .final)
  choices s := match s with
    | .unknown => if service = .unavailable then [] else [.query]
    | .clear => [.applyOnce]
    | .live => [.confirm]
    | .final => []
  after s a := match s,a with
    | .unknown,.query => if service = .mayMiss then [.unknown,.clear,.live] else [.clear,.live]
    | .clear,.applyOnce | .live,.confirm => [.final]
    | _,_ => []

theorem coverage :
    Covers (plan .conclusive) (world true) represents (via sense refresh) := by
  constructor
  · intro s x h
    cases s <;> cases x <;> simp_all [world,represents]
  · intro s x h hd
    cases s <;> simp_all [world,represents,plan]
  · intro s x a h hv
    cases s <;> cases a <;> simp_all [world,represents,valid,plan]
  · intro s x a _ _
    exact ⟨perform x a,rfl⟩
  · intro s x a y h hv hy
    change y = perform x a at hy
    subst y
    cases s <;> cases a <;> simp_all [represents,valid,plan,via,refresh,perform,sense]
    rcases h with rfl|rfl <;> decide

theorem twoSteps :
    solve (plan .conclusive) 1 .unknown = false ∧
    choose (plan .conclusive) 2 .unknown = some .query ∧
    choose (plan .conclusive) 1 .live = some .confirm ∧
    choose (plan .conclusive) 1 .clear = some .applyOnce ∧
    solve (plan .conclusive) 2 .unknown = true := by decide

theorem correctEvenIfHidden (x : Actual) (h : represents .unknown x) :
    implements (plan .conclusive) (world true) (via sense refresh)
      (choose (plan .conclusive)) 2 .unknown x :=
  certified _ _ _ _ _ coverage 2 .unknown x h (by decide)

theorem separatelyPossible (x : Actual) (h : represents .unknown x) :
    ∃ a, (world false).lawful x a ∧ perform x a = .accepted := by
  rcases h with rfl|rfl
  · exact ⟨.applyOnce,rfl,rfl⟩
  · exact ⟨.confirm,rfl,rfl⟩

theorem noCommonDecision (n : Nat) (p : Policy View Action) :
    ¬ ∀ x, represents .unknown x →
      implements (plan .unavailable) (world false) (via sense refresh) p n .unknown x := by
  refine noCommonMove (plan .unavailable) (world false) represents (via sense refresh)
    .unknown .absent (Or.inl rfl) (by simp [world]) rfl ?_ n p
  intro a
  cases a with
  | query => exact ⟨.absent, Or.inl rfl, by simp [world]⟩
  | applyOnce => exact ⟨.happened, Or.inr rfl, by simp [world]⟩
  | confirm => exact ⟨.absent, Or.inl rfl, by simp [world]⟩

theorem nonreturningProof (n : Nat) : ¬ win (plan .mayMiss) n .unknown := by
  have hold : trap (plan .mayMiss) (fun v => v = .unknown) := by
    intro s hs
    subst s
    refine ⟨rfl,?_⟩
    intro a ha
    have eq : a = .query := by simpa [plan] using ha.1
    subst a
    exact ⟨.unknown,by simp [plan],rfl⟩
  exact excluded _ hold _ _ rfl

end Readback
