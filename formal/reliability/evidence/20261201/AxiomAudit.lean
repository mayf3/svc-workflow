import Lean
import RetryArithmetic
import OwnerKeyset
import SourceBindings
set_option warningAsError true
#print axioms SvcWorkflow.Reliability.RetryArithmetic.full_i32_increment_fits_i64
#print axioms SvcWorkflow.Reliability.RetryArithmetic.full_i32_counter_remains_representable
#print axioms SvcWorkflow.Reliability.RetryArithmetic.counter_is_monotone
#print axioms SvcWorkflow.Reliability.RetryArithmetic.unsaturated_increment_is_exact
#print axioms SvcWorkflow.Reliability.RetryArithmetic.maximum_counter_saturates
#print axioms SvcWorkflow.Reliability.RetryArithmetic.maximum_counter_is_not_exact_unbounded_count
#print axioms SvcWorkflow.Reliability.RetryArithmetic.clamped_exponent_is_nonnegative_and_at_most_ten
#print axioms SvcWorkflow.Reliability.RetryArithmetic.exponent_is_bounded_for_all_integers
#print axioms SvcWorkflow.Reliability.RetryArithmetic.power_is_bounded_before_delay_clamp
#print axioms SvcWorkflow.Reliability.RetryArithmetic.delay_is_positive_and_capped
#print axioms SvcWorkflow.Reliability.RetryArithmetic.negative_legacy_counter_uses_one_second
#print axioms SvcWorkflow.Reliability.RetryArithmetic.capped_from_ninth_prior_attempt
#print axioms SvcWorkflow.Reliability.RetryArithmetic.below_cap_exponent_is_exact
#print axioms SvcWorkflow.Reliability.RetryArithmetic.nonnegative_delay_matches_capped_exponential
#print axioms SvcWorkflow.Reliability.RetryArithmetic.saturation_preserves_every_representable_cap
#print axioms SvcWorkflow.Reliability.RetryArithmetic.maximum_counter_reaches_every_representable_cap
#print axioms SvcWorkflow.Reliability.RetryArithmetic.full_domain_boundary_vectors
#print axioms SvcWorkflow.Reliability.OwnerKeyset.query_without_cursor
#print axioms SvcWorkflow.Reliability.OwnerKeyset.query_rows_are_authoritative
#print axioms SvcWorkflow.Reliability.OwnerKeyset.selected_rows_come_from_one_read
#print axioms SvcWorkflow.Reliability.OwnerKeyset.selected_page_is_bounded
#print axioms SvcWorkflow.Reliability.OwnerKeyset.at_most_one_wrap_query
#print axioms SvcWorkflow.Reliability.OwnerKeyset.empty_start_does_not_wrap
#print axioms SvcWorkflow.Reliability.OwnerKeyset.empty_tail_wraps_once
#print axioms SvcWorkflow.Reliability.OwnerKeyset.prefix_missing_target_is_before_target
#print axioms SvcWorkflow.Reliability.OwnerKeyset.take_positive_is_nonempty
#print axioms SvcWorkflow.Reliability.OwnerKeyset.target_present_means_nonempty_page
#print axioms SvcWorkflow.Reliability.OwnerKeyset.last_selected_key_comes_from_one_read
#print axioms SvcWorkflow.Reliability.OwnerKeyset.rank_is_positive
#print axioms SvcWorkflow.Reliability.OwnerKeyset.rank_is_bounded_by_universe
#print axioms SvcWorkflow.Reliability.OwnerKeyset.missed_target_strictly_decreases_rank
#print axioms SvcWorkflow.Reliability.OwnerKeyset.target_selected_within_initial_rank
#print axioms SvcWorkflow.Reliability.OwnerKeyset.target_selected_within_finite_universe
#print axioms SvcWorkflow.Reliability.OwnerKeyset.failed_prefix_progress_vector
#print axioms SvcWorkflow.Reliability.OwnerKeyset.low_key_insertion_is_seen_on_wrap_vector
#print axioms SvcWorkflow.Reliability.OwnerKeyset.wrap_uses_an_independent_second_read_vector
#print axioms SvcWorkflow.Reliability.OwnerKeyset.restart_every_pass_can_starve_the_tail
#print axioms SvcWorkflow.Reliability.SourceBindings.sql_counter_matches_model
#print axioms SvcWorkflow.Reliability.SourceBindings.sql_exponent_matches_model
#print axioms SvcWorkflow.Reliability.SourceBindings.sql_delay_matches_model
#print axioms SvcWorkflow.Reliability.SourceBindings.sql_cap_comparison_matches_model
#print axioms SvcWorkflow.Reliability.SourceBindings.producer_selection_matches_two_read_model
#print axioms SvcWorkflow.Reliability.SourceBindings.producer_advance_matches_two_read_model
#print axioms SvcWorkflow.Reliability.SourceBindings.bound_counter_stays_i32
#print axioms SvcWorkflow.Reliability.SourceBindings.bound_delay_is_positive_and_capped
#print axioms SvcWorkflow.Reliability.SourceBindings.bound_page_has_at_most_sixty_four

open Lean in
run_elab do
  let env ← getEnv
  let modules : List String := ["RetryArithmetic", "OwnerKeyset", "SourceBindings"]
  let present := modules.filter fun module =>
    env.header.moduleNames.any fun name => name.toString == module
  let mut declarations : Array Json := #[]
  let mut unsafeNames : Array Json := #[]
  let mut partialNames : Array Json := #[]
  for (name, info) in env.constants do
    if let some index := env.getModuleIdxFor? name then
      let owner := env.header.moduleNames[index]!
      if modules.contains owner.toString then
        if info.isUnsafe || info.isPartial then
          if info.isTheorem then
            throwError "Cannot exclude a theorem from the audit: {name}"
          if info.isUnsafe then
            unsafeNames := unsafeNames.push (Json.str name.toString)
          else
            partialNames := partialNames.push (Json.str name.toString)
          continue
        let kind := match info with
          | .axiomInfo _ => "axiom"
          | .thmInfo _ => "theorem"
          | .defnInfo _ => "definition"
          | .opaqueInfo _ => "opaque"
          | .quotInfo _ => "quotient"
          | .inductInfo _ => "inductive"
          | .ctorInfo _ => "constructor"
          | .recInfo _ => "recursor"
        let axioms ← collectAxioms name
        declarations := declarations.push (Json.mkObj [
          ("name", Json.str name.toString),
          ("module", Json.str owner.toString),
          ("kind", Json.str kind),
          ("axioms", Json.arr (axioms.map fun axiomName => Json.str axiomName.toString))])
  IO.println ("RELIABILITY_COMPILED_AUDIT=" ++ (Json.mkObj [
    ("schema", Json.str "svc-reliability-compiled-audit/v1"),
    ("modules", Json.arr (present.toArray.map Json.str)),
    ("excluded_unsafe", Json.arr unsafeNames),
    ("excluded_partial", Json.arr partialNames),
    ("declarations", Json.arr declarations)]).compress)
