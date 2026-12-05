import RetryArithmetic
import OwnerKeyset

namespace SvcWorkflow.Reliability.SourceBindings

def sqlCounter (a : Int) : Int := (min (a + 1) 2147483647)
def sqlExponent (a : Int) : Int := (min (max (a + 1) 0) 10)
def sqlDelay (a : Int) : Nat := (min (((2 : Int).toNat) ^ (((min (max (a + 1) 0) 10) : Int).toNat)) 600)
def sqlCapIncrement (a : Int) : Int := (a + 1)

def producerPage (cursor : Option Nat) (firstRead wrapRead : List Nat) : List Nat :=
  if OwnerKeyset.query 64 cursor firstRead = [] ∧ cursor ≠ none
  then OwnerKeyset.query 64 none wrapRead
  else OwnerKeyset.query 64 cursor firstRead

def producerAdvance (cursor : Option Nat) (firstRead wrapRead : List Nat) : Option Nat :=
  (producerPage cursor firstRead wrapRead).getLast?

theorem sql_counter_matches_model (a : Int) : sqlCounter a = RetryArithmetic.nextCounter a := by rfl
theorem sql_exponent_matches_model (a : Int) :
    sqlExponent a = RetryArithmetic.clampedExponent a := by rfl
theorem sql_delay_matches_model (a : Int) : sqlDelay a = RetryArithmetic.delay a := by rfl
theorem sql_cap_comparison_matches_model (a cap : Int) :
    cap ≤ sqlCapIncrement a ↔ RetryArithmetic.capReached a cap := by rfl
theorem producer_selection_matches_two_read_model (cursor : Option Nat) (firstRead wrapRead : List Nat) :
    producerPage cursor firstRead wrapRead = OwnerKeyset.selected 64 cursor firstRead wrapRead := by rfl
theorem producer_advance_matches_two_read_model (cursor : Option Nat) (firstRead wrapRead : List Nat) :
    producerAdvance cursor firstRead wrapRead = OwnerKeyset.advance 64 cursor firstRead wrapRead := by rfl
theorem bound_counter_stays_i32 (a : Int) (h : RetryArithmetic.InI32 a) :
    RetryArithmetic.InI32 (sqlCounter a) := RetryArithmetic.full_i32_counter_remains_representable a h
theorem bound_delay_is_positive_and_capped (a : Int) :
    1 ≤ sqlDelay a ∧ sqlDelay a ≤ 600 := RetryArithmetic.delay_is_positive_and_capped a
theorem bound_page_has_at_most_sixty_four (cursor : Option Nat) (firstRead wrapRead : List Nat) :
    (producerPage cursor firstRead wrapRead).length ≤ 64 :=
  OwnerKeyset.selected_page_is_bounded 64 cursor firstRead wrapRead

end SvcWorkflow.Reliability.SourceBindings
