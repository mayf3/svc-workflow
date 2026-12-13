import Std

/- Only an interrupted action with a native inquiry branch earns an
   additional invocation under its original key. Reservation persists until
   positive observation. This theorem does not predict any particular ACK. -/
set_option autoImplicit false
namespace Inquiry

inductive Verdict where
  | done | pending | hold
  deriving DecidableEq

def follow (allow : List Nat) : List Nat → Verdict
  | [] => .pending
  | c :: more =>
    if c = 0 then .done
    else if c ∈ allow then follow (allow.erase c) more
    else .hold

theorem completeFirst (a tail : List Nat) : follow a (0 :: tail) = .done := by
  simp [follow]

theorem missing (a tail : List Nat) {c : Nat} (nonzero : c ≠ 0) (unexpected : c ∉ a) :
    follow a (c :: tail) = .hold := by simp [follow,nonzero,unexpected]

theorem repeated (a tail : List Nat) (unique : a.Nodup) {c : Nat} (nonzero : c ≠ 0) :
    follow a (c :: c :: tail) = .hold := by
  by_cases ok : c ∈ a
  · have gone : c ∉ a.erase c := List.Nodup.not_mem_erase unique
    simp [follow,nonzero,ok,gone]
  · exact missing a _ nonzero ok

theorem shrinks (a : List Nat) {c : Nat} (h : c ∈ a) :
    (a.erase c).length < a.length := by
  have f := List.length_erase_of_mem h
  have p := List.length_pos_of_mem h
  omega

theorem positive (a xs : List Nat) (h : follow a xs = .done) : 0 ∈ xs := by
  induction xs generalizing a with
  | nil => simp [follow] at h
  | cons x rest ih =>
    by_cases f : x = 0
    · simp [f]
    by_cases g : x ∈ a
    · exact List.mem_cons_of_mem _ (ih _ (by simpa [follow,f,g] using h))
    · simp [follow,f,g] at h

theorem fixedReplayMisses :
    follow [74,78] [0] = .done ∧ follow [74,78] [74,0] = .done ∧
    follow [74,78] [78,74,0] = .done ∧ follow [74,78] [78,78,0] = .hold := by decide

/- Syntactic registry validation cannot establish that the named object
   exists, has the expected bytes, or is currently approved for use. -/
def available (registered present same authorized : Bool) :=
  registered && present && same && authorized

theorem dangling : available true false true true = false := by decide

theorem requireAll (a b c d : Bool) :
    available a b c d = true ↔ a = true ∧ b = true ∧ c = true ∧ d = true := by
  simp [available,and_assoc]

def coded (i : Nat) : Nat :=
  let code (n : Nat) := [0,73,74,78,79,99][n % 6]'(by simp; omega)
  let allowed := match i / 216 with
    | 0 => [79]
    | 1 => [73]
    | 2 => [74,78]
    | _ => []
  match follow allowed [code (i / 36),code (i / 6),code i] with
  | .done => 0
  | .pending => 1
  | .hold => 2

end Inquiry
