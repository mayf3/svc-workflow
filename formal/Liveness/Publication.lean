import Std

/- CTR-SWER-002 refines the blocked branch of Issued.read. A denial
   requires its own committed audit, including when authority was lost
   between the two observations. The service never publishes a second
   result if a positive comparison changed. An authenticated 4xx carries
   no evidence. An unavailable audit always fails closed with 5xx. -/
namespace Publication

inductive Path where
  | denied | revoked | stable | changed
  deriving DecidableEq

inductive Result where
  | success | refusal | unavailable
  deriving DecidableEq

-- The first audit is observed in a new transaction. Revocation commits
-- a second audit, then reads both records again at the last boundary.
def publish (p : Path) (first retained denial : Bool) : Result :=
  if first then
    match p with
    | .denied => .refusal
    | .revoked => if retained && denial then .refusal else .unavailable
    | .stable => .success
    | .changed => .unavailable
  else .unavailable

theorem success (p : Path) (f r d : Bool) :
    publish p f r d = .success ↔ p = .stable ∧ f = true := by
  cases p <;> cases f <;> cases r <;> cases d <;> decide

theorem refusal (p : Path) (f r d : Bool) :
    publish p f r d = .refusal ↔ f = true ∧
      (p = .denied ∨ p = .revoked ∧ r = true ∧ d = true) := by
  cases p <;> cases f <;> cases r <;> cases d <;> decide

theorem unavailable (p : Path) (f r d : Bool) :
    publish p f r d = .unavailable ↔ f = false ∨ p = .changed ∨
      p = .revoked ∧ (r = false ∨ d = false) := by
  cases p <;> cases f <;> cases r <;> cases d <;> decide

end Publication
