import Std
/-!
One original visit can have several successive assistance cases. The model
covers the failure path in which an authorized resolution and a new request
are committed, but no original submission is committed between them. Fields
of a request, interface schema and original business promise are different
sorts of evidence. The host must already have authenticated their sources.
-/
set_option autoImplicit false
namespace Obligation.Reentry

structure Key where
  domain : Nat
  root : Nat
  visit : Nat
  ticket : Nat
  deriving DecidableEq

/-- Other native admission and execution requirements are fixed affirmative
    in the positive vectors. This is only a necessary slice of readiness. -/
def mayResume (current receipt runner : Key) (pending settled latest : Bool) : Bool :=
  !pending && settled && latest && decide (receipt = current) && decide (runner = current)

theorem requiresCurrent (c r a : Key) (p s l : Bool) :
    mayResume c r a p s l = true ↔
    p = false ∧ s = true ∧ l = true ∧ r = c ∧ a = c := by
  simp [mayResume, and_assoc]

theorem newCase (c r a : Key) (p s l : Bool) (different : c.ticket ≠ r.ticket) :
    mayResume c r a p s l = false := by
  have ne : r ≠ c := fun h => different (congrArg Key.ticket h.symm)
  simp [mayResume, ne]

theorem pendingBlocks (c r a : Key) (s l : Bool) :
    mayResume c r a true s l = false := by rfl

theorem staleRunner (c r a : Key) (p s l : Bool) (ne : a ≠ c) :
    mayResume c r a p s l = false := by simp [mayResume, ne]

/-- Birth of a case and enrollment of the underlying workflow are independent.
    The single flag for matching intake includes exact linkage and binding.
    Absence of proof yields no positive receipt. -/
def taken (_caseManaged : Bool) (enrolled matchingIntake : Bool) :=
  enrolled && matchingIntake

theorem birthIsNotIntake (b i : Bool) :
    taken b false i = false ∧ taken b i false = false := by simp [taken]

theorem sameBirthDifferentIntake :
    taken true true true ≠ taken true false true := by decide

structure Work where
  key : Key
  promise : Nat
  version : Nat
  pending : Bool
  submitted : Nat
  fuel : Nat
  deadline : Nat
  deriving DecidableEq

/-- The receipt must belong to the active case. Re-reading it cannot close a successor. -/
def resolve (s : Work) (k : Key) : Work :=
  if s.pending && decide (s.key = k) then
    {s with pending := false, version := s.version + 1}
  else s

def request (s : Work) (next : Nat) : Work :=
  if s.pending then s else
    {s with key := {s.key with ticket := next}, pending := true, version := s.version + 1}

def turn (s : Work) (next : Nat) := request (resolve s s.key) next

theorem countedEvents (s : Work) (p : s.pending = true) (n : Nat) :
    turn s n = {s with key := {s.key with ticket := n}, version := s.version + 2, pending := true} := by
  simp [turn, resolve, request, p]

theorem oldReplay (s : Work) (p : s.pending = true) (n : Nat) (fresh : s.key.ticket ≠ n) :
    resolve (turn s n) s.key = turn s n := by
  have ne : {s.key with ticket := n} ≠ s.key :=
    fun h => fresh (congrArg Key.ticket h.symm)
  rw [countedEvents s p n]
  simp [resolve, ne]

def repeatCases (s : Work) : List Nat → Work
  | [] => s
  | n :: ns => repeatCases (turn s n) ns

def original (s : Work) :=
  (s.key.domain, s.key.root, s.key.visit, s.promise, s.submitted, s.fuel, s.deadline)

theorem sameDebt (s : Work) (p : s.pending = true) (ns : List Nat) :
    original (repeatCases s ns) = original s ∧
    (repeatCases s ns).pending = true ∧
    (repeatCases s ns).version = s.version + 2 * ns.length := by
  induction ns generalizing s with
  | nil => simp [repeatCases, p]
  | cons n ns ih =>
    have u := ih (turn s n) (by rw [countedEvents s p n])
    rw [repeatCases, u.1, u.2.1, u.2.2, countedEvents s p n, List.length_cons]
    simp [original]
    omega

theorem arbitraryActivity (s : Work) (p : s.pending = true) (limit : Nat) :
    ∃ t, original t = original s ∧ t.pending = true ∧ t.version > limit := by
  let ns := (List.range (limit + 1)).map (fun i => s.key.ticket + i + 1)
  have x := sameDebt s p ns
  refine ⟨repeatCases s ns, x.1, x.2.1, ?_⟩
  rw [x.2.2]
  simp [ns]
  omega

/-- A weak proposer may suggest the same local probe forever. Billing a
    *new* probe before trying it bounds attempts across any case churn. -/
def charge (s : Work) := {s with fuel := s.fuel - 1}

def attempts (s : Work) : List Nat → Work
  | [] => s
  | n :: ns => if s.fuel = 0 then s else attempts (turn (charge s) n) ns

theorem bounded (s : Work) (ns : List Nat) :
    (attempts s ns).fuel = s.fuel - ns.length ∧
    (attempts s ns).deadline = s.deadline := by
  induction ns generalizing s with
  | nil => simp [attempts]
  | cons n ns ih =>
    by_cases h : s.fuel = 0
    · simp [attempts, h]
    · have step := ih (turn (charge s) n)
      have cost : (turn (charge s) n).fuel = s.fuel - 1 ∧
          (turn (charge s) n).deadline = s.deadline := by
        cases p : s.pending <;> simp [turn, resolve, request, charge, p]
      rw [attempts, if_neg h, step.1, step.2, cost.1, cost.2, List.length_cons]
      simp [Nat.sub_sub, Nat.add_comm]

/-- Positive credit is decided on exact evidence for the original promise.
    A changed request or a successfully parsed API envelope cannot narrow it.
    Other material/authority/settlement requirements remain separate gates. -/
def credit (expected observed : Nat) (required delivered : List Nat)
    (accepted clear : Bool) : Bool :=
  accepted && clear && decide (expected = observed) &&
    decide required.Nodup && decide (required.Perm delivered)

theorem creditIff (x y : Nat) (r d : List Nat) (a c : Bool) :
    credit x y r d a c = true ↔
    a = true ∧ c = true ∧ x = y ∧ r.Nodup ∧ r.Perm d := by
  simp [credit, and_assoc]

theorem noShrink (x y : Nat) (r d : List Nat) (a c : Bool) (short : d.length < r.length) :
    credit x y r d a c = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  have same := ((creditIff x y r d a c).mp h).2.2.2.2.length_eq
  omega

theorem missingOutput (x y k : Nat) (r d : List Nat) (a c : Bool)
    (req : k ∈ r) (missing : k ∉ d) : credit x y r d a c = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  exact missing (((creditIff x y r d a c).mp h).2.2.2.2.mem_iff.mp req)

theorem currentOpenNoCredit (s : Work) (p : s.pending = true) (ns : List Nat)
    (seen : Nat) (r d : List Nat) (accepted : Bool) :
    credit s.promise seen r d accepted (!(repeatCases s ns).pending) = false := by
  simp [credit, (sameDebt s p ns).2.1]

theorem schemaAlone :
    ∃ (outstanding complete : List Nat), outstanding.length = 7 ∧ complete.length = 7 ∧
      credit 1 1 outstanding complete true true = true ∧
      credit 1 1 outstanding [1,2,3,4,5,6] true true = false ∧
      credit 1 1 outstanding [1,2,3,4,5,7] true true = false := by
  exact ⟨[1,2,3,4,5,6,7], [7,6,5,4,3,2,1], by decide⟩

end Obligation.Reentry
