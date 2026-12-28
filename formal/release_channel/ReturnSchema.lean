import Std
set_option autoImplicit false

/- CTR-SD-005, CTR-RSC-001. A model of the supported product fragment,
   not an implementation of JSON Schema. V contains only canonical UUIDs.
   Other predicates can inspect the entire remaining record, never the
   concrete UUID. The Rust recognizer must establish that restriction.
   For the size argument, see docs/return-schema-preflight.md. -/
namespace ReturnSchema

-- Interpret business names after removing the three reserved keys.
inductive Key where
  | visit | reasonCode | reason | business (name : String)

def engine : Key → Prop
  | .business _ => False
  | _ => True

inductive Business where
  | scalar (s : String)
  | strings (xs : List String)

structure Body where
  code : String
  reason : String
  business : String → Option Business

def present (b : Body) : Key → Prop
  | .business k => (b.business k).isSome
  | _ => True

def build (required : Key → Prop) [DecidablePred required]
    (code reason : String) (data : String → Business) : Body :=
  ⟨code, reason, fun k => if required (.business k) then some (data k) else none⟩

-- Exact key domain, including overlaps when the schema requires engine keys.
theorem exactDomain (r : Key → Prop) [DecidablePred r] (c t : String)
    (data : String → Business) (k : Key) :
    present (build r c t data) k ↔ engine k ∨ r k := by
  cases k with
  | business name =>
    by_cases h : r (.business name) <;> simp [present, build, engine, h]
  | _ => simp [present, engine]

theorem preservesBusiness (r : Key → Prop) [DecidablePred r] (c t : String)
    (data : String → Business) (k : String) (h : r (.business k)) :
    (build r c t data).business k = some (data k) := by
  simp [build, h]

theorem missingKey (r allowed : Key → Prop) (k : Key)
    (needed : engine k ∨ r k) (missing : ¬allowed k) :
    ¬∃ b : Body, (∀ j, present b j ↔ engine j ∨ r j) ∧ (∀ j, present b j → allowed j) := by
  rintro ⟨b, exactKeys, closed⟩
  exact missing (closed k ((exactKeys k).mpr needed))

-- Strings and arrays of strings only. Keys and string data are counted
-- independently of their JSON quoting. The total number of bytes of the
-- array elements excludes their JEntries. Padding belongs to the array.
structure ArrayPart where
  count : Nat
  bytes : Nat
  pad : Nat
  aligned : pad ≤ 3

def actualArrays : List ArrayPart → Nat
  | [] => 0
  | x :: xs => x.pad + 4 + 4 * x.count + x.bytes + actualArrays xs

def capArrays : List ArrayPart → Nat
  | [] => 0
  | x :: xs => 7 + 4 * x.count + x.bytes + capArrays xs

theorem alignmentBound (xs : List ArrayPart) : actualArrays xs ≤ capArrays xs := by
  induction xs with
  | nil => exact Nat.le_refl _
  | cons x _ ih =>
    have h := x.aligned
    simp only [actualArrays, capArrays]
    omega

-- A schedule records how many alignment bytes are encountered. It does not
-- require the same order of object members or the same padding for two UUIDs.
inductive SameContents : List ArrayPart → List ArrayPart → Prop
  | nil : SameContents [] []
  | cons {a b : ArrayPart} {xs ys : List ArrayPart}
      (n : a.count = b.count) (u : a.bytes = b.bytes) (rest : SameContents xs ys) :
      SameContents (a :: xs) (b :: ys)

theorem scheduleIndependent {xs ys : List ArrayPart} (h : SameContents xs ys) :
    capArrays xs = capArrays ys := by
  induction h with
  | nil => rfl
  | cons n u _ ih => simp only [capArrays, n, u, ih]

def fixedCost (pairs keyBytes scalarOther uuidBytes : Nat) : Nat :=
  8 + 8 * pairs + keyBytes + scalarOther + uuidBytes

def cap (pairs keyBytes scalarOther : Nat) (xs : List ArrayPart) : Nat :=
  fixedCost pairs keyBytes scalarOther 36 + capArrays xs

theorem allPaddingAndUUIDs (pairs keys other : Nat) {xs ys : List ArrayPart}
    (unchanged : SameContents xs ys) (u : Nat) (fixed : u = 36) :
    fixedCost pairs keys other u + actualArrays ys ≤ cap pairs keys other xs := by
  unfold cap
  rw [fixed, scheduleIndependent unchanged]
  exact Nat.add_le_add_left (alignmentBound ys) _

