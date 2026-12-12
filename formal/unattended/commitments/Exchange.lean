import Std

/-!
A read contract for the isolated exchange. The reproduction intentionally
uses identical bytes twice. It does not assume a collision of SHA-256.
Availability is conditional on continuing permission and non-expiry.
-/
set_option autoImplicit false
namespace Exchange

def allowed : List String := ["artifactId","workbenchId","sha256","rootInstanceId",
  "rootVisitId","version","sizeBytes","mediaType"]
def required : List String := ["mode","sourcePath","sha256"]

def thin (fields : List String) := ∀ k ∈ fields, k ∈ allowed
def envelope (fields : List String) := ∀ k ∈ required, k ∈ fields

/-- Necessary conditions alone already separate the two wire objects. This
does not rule out a new authorized adapter or a new definition. -/
theorem no_direct_object (fields : List String) (reference : thin fields) :
    ¬ envelope fields := by
  intro wrapper
  have present := wrapper "mode" (by decide)
  have impossible := reference "mode" present
  exact (by decide : "mode" ∉ allowed) impossible

theorem reference_rejected : ¬ envelope allowed :=
  no_direct_object _ (fun _ h => h)

structure Ref where
  workbench : Nat
  artifact : Nat
  root : Nat
  visit : Nat
  version : Nat
  digest : Nat
  deriving DecidableEq, Repr

inductive Status where
  | missing | wrongRoot | wrongVersion | ok
  deriving DecidableEq, Repr

/-- Projection after byte format, current access and non-expiry checks. -/
abbrev Memory := Nat → Option Ref
def empty : Memory := fun _ => none
def put (s : Memory) (r : Ref) : Memory :=
  fun d => if d = r.digest then some r else s d

def get (s : Memory) (r : Ref) : Status :=
  match s r.digest with
  | none => .missing
  | some actual =>
    if actual.root ≠ r.root then .wrongRoot
    else if actual.version ≠ r.version then .wrongVersion
    else .ok

theorem immediate (s : Memory) (r : Ref) : get (put s r) r = .ok := by
  simp [get,put]

theorem fresh_store_loses (s : Memory) (r : Ref) :
    get (put s r) r = .ok ∧ get empty r = .missing :=
  ⟨immediate s r,rfl⟩

theorem equal_bytes_other_root (s : Memory) (a b : Ref)
    (same : a.digest = b.digest) (diff : b.root ≠ a.root) :
    get (put (put s a) b) a = .wrongRoot ∧ get (put (put s a) b) b = .ok := by
  exact ⟨by simp [get,put,same,diff],immediate _ _⟩

theorem equal_bytes_other_version (s : Memory) (a b : Ref)
    (same : a.digest = b.digest) (root : b.root = a.root) (diff : b.version ≠ a.version) :
    get (put (put s a) b) a = .wrongVersion := by simp [get,put,same,root,diff]

/-- A proposed logical catalog. The byte store may still deduplicate content.
A binding is append-only, keyed by every scope component. A verified commit
must survive a restart. A matching independent digest is an external input. -/
abbrev Bytes := List UInt8
abbrev Catalog := Ref → Option Bytes

def save (s : Catalog) (r : Ref) (v : Bytes) (verified : Bool) : Catalog :=
  if verified ∧ v ≠ [] ∧ s r = none then
    fun x => if x = r then some v else s x
  else s

def fetch (s : Catalog) (r : Ref) (grant live : Bool)
    (check : Ref → Bytes → Bool) : Option Bytes :=
  if grant && live then (s r).filter (check r) else none

theorem saved (s : Catalog) (r : Ref) (v : Bytes)
    (new : s r = none) (nonempty : v ≠ []) :
    save s r v true r = some v := by simp [save,new,nonempty]

theorem old_pointer_stable (s : Catalog) (r u : Ref) (v w : Bytes)
    (had : s r = some v) (ok : Bool) : save s u w ok r = some v := by
  unfold save
  split
  · rename_i h
    have diff : r ≠ u := by
      intro eq
      rw [eq,h.2.2] at had
      contradiction
    simp [diff,had]
  · exact had

theorem still_readable (s : Catalog) (r u : Ref) (v w : Bytes)
    (had : s r = some v) (ok : Bool) (check : Ref → Bytes → Bool)
    (same : check r v = true) :
    fetch (save s u w ok) r true true check = some v := by
  simp [fetch,old_pointer_stable s r u v w had ok,Option.filter,same]

theorem no_material_without_rights (s : Catalog) (r : Ref)
    (grant live : Bool) (check : Ref → Bytes → Bool) (bad : grant = false ∨ live = false) :
    fetch s r grant live check = none := by
  rcases bad with h|h <;> simp [fetch,h]

theorem reverify (s : Catalog) (r : Ref) (v : Bytes)
    (grant live : Bool) (check : Ref → Bytes → Bool)
    (readback : fetch s r grant live check = some v) :
    grant = true ∧ live = true ∧ s r = some v ∧ check r v = true := by
  cases h : s r with
  | none => simp [fetch,h] at readback
  | some w =>
    cases grant <;> cases live <;> cases ht : check r w <;>
      simp [fetch,h,Option.filter,ht] at readback
    subst v
    simp [ht]

/-- 'Durable' is an assumption on the external persistence boundary, stronger
than successful retrieval from the current in-memory object. -/
theorem restart_not_magic (before after : Catalog) (r : Ref) (v : Bytes)
    (grant live : Bool) (check : Ref → Bytes → Bool) (known : before r = some v) :
    fetch after r grant live check = some v ↔
      after r = before r ∧ grant = true ∧ live = true ∧ check r v = true := by
  constructor
  · intro yes
    obtain ⟨g,l,stored,ok⟩ := reverify after r v grant live check yes
    exact ⟨stored.trans known.symm,g,l,ok⟩
  · rintro ⟨eq,rfl,rfl,ok⟩
    simp [fetch,eq,known,Option.filter,ok]

end Exchange
