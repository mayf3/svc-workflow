import Std

/- Rejection information and sampling budgets. The proposal stream is
   arbitrary. In particular, distinct prompts need not yield distinct code. -/
set_option autoImplicit false
namespace Feedback

abbrev Values := Nat × Nat × Nat

def differences (expected actual : Values) : List (Nat × Nat) :=
  (if actual.1 = expected.1 then [] else [(0,actual.1)]) ++
  (if actual.2.1 = expected.2.1 then [] else [(1,actual.2.1)]) ++
  (if actual.2.2 = expected.2.2 then [] else [(2,actual.2.2)])

def coarse (expected actual : Values) : Bool := decide (actual ≠ expected)

theorem lostInformation :
    ∃ e a b, coarse e a = true ∧ coarse e b = true ∧
             differences e a ≠ differences e b :=
  ⟨(5,6,7),(2,6,7),(5,3,7),by decide⟩

theorem precise (e a : Values) : differences e a = [] ↔ a = e := by
  rcases e with ⟨x,y,z⟩
  rcases a with ⟨u,v,w⟩
  simp [differences]

def recover (expected : Values) (items : List (Nat × Nat)) : Values :=
  ((items.lookup 0).getD expected.1, (items.lookup 1).getD expected.2.1,
   (items.lookup 2).getD expected.2.2)

theorem sufficient (e a : Values) : recover e (differences e a) = a := by
  rcases e with ⟨x,y,z⟩
  rcases a with ⟨u,v,w⟩
  simp only [differences]
  split <;> split <;> split <;> simp_all [recover, List.lookup]

structure Rejection where
  proposal : Nat
  reasons : List (Nat × Nat)

def append (xs : List Rejection) (r : Rejection) := xs ++ [r]

def permit (xs : List Rejection) := xs.length < 4

def narrow (n : Nat) := decide (n = 1 ∨ n = 3)

theorem consumes (xs : List Rejection) (r : Rejection) (h : permit xs) :
    4 - (append xs r).length < 4 - xs.length := by
  simp only [permit] at h
  simp only [append, List.length_append, List.length_cons, List.length_nil]
  omega

theorem cannotReset (xs : List Rejection) (r : Rejection) (h : ¬ permit xs) :
    ¬ permit (append xs r) := by simp [permit, append] at *; omega

theorem keepPrefix (xs : List Rejection) (r : Rejection) :
    (append xs r).take xs.length = xs := by simp [append]

theorem distinguishAttempts (xs : List Rejection) (r : Rejection) :
    append xs r ≠ xs := by
  intro h
  have := congrArg List.length h
  simp [append] at this

/-- The same observed stream pattern as a repeated wrong program with a
    successful engine exit on each try. Exhaustion is a failed trial. -/
def won (ok : Nat → Bool) (outputs : List Nat) := (outputs.take 4).any ok

theorem repeatWitness :
    let seq := [0,1,0,2]
    seq.length = 4 ∧ seq[0]? = seq[2]? ∧
    won (fun n => n == 3) seq = false ∧
    won (fun n => n == 3) (seq ++ [3]) = false := by decide

theorem notComplete (xs : List Nat) (ok : Nat → Bool)
    (h : ∀ x ∈ xs, ok x = false) : won ok xs = false := by
  rw [won, List.any_eq_false]
  intro x hx k
  have e := h x (List.mem_of_mem_take hx)
  simp [e] at k

theorem needsProposal (xs : List Nat) (ok : Nat → Bool) :
    won ok xs = true ↔ ∃ x ∈ xs.take 4, ok x = true := by
  simp only [won, List.any_eq_true]

/-- Even a correct example can be followed by an incorrect answer off-sample. -/
theorem publicOnly (test : Nat) :
    ∃ f g : Nat → Nat, f test = g test ∧ f (test+1) ≠ g (test+1) := by
  exact ⟨id,fun _ => test,rfl,by simp⟩

def splitOK (mask i j : Nat) : Bool :=
  decide (0 < i ∧ i < mask ∧ i &&& mask = i ∧ j = mask ^^^ i)

theorem nonemptyChildren (mask i j : Nat) (h : splitOK mask i j = true) :
    0 < i ∧ i < mask ∧ 0 < j ∧ j < mask := by
  have p := of_decide_eq_true h
  rcases p with ⟨pos,lt,sub,rfl⟩
  have sub' : (mask ^^^ i) &&& mask = mask ^^^ i := by
    rw [Nat.and_xor_distrib_right, Nat.and_self, sub]
  have le : mask ^^^ i ≤ mask := by
    calc
      _ = (mask ^^^ i) &&& mask := sub'.symm
      _ ≤ mask := Nat.and_le_right
  have lower : mask ^^^ i ≠ 0 := by
    intro eq
    have h := congrArg (fun z : Nat => z ^^^ i) eq
    simp [Nat.xor_assoc] at h
    omega
  have upper : mask ^^^ i ≠ mask := by
    intro eq
    have h := congrArg (fun z : Nat => mask ^^^ z) eq
    simp [← Nat.xor_assoc] at h
    omega
  omega

theorem partition (mask i j : Nat) (h : splitOK mask i j = true) (n : Nat) :
    (i.testBit n && j.testBit n) = false ∧
    (i.testBit n || j.testBit n) = mask.testBit n := by
  have p := of_decide_eq_true h
  rcases p with ⟨_,_,sub,rfl⟩
  have e := congrArg (fun z : Nat => z.testBit n) sub
  simp only [Nat.testBit_and, Nat.testBit_xor] at *
  cases a : i.testBit n <;> cases b : mask.testBit n <;> simp_all

def bit (n : Nat) (b : Bool) := if b then n else 0

def coded (k : Nat) :=
  let i := k/16%16
  let j := k%16
  let m := k/256%16
  bit 1 (splitOK m i j) + bit 2 (narrow (k%4))

def triple (n : Nat) : Values := (n/16%4+1,n/4%4+1,n%4+1)

def diagnostics (k : Nat) :=
  let d := differences (triple (k/64)) (triple (k%64))
  (d.lookup 0).getD 0 + 5 * (d.lookup 1).getD 0 + 25 * (d.lookup 2).getD 0

theorem noCarry (x y z : Nat) (hx : x < 5) (hy : y < 5) :
    let s := x + 5*y + 25*z
    s%5 = x ∧ s/5%5 = y ∧ s/25 = z := by
  dsimp
  omega

end Feedback
