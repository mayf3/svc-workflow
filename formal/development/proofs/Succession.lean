import Std

/- One serialized local head, not a distributed lock. Observations about a
   process identity and native commit are independent of the journal. -/
set_option autoImplicit false
namespace Succession

structure View where
  dead : Bool
  bound : Bool
  exactWriter : Bool
  live : Bool
  committed : Bool
  noEffect : Bool

inductive Path where
  | hold | attach | consume | replace
  deriving Repr, DecidableEq

def route (v : View) : Path :=
  if !v.dead || !v.bound || !v.exactWriter || (v.committed && v.noEffect) then .hold
  else if v.live then .attach
  else if v.committed then .consume
  else if v.noEffect then .replace
  else .hold

theorem replacement (v : View) :
    route v = .replace ↔
      v.dead = true ∧ v.bound = true ∧ v.exactWriter = true ∧
      v.live = false ∧ v.committed = false ∧ v.noEffect = true := by
  rcases v with ⟨a,b,c,d,e,f⟩
  cases a <;> cases b <;> cases c <;> cases d <;> cases e <;> cases f <;> decide

theorem unknown (v : View) (a : v.live = false) (b : v.committed = false)
    (c : v.noEffect = false) : route v = .hold := by simp [route,a,b,c]

theorem cannotDuplicate (v : View) (survivor : v.live = true ∨ v.committed = true) :
    route v ≠ .replace := by
  intro h
  obtain ⟨_,_,_,e,d,_⟩ := (replacement v).mp h
  simp [e,d] at survivor

theorem controlLoss : route ⟨true,true,true,true,false,false⟩ = .attach := by decide

def encoded (i : Nat) : Nat :=
  let bit (k : Nat) := decide ((i / 2^k) % 2 = 1)
  match route ⟨bit 0,bit 1,bit 2,bit 3,bit 4,bit 5⟩ with
  | .hold => 0
  | .attach => 1
  | .consume => 2
  | .replace => 3

structure Ledger where
  epoch : Nat
  spent : Nat
  limit : Nat
  release : Nat
  pending : Bool
  deriving DecidableEq

inductive Op where
  | reserve | attach | settle | trial | restore

/- Charge only at reservation. Restoration changes a version, never authority. -/
def step (s : Ledger) (ticket : Nat) (op : Op) : Option Ledger :=
  if ticket ≠ s.epoch then none else
  let next := {s with epoch := s.epoch + 1}
  match op with
  | .reserve => if s.pending || s.spent ≥ s.limit then none
                 else some {next with pending := true, spent := s.spent + 1}
  | .attach => if s.pending then some next else none
  | .settle => if s.pending then some {next with pending := false} else none
  | .trial => if s.pending then none else some {next with release := s.epoch+1}
  | .restore => some {next with release := 0}

theorem progress {s t : Ledger} {k : Nat} {op : Op} (a : step s k op = some t) :
    k = s.epoch ∧ t.epoch = s.epoch + 1 ∧ t.limit = s.limit ∧ s.spent ≤ t.spent := by
  cases op <;> simp [step] at a <;> obtain ⟨e,h⟩ := a <;>
    first | (obtain ⟨_,rfl⟩ := h; simp [e]) | (subst t; simp [e])

theorem stale {s t : Ledger} {k : Nat} {op : Op} (a : step s k op = some t)
    (later : Op) : step t k later = none := by
  have h := progress a
  have : k ≠ t.epoch := by omega
  simp [step,this]

theorem once {s t : Ledger} {k : Nat} (a : step s k .reserve = some t) :
    t.spent = s.spent + 1 ∧ t.spent ≤ t.limit ∧
    ∀ k', step t k' .reserve = none := by
  simp [step] at a
  obtain ⟨_,⟨_,lt⟩,rfl⟩ := a
  simp [step]
  omega

theorem recovery {s t : Ledger} {k : Nat} (a : step s k .attach = some t) :
    s.spent = t.spent ∧ t.pending = true ∧ step t t.epoch .reserve = none := by
  simp [step] at a
  obtain ⟨_,p,rfl⟩ := a
  simp [step,p]

theorem retains {s t : Ledger} {k : Nat} (a : step s k .restore = some t) :
    t.pending = s.pending ∧ s.spent = t.spent ∧ t.epoch > s.epoch ∧ t.release = 0 := by
  simp [step] at a
  obtain ⟨_,rfl⟩ := a
  simp

/- A backup that restores the fencing counter as well as the release
   makes a spent ticket usable again. The independent high water matters. -/
theorem unsafeRestore : ∃ s t : Ledger, ∃ k, step s k .reserve = some t ∧
    step t k .reserve = none ∧ (step {t with epoch := s.epoch, spent := s.spent, pending := s.pending} k .reserve).isSome = true := by
  exact ⟨⟨0,0,1,0,false⟩,⟨1,1,1,0,true⟩,0,by decide⟩

end Succession
