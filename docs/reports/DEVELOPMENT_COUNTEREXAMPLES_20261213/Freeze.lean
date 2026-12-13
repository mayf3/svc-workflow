import Std

/- Model equality here stands for equality of complete, unambiguous records.
   Digest collision resistance, clock trust and OS integrity remain assumptions. -/
set_option autoImplicit false
namespace Freeze

def eligible (head same term : Bool) (now span limit : Nat) : Bool :=
  head && same && term && decide (now+span ≤ limit)

inductive State where
  | stopped | started
deriving DecidableEq

def launch (ok : Bool) := if ok then State.started else State.stopped

theorem localChecksAreInsufficient :
    ∃ first second : Nat, first = first ∧ second = second ∧ first ≠ second :=
  ⟨1,2,rfl,rfl,by decide⟩

theorem commitment (h s t : Bool) (n d l : Nat) :
    launch (eligible h s t n d l) = .started ↔
      h = true ∧ s = true ∧ t = true ∧ n+d ≤ l := by
  cases h <;> cases s <;> cases t <;> simp [launch,eligible]

theorem noSpawn (h t : Bool) (n d l : Nat) :
    launch (eligible h false t n d l) = .stopped := by simp [eligible,launch]

theorem tooLate (h s t : Bool) (n d l : Nat) (late : l < n+d) :
    launch (eligible h s t n d l) = .stopped := by
  simp [launch,eligible,Nat.not_le.mpr late]

/-- Post-hoc rejection cannot undo a detached start. -/
def detached (started : Bool) (_postCheck : Bool) := started

theorem afterStart :
    detached true false = true ∧ launch (eligible true false true 1 1 10) = .stopped :=
  by decide

def weak (a s z : Nat) := decide (a ≤ s ∧ s ≤ z)

def seen (initial : Bool) (a s z k : Nat) :=
  decide (a < s ∧ s < z ∧ (initial = true → s < k ∧ k < z))

theorem misplaced :
    weak 100 260 300 = true ∧ weak 100 300 300 = true ∧
    seen true 100 260 300 120 = false ∧ seen true 100 300 300 120 = false := by decide

theorem preFailure (a s z k : Nat) (ok : seen true a s z k = true) :
    a < s ∧ s < k ∧ k < z := by
  simp [seen] at ok
  omega

theorem strict (i : Bool) (a s z k : Nat) (ok : seen i a s z k = true) :
    a < s ∧ s < z := by
  simp [seen] at ok
  exact ⟨ok.1,ok.2.1⟩

theorem intervalCannotBind :
    seen true 100 110 300 120 = true ∧ seen true 100 111 300 120 = true ∧
    (110,1) ≠ ((111,1) : Nat × Nat) := by decide

theorem bindsTimestamp {A B : Type} (digest : Nat × A → B)
    (inj : ∀ p q, digest p = digest q → p = q) (r : A) (s t : Nat)
    (same : digest (s,r) = digest (t,r)) : s = t := by
  exact congrArg Prod.fst (inj _ _ same)

def clocks (i : Nat) :=
  let a := i / 512
  let s := i / 64 % 8
  let z := i / 8 % 8
  let k := i % 8
  (seen false a s z k).toNat + 2*(seen true a s z k).toNat

def entry (i : Nat) :=
  (eligible (i%2 == 1) (i/2%2 == 1) (i/4%2 == 1) (i/8%8) (i/64%8) (i/512)).toNat

end Freeze
