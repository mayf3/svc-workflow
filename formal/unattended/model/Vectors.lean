import Lean.Data.Json
import Continuity
import Progress
import Isolation
import Witness
import Recovery

set_option autoImplicit false
open Unattended Unattended.Custody Lean

private def emit (xs : List (String × Json)) := IO.println (Json.mkObj xs).compress

private def moveName : Move → String
  | .repair => "repair"
  | .readOriginal => "readOriginal"
  | .reuse => "reuse"
  | .wait => "wait"
  | .collect => "collect"
  | .prompt => "prompt"
  | .checkResolution => "checkResolution"

private def classes : List (String × Kind) :=
  [("TECHNICAL", .technical), ("EFFECT_UNKNOWN", .unknownEffect),
   ("THIRD_PARTY_WAIT", .thirdParty), ("EXISTING_DECISION", .priorDecision),
   ("UNCLASSIFIED", .insufficient), ("PERSONAL_DECISION", .personal)]

def main : IO Unit := do
  for (name, kind) in classes do
    let n : Need := ⟨kind, true, true, true⟩
    let v : Visibility := ⟨true, true, true, true, true, true, false⟩
    emit [("type", toJson "route"), ("kind", toJson name),
          ("action", toJson (moveName (direct n v .prompt)))]
  for mask in [:128] do
    let v : Visibility := ⟨mask.testBit 0, mask.testBit 1, mask.testBit 2,
      mask.testBit 3, mask.testBit 4, mask.testBit 5, mask.testBit 6⟩
    emit [("type", toJson "view"), ("mask", toJson mask), ("visible", toJson (visible v))]
  let truth : Witness.Statement := ⟨7,3,11,2,9⟩
  for mask in [:32] do
    let observed : Witness.Statement := ⟨if mask.testBit 0 then 0 else 7,
      if mask.testBit 1 then 0 else 3, if mask.testBit 2 then 0 else 11,
      if mask.testBit 3 then 0 else 2, if mask.testBit 4 then 0 else 9⟩
    emit [("type", toJson "anchor"), ("mask", toJson mask),
          ("valid", toJson (Witness.agrees observed truth))]
  for mask in [:16] do
    let old := if mask.testBit 3 then [0] else [0,1]
    let yes := Recovery.renewal (mask.testBit 0) (mask.testBit 1) (fun _ => mask.testBit 2) old [1]
    emit [("type", toJson "renewal"), ("mask", toJson mask), ("renew", toJson yes)]
  let key : Key := ⟨1,1⟩
  let wait : Receipt := ⟨key, 10, 1, 91⟩
  let signed : Receipt := ⟨key, 11, 1, 92⟩
  let first := step key true .pending (.registerWait wait)
  let second := step key true first (.accept signed)
  let late := step key true second (.registerWait wait)
  let stale := step ⟨1,2⟩ true second (.registerWait wait)
  emit [("type", toJson "custody"),
        ("accepted", toJson (decide (second = .accepted signed))),
        ("late", toJson (decide (late = second))), ("stale", toJson (decide (stale = second))),
        ("noProof", toJson (decide (step key false .pending (.accept signed) = .pending)))]
  -- One healthy root among other slots that may never resolve.
  for width in [1:6] do
    for start in [:width] do
      for hint in [none, some 0, some 2, some 7] do
        let init : Isolation.Slot := ⟨Search.queue, start⟩
        let trace := (List.range (2 * width + 1)).map fun k =>
          (List.range k).foldl (fun s _ =>
            Isolation.rotate (width - 1) Search.second hint s) init
        emit [("type", toJson "share"), ("width", toJson width), ("start", toJson start),
              ("hint", toJson hint), ("ranks", toJson (trace.map (Search.rank ·.work))),
              ("wait", toJson (trace.map (·.wait)))]
  for n in [:8] do
    for answer in [:8] do
      for hint in [none,some 0,some 1,some 7,some 8] do
        let check : Search.Check := fun _ c => decide (answer = c)
        let init : Search.Queue := [⟨0, List.range n⟩]
        let trace := (List.range (n+1)).map fun k =>
          (List.range k).foldl (fun q _ => Search.tick check hint q) init
        emit [("type", toJson "search"), ("size", toJson n), ("answer", toJson answer),
              ("hint", toJson hint), ("ranks", toJson (trace.map Search.rank)),
              ("done", toJson (trace.map List.isEmpty))]

#print axioms Unattended.interrupt_iff
#print axioms Unattended.prompt_iff
#print axioms Unattended.unknown_only_reads
#print axioms Unattended.answer_withdraws_only
#print axioms Unattended.error_alone_impossible
#print axioms Unattended.randomized_bound
#print axioms Unattended.same_timeout_no_blind_replay
#print axioms Unattended.attention_overflow
#print axioms Unattended.Search.sound_completion
#print axioms Unattended.Search.chosen_requires_coverage
#print axioms Unattended.Search.finishes
#print axioms Unattended.Search.weak_recover_and_reset_failure
#print axioms Unattended.Search.false_positive_breaks_delivery
#print axioms Unattended.Search.missing_choice_stalls
#print axioms Unattended.Custody.final_across_trace
#print axioms Unattended.Custody.unproved_no_transfer
#print axioms Unattended.Custody.stale_no_transfer
#print axioms Unattended.Custody.same_request_cannot_change_meaning
#print axioms Unattended.Custody.repair_after_wait
#print axioms Unattended.Custody.old_wait_destroys_accepted
#print axioms Unattended.Custody.final_label_insufficient
#print axioms Proposed.TechnicalCustody.same_key_recovery_uses_original_tx
#print axioms Proposed.QuestionRevision.committed_answer_immutable
#print axioms Proposed.T7ClassificationComposition.rounds_exhaustion_never_creates_personal_card
#print axioms Unattended.Custody.catalog_iff_direct
#print axioms Unattended.Custody.answered_is_not_actionable
#print axioms Unattended.Custody.old_link_diverges
#print axioms Unattended.Search.repeated_wrong_never_finishes
#print axioms Unattended.Search.good_advice_one_tick_per_job
#print axioms Unattended.Recovery.renewal_iff
#print axioms Unattended.Recovery.used_once
#print axioms Unattended.Recovery.text_is_not_evidence
#print axioms Unattended.Recovery.artifact_is_insufficient
#print axioms Unattended.Recovery.readback_exact
#print axioms Unattended.Recovery.no_partial_cutover
#print axioms Unattended.Recovery.retry_converges
#print axioms Unattended.Search.memo_preserves_tick
#print axioms Unattended.Search.stale_memo_breaks_progress
