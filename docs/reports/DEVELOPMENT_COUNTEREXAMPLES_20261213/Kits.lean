import Work

/- Two disjoint kit types. One unit of each named component per kit.
   No substitution, reuse or contention across types. -/
set_option autoImplicit false
namespace Kits

def assemble (a b c d t : Nat) : Prop :=
  ∃ x y, x ≤ a ∧ x ≤ b ∧ y ≤ c ∧ y ≤ d ∧ x+y = t

def total (a b c d : Nat) := min a b + min c d

theorem feasible (a b c d t : Nat) : assemble a b c d t ↔ t ≤ total a b c d := by
  unfold total
  constructor
  · rintro ⟨x,y,h1,h2,h3,h4,e⟩
    omega
  · intro h
    exact ⟨min t (min a b), t-min t (min a b), by omega,by omega,by omega,by omega,by omega⟩

theorem optimum (a b c d : Nat) :
    assemble a b c d (total a b c d) ∧ ¬assemble a b c d (total a b c d + 1) := by
  simp [feasible]

def assigned (byte a b c d : Nat) : Nat :=
  match byte%3 with
  | 0 => total a b c d
  | 1 => total a c b d
  | _ => total a d b c

theorem choose (v : Nat) : v%3 = 0 ∨ v%3 = 1 ∨ v%3 = 2 := by omega

theorem range (v a b c d : Nat) (ha : a ≤ 8) (hb : b ≤ 8)
    (hc : c ≤ 8) (hd : d ≤ 8) : assigned v a b c d ≤ 16 := by
  unfold assigned
  split <;> unfold total <;> omega

theorem notIdentifiedByOperands :
    0%8 = 8%8 ∧ assigned 0 2 2 1 1 = 3 ∧ assigned 8 2 2 1 1 = 2 := by decide

theorem sameAnswerStillPossible (i j a : Nat) :
    assigned i a a a a = assigned j a a a a := by
  unfold assigned
  split <;> split <;> rfl

theorem cannotAnswerWithoutMatching :
    ¬ ∃ result, assigned 0 2 2 1 1 = result ∧ assigned 1 2 2 1 1 = result := by
  rintro ⟨x,a,b⟩
  exact (by decide : assigned 0 2 2 1 1 ≠ assigned 1 2 2 1 1) (a.trans b.symm)

theorem distinctFromOtherTasks :
    assigned 0 3 3 3 3 ≠ Work.cells 3 3 3 3 ∧
    assigned 0 3 3 3 3 ≠ Work.finish 3 3 3 3 := by decide

def coded (n : Nat) := Work.row n (assigned 0) + 17 * Work.row n (assigned 1) +
                       289 * Work.row n (assigned 2)

theorem injectiveDigits (x y z : Nat) (hx : x ≤ 16) (hy : y ≤ 16) :
    let v := x+17*y+289*z
    v%17 = x ∧ v/17%17=y ∧ v/289=z := by dsimp; omega

end Kits