def limit : Nat := 1048576

-- A conservative proof for all UUIDs. This does not claim that a compact
-- JSON check proves the binary bound or conversely. It explicitly requires
-- the two separate bridge hypotheses from the real serialization functions.
theorem bothSizes {V : Type} (pairs keys other quotedRest : Nat)
    (xs : List ArrayPart) (sched : V → List ArrayPart)
    (compact binary : V → Nat)
    (flat : ∀ v, compact v = quotedRest + 36)
    (stored : ∀ v, binary v ≤ fixedCost pairs keys other 36 + actualArrays (sched v))
    (same : ∀ v, SameContents xs (sched v))
    (jsonFits : quotedRest + 36 ≤ limit)
    (pgFits : cap pairs keys other xs ≤ limit) :
    ∀ v, compact v ≤ limit ∧ binary v ≤ limit := by
  intro v
  constructor
  · rw [flat v]
    exact jsonFits
  · exact Nat.le_trans (stored v)
      (Nat.le_trans (allPaddingAndUUIDs pairs keys other (same v) 36 rfl) pgFits)

-- The schema and basic non-size obligations on the independent fields can
-- be checked once. For each actual UUID, the same body (including every
-- business value) then provides an admissible pair at both size limits.
theorem everyVisit {V : Type} (r : Key → Prop) [DecidablePred r]
    (c t : String) (data : String → Business) (validBody : Body → Prop)
    (hc : c ≠ "") (ht : t ≠ "") (ok : validBody (build r c t data))
    (pairs keys other quotedRest : Nat)
    (xs : List ArrayPart) (sched : V → List ArrayPart)
    (wire storage : V → Body → Nat)
    (flat : ∀ v, wire v (build r c t data) = quotedRest + 36)
    (stored : ∀ v, storage v (build r c t data) ≤
       fixedCost pairs keys other 36 + actualArrays (sched v))
    (same : ∀ v, SameContents xs (sched v))
    (jsonFits : quotedRest + 36 ≤ limit)
    (pgFits : cap pairs keys other xs ≤ limit) :
    ∀ v : V, ∃ b : Body, (∀ k, present b k ↔ engine k ∨ r k) ∧
      (∀ k, r (.business k) → b.business k = some (data k)) ∧
      b.code ≠ "" ∧ b.reason ≠ "" ∧ validBody b ∧
      wire v b ≤ limit ∧ storage v b ≤ limit := by
  intro v
  refine ⟨build r c t data, exactDomain r c t data, preservesBusiness r c t data,
    hc, ht, ok, ?_⟩
  exact bothSizes pairs keys other quotedRest xs sched
    (fun u => wire u (build r c t data)) (fun u => storage u (build r c t data))
    flat stored same jsonFits pgFits v

-- Allowing a predicate to depend on the concrete visit defeats this argument.
theorem fixedIdIsInsufficient {V : Type} (a b : V) (distinct : b ≠ a) :
    (∃ v : V, v = a) ∧ ¬ (∀ v : V, v = a) :=
  ⟨⟨a, rfl⟩, fun all => distinct (all b)⟩

-- Four-key object from ACC-RSC-003, n > 0. It has 41 key bytes, three
-- scalar values occupying 36 + 1 + 1 bytes, and an array of empty strings.
def jsonCase (n : Nat) : Nat := 2 + 3 + 4 * 3 + 41 + 6 + 38 + 2 + 2 * n + (n - 1)
def pgCase (n : Nat) : Nat := cap 4 41 2 [⟨n, 0, 3, by decide⟩]

theorem exampleClosedForm (n : Nat) (positive : n > 0) :
    jsonCase n = 103 + 3*n ∧ pgCase n = 126 + 4*n := by
  simp only [jsonCase, pgCase, cap, fixedCost, capArrays]
  omega

theorem separatedInterval (n : Nat) (positive : n > 0) :
    jsonCase n ≤ limit ∧ limit < pgCase n ↔ 262113 ≤ n ∧ n ≤ 349491 := by
  obtain ⟨h,t⟩ := exampleClosedForm n positive
  rw [h,t]
  unfold limit
  omega

theorem observedPoints :
    jsonCase 1 = 106 ∧ pgCase 1 = 130 ∧
    jsonCase 270000 = 810103 ∧ pgCase 270000 = 1080126 := by decide

end ReturnSchema
