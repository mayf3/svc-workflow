import Std

/- A semantic map comparison may forget order. A byte-exact model call
   cannot rely on that equivalence unless rendering factors through a
   single deterministic normal form. Unknown keys are excluded by the
   independent schema boundary. No claims about hash injectivity. -/
set_option autoImplicit false
namespace Prompt

abbrev Row := List (Nat × Nat)

def get (r : Row) (k : Nat) : Option Nat := r.lookup k

def normalize (keys : List Nat) (r : Row) : List (Nat × Option Nat) :=
  keys.map fun k => (k,get r k)

theorem orderCounterexample :
    ∃ a b : Row, a ≠ b ∧ (∀ k, get a k = get b k) ∧ normalize [0,1] a = normalize [0,1] b := by
  refine ⟨[(1,2),(0,3)],[(0,3),(1,2)],by decide,?_,by decide⟩
  intro k
  match k with
  | 0 => rfl
  | 1 => rfl
  | _ + 2 => simp [get,List.lookup]

theorem sameReads (keys : List Nat) {a b : Row}
    (h : ∀ k ∈ keys, get a k = get b k) : normalize keys a = normalize keys b := by
  unfold normalize
  exact List.map_congr_left (by intro k hk; simp [h k hk])

theorem renderStable {B : Type} (render : List (Nat × Option Nat) → B)
    (keys : List Nat) {a b : Row} (h : ∀ k ∈ keys, get a k = get b k) :
    render (normalize keys a) = render (normalize keys b) :=
  congrArg render (sameReads keys h)

theorem normalReflects {keys : List Nat} {a b : Row}
    (eq : normalize keys a = normalize keys b) : ∀ k ∈ keys, get a k = get b k := by
  intro k hk
  have inA : (k,get a k) ∈ normalize keys a := List.mem_map.mpr ⟨k,hk,rfl⟩
  rw [eq] at inA
  obtain ⟨j,_,hj⟩ := List.mem_map.mp inA
  cases Prod.mk.inj hj with
  | intro e f => subst j; exact f.symm

theorem incompleteKeys : ∃ a b : Row,
    normalize [0] a = normalize [0] b ∧ get a 1 ≠ get b 1 :=
  ⟨[(0,2),(1,3)],[(0,2),(1,4)],by decide⟩

/- Archive equality must be tested on the bytes actually delivered. -/
theorem splitRender {A B C : Type} (encode : A → B) (left right : A → C)
    {a b : A} (h : encode a = encode b) (d : left a ≠ right b) :
    ¬ ∃ render : B → C, left = render ∘ encode ∧ right = render ∘ encode := by
  rintro ⟨f,rfl,rfl⟩
  exact d (congrArg f h)

/- The wire format has arrays. Distinguish a language-specific tuple
   from an array when checking an in-memory value after a round trip. -/
inductive Shape where
  | tuple (k v : Nat)
  | array (k v : Nat)
  deriving DecidableEq

def wire : Shape → Shape
  | .tuple k v => .array k v
  | .array k v => .array k v

theorem representationMismatch (k v : Nat) :
    wire (.tuple k v) ≠ .tuple k v ∧ wire (.tuple k v) = wire (.array k v) := by
  simp [wire]

theorem reReadable (s : Shape) : wire (wire s) = wire s := by cases s <;> rfl

end Prompt
