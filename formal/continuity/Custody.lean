import Std

/-! Recovery checks. Receipt identity and source authenticity are separate.
    Object tokens are issued by a trusted process and unique by assumption.
    The logical slot address is a tuple. Independent physical storage and
    atomic file replacement must be checked against real implementations. -/
set_option autoImplicit false

namespace Obligation.Custody

structure Slot where
  bundle : Nat
  part : Nat
  content : Nat
  deriving DecidableEq

def damage {A : Type} [DecidableEq A] (key : A) (s : A → Bool) :=
  fun k => if key = k then false else s k

theorem separate (old trial : Slot) (healthy : Slot → Bool)
    (distinct : old.bundle ≠ trial.bundle) :
    damage trial healthy old = healthy old := by
  have ne : trial ≠ old := fun h => distinct (congrArg Slot.bundle h.symm)
  simp [damage, ne]

theorem shared_file (readable : Nat → Bool) (h : readable 7 = true) :
    ∃ a b : Slot, a.bundle ≠ b.bundle ∧ readable a.content = true ∧
                  damage b.content readable a.content = false :=
  ⟨⟨1,0,7⟩,⟨2,0,7⟩,by decide,h,by simp [damage]⟩

theorem multiple_faults (old : Slot) (healthy : Slot → Bool)
    (failures : List Slot) (apart : ∀ k ∈ failures, old.bundle ≠ k.bundle) :
    (failures.foldl (fun files k => damage k files) healthy) old = healthy old := by
  induction failures generalizing healthy with
  | nil => rfl
  | cons k ks ih =>
    rw [List.foldl_cons, ih (damage k healthy) (by
      intro a ha
      exact apart a (by simp [ha]))]
    exact separate old k healthy (apart k (by simp))

structure Receipt where
  serial : Nat
  fact : Nat
  digest : Nat
  deriving DecidableEq

def localCheck (hash : Nat → Nat) (r : Receipt) : Prop := hash r.fact = r.digest

def bound (hash : Nat → Nat) (registry : Nat → Option Receipt) (r : Receipt) : Prop :=
  registry r.serial = some r ∧ localCheck hash r

theorem rehash_does_not_bind (hash : Nat → Nat) :
    ∃ issuer : Nat → Option Receipt, ∃ good bad : Receipt,
      bound hash issuer good ∧ localCheck hash bad ∧
      bad.serial = good.serial ∧ ¬ bound hash issuer bad := by
  refine ⟨fun _ => some ⟨1,1,hash 1⟩, ⟨1,1,hash 1⟩, ⟨1,2,hash 2⟩, ?_⟩
  simp [bound,localCheck]

theorem same_issuer_slot {reg : Nat → Option Receipt} {hash : Nat → Nat} {a b : Receipt}
    (ra : bound hash reg a) (rb : bound hash reg b) (e : a.serial = b.serial) : a = b := by
  apply Option.some.inj
  exact ra.1.symm.trans ((congrArg reg e).trans rb.1)

structure Time where
  issued : Nat
  observed : Nat
  validFrom : Nat
  seenUntil : Nat
  expires : Nat

def valid (t : Time) (now : Nat) : Prop :=
  t.issued ≤ t.observed ∧ t.observed ≤ now ∧ t.validFrom ≤ now ∧
  now < t.seenUntil ∧ now < t.expires

theorem window_iff (t : Time) (now : Nat) : valid t now ↔
    t.issued ≤ t.observed ∧ max t.observed t.validFrom ≤ now ∧
    now < min t.seenUntil t.expires := by
  unfold valid
  omega

theorem stale_before_issue {t : Time} (prior : t.observed < t.issued) :
    ∀ n, ¬ valid t n := fun _ v => (Nat.not_le_of_gt prior) v.1

theorem now_alone_insufficient :
    ∃ t : Time, t.issued ≤ 10 ∧ t.validFrom ≤ 10 ∧ 10 < t.expires ∧
    t.observed ≤ 10 ∧ 10 < t.seenUntil ∧ ¬ valid t 10 := by
  exact ⟨⟨10,9,10,20,20⟩, by unfold valid; decide⟩

/-- The specific previous-slot model sampled in the real daily cron probe.
    It does not assert a precision bound for other engines or rules. -/
def pastBucket (slot elapsed : Nat) : Bool :=
  decide (slot < (slot * 1000 + elapsed) / 1000)

theorem bucket_iff (s d : Nat) : pastBucket s d = true ↔ 1000 ≤ d := by
  simp only [pastBucket, decide_eq_true_eq]
  omega

theorem poll_after_boundary {poll : Nat → Nat} (bound : Nat)
    (covered : ∃ n, 1000 ≤ poll n ∧ poll n ≤ 1000 + bound) (slot : Nat) :
    ∃ n, pastBucket slot (poll n) = true ∧ poll n ≤ 1000 + bound := by
  obtain ⟨n,l,h⟩ := covered
  exact ⟨n,(bucket_iff slot _).2 l,h⟩

end Obligation.Custody
