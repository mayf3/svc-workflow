import Continuity
import Progress

set_option autoImplicit false

namespace Unattended.Search

/-- A system that simply retries the advisory choice never finishes even
    on a two-item catalogue that includes a correct solution. -/
def adviceOnly (check : Check) (a : Advice) : Queue → Queue
  | [] => []
  | j :: js => if proposed check j a then js else j :: js

theorem repeated_wrong_never_finishes (n : Nat) :
    (List.range n).foldl (fun q _ => adviceOnly second (some 1) q) queue = queue := by
  induction n with
  | zero => rfl
  | succ n ih =>
    rw [List.range_succ, List.foldl_append, ih]
    rfl

/-- A reliable first proposal eliminates fallback work along this trace.
    This is a best case, never a reason to remove the independent check. -/
def accelerated (check : Check) (hint : Nat → Advice) : Nat → Queue → Queue
  | 0, jobs => jobs
  | _+1, [] => []
  | n+1, j :: jobs => accelerated check hint n (tick check (hint j.goal) (j :: jobs))

theorem good_advice_one_tick_per_job (check : Check) (hint : Nat → Advice) (jobs : Queue)
    (accurate : ∀ j ∈ jobs, proposed check j (hint j.goal) = true) :
    accelerated check hint jobs.length jobs = [] := by
  induction jobs with
  | nil => rfl
  | cons j js ih =>
    have good := accurate j (by simp)
    have rest := ih (fun x hx => accurate x (List.mem_cons_of_mem j hx))
    simpa [accelerated, tick, hit, good] using rest

/-- A negative memo is scoped to an unchanged pure check. It is not
    evidence about a later authority, an amended offer or a human. -/
def memoized (check rejected : Check) : Check :=
  fun g c => if rejected g c then false else check g c

theorem memo_preserves_tick (check rejected : Check)
    (current : ∀ g c, rejected g c = true → check g c = false)
    (q : Queue) (hint : Advice) :
    tick (memoized check rejected) hint q = tick check hint q := by
  have eq : memoized check rejected = check := by
    funext g c
    cases h : rejected g c with
    | false => simp [memoized, h]
    | true => simp [memoized, h, current g c h]
  rw [eq]

theorem stale_memo_breaks_progress :
    let q : Queue := [⟨9, [2]⟩]
    tick second none q = [] ∧ tick (memoized second second) none q ≠ [] := by decide

end Unattended.Search

namespace Unattended.Recovery

/-- The identifiers are verified editions, scoped to the actual case and
    question, never the prose of an advisory response. -/
def renewal (live authorized : Bool) (verified : Nat → Bool) (history proposal : List Nat) :=
  live && authorized && proposal.all verified && proposal.any (fun k => decide (k ∉ history))

theorem renewal_iff (l a : Bool) (v : Nat → Bool) (old offered : List Nat) :
    renewal l a v old offered = true ↔
      l = true ∧ a = true ∧ (∀ k ∈ offered, v k = true) ∧ (∃ k ∈ offered, k ∉ old) := by
  simp [renewal, List.all_eq_true, List.any_eq_true, and_assoc]

theorem used_once (l a : Bool) (v : Nat → Bool) (old issued replay : List Nat)
    (recycled : ∀ k ∈ replay, k ∈ issued) :
    renewal l a v (issued ++ old) replay = false := by
  cases ok : renewal l a v (issued ++ old) replay with
  | false => rfl
  | true =>
    obtain ⟨_, _, _, k, h, no⟩ := (renewal_iff _ _ _ _ _).mp ok
    exact (no (List.mem_append_left _ (recycled k h))).elim

theorem text_is_not_evidence (policy : String → Bool) (text : String) :
    ¬ (policy text = true ∧ policy text = false) :=
  Agent.Information.indistinguishable (fun _ : Bool => text) (fun truth choice => choice = truth)
    true false rfl (by simp) policy

inductive Point
  | beforeSend | resolved | submitted
  deriving DecidableEq

inductive Next
  | resolve | submit | finish
  deriving DecidableEq

def required : Point → Next
  | .beforeSend => .resolve
  | .resolved => .submit
  | .submitted => .finish

-- The same file is present before dispatch, after resolving, and after
-- a successful original submission. No file-only policy can recover.
theorem artifact_is_insufficient (policy : Bool → Next) :
    ¬ (policy true = required .beforeSend ∧ policy true = required .submitted) :=
  Agent.Information.indistinguishable (fun _ : Point => true)
    (fun point choice => choice = required point) .beforeSend .submitted rfl
    (by simp [required]) policy

/-- Only after validating original keys, Visit, authority, terminal state
    and operation termination. The absent/uncertain case affords no write. -/
def readback : Option Point → Option Next := Option.map required

theorem readback_exact (state : Option Point) (action : Next) :
    readback state = some action ↔ ∃ p, state = some p ∧ required p = action := by
  cases state <;> simp [readback]

def commit (active staged expected : Nat) (qualified : Bool) : Nat :=
  if qualified && decide (staged = expected) then staged else active

theorem no_partial_cutover (live stage expected : Nat) (passed : Bool)
    (mismatch : stage ≠ expected ∨ passed = false) : commit live stage expected passed = live := by
  rcases mismatch with h | h <;> simp [commit, h]

theorem retry_converges (live stage expected : Nat) (passed : Bool) :
    commit (commit live stage expected passed) expected expected true = expected := by
  simp [commit]

end Unattended.Recovery
