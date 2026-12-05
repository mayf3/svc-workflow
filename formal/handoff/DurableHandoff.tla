-------------------------- MODULE DurableHandoff --------------------------
EXTENDS Naturals
(*
Proposed investigation, with no product authority or production refinement claim.
One accepted A -> B transition, one original attempt and one escalation. Exact
represents the complete (Domain, instance, Visit, dispatchIntentId, assignee)
binding. OtherIntent differs only by intent. OtherActor differs only by agent.
Person, resolver and B are distinct roles. Authenticated identity, atomic writes
and original-key readback are trusted inputs. Starts count durable first admissions,
not dispatch packets, executions or business acceptance.

Available permits infinitely many crashes and losses. Each named action in Fair
has strong fairness: if enabled infinitely often, it eventually runs. In
particular an always-dropped message or an indefinitely starved recipient does
not satisfy fair delivery. No HR actor or global READY scan occurs in Next.
*)
CONSTANT Variant
VARIABLE s
vars == <<s>>
Exact == "B/visit/intent"
OtherIntent == "B/visit/other-intent"
OtherActor == "other/visit/intent"
Empty == "none"
Signals == {Exact, OtherIntent, OtherActor}
Kinds == {"ordinary","technical","unknown","decision","new-grant","recipient-only-fact"}
NeedsPerson == s.kind \in {"decision","new-grant","recipient-only-fact"}
Person == "bound-person"
Phases == {"before","working","technical-repair","unknown","readback","question",
           "visible","answered","resolved","resumed","expired","declined","continued"}

Init == \E k \in Kinds :
  s = [kind |-> k, up |-> TRUE, eligible |-> TRUE, permit |-> TRUE,
       accepted |-> FALSE, duty |-> Empty, wire |-> Empty,
       first |-> Empty, consumedWire |-> Empty, starts |-> 0, acked |-> FALSE, phase |-> "before",
       shownTo |-> Empty, answeredBy |-> Empty, resolveReceipt |-> FALSE,
       invalidSeen |-> FALSE]

(* A's acceptance and its durable addressed duty are one commit. A crash before
this action leaves both absent. A crash after it loses only in-flight signals. *)
AcceptA == /\ s.up /\ ~s.accepted
           /\ s' = [s EXCEPT !.accepted = TRUE, !.duty = Exact, !.wire = Exact]
Crash == /\ s.up
         /\ s' = [s EXCEPT !.up = FALSE, !.wire = Empty,
                  !.duty = IF Variant = "lose-duty" THEN Empty ELSE @,
                  !.first = IF Variant = "lose-receipt" THEN Empty ELSE @]
Restart == ~s.up /\ s' = [s EXCEPT !.up = TRUE]
Drop == s.wire # Empty /\ s' = [s EXCEPT !.wire = Empty]
Noise == \E bad \in {OtherIntent,OtherActor} : s' = [s EXCEPT !.wire = bad]
ChangeEligibility == s' = [s EXCEPT !.eligible = ~@]
ChangePermit == s' = [s EXCEPT !.permit = ~@]

(* The named mailbox re-presents this specific k while its committed receipt
is unknown. This action addresses the same B and uses the same attempt identity. *)
Redeliver == /\ s.up /\ s.duty = Exact /\ s.wire # Exact
             /\ s' = [s EXCEPT !.wire = Exact]
(* Observe the message consumed by a fresh admission independently of the
receipt written under the target key. This distinguishes misrouted traffic
even when a faulty receiver stamps the expected identity on its receipt. *)
Admit == /\ s.up /\ s.accepted /\ s.eligible /\ s.starts < 2
         /\ (s.wire = Exact \/ (Variant = "admit-other-intent" /\ s.wire = OtherIntent))
         /\ s' = [s EXCEPT !.wire = Empty, !.first = Exact,
                  !.consumedWire = IF s.first = Exact THEN @ ELSE s.wire,
                  !.starts = IF s.first = Exact THEN @ ELSE @+1,
                  !.phase = IF s.phase = "before" THEN "working" ELSE @]
(* An unknown response or an unrelated signal leaves the duty outstanding.
Only authoritative readback of B's exact durable first receipt retires it. *)
AckOriginal == /\ s.up /\ s.duty = Exact /\ s.first = Exact
               /\ s' = [s EXCEPT !.duty = Empty, !.acked = TRUE]

Route == /\ s.up /\ s.phase = "working"
         /\ s' = [s EXCEPT !.phase = CASE NeedsPerson -> "question"
                         [] s.kind = "technical" -> IF Variant = "technical-as-person" THEN "question" ELSE "technical-repair"
                         [] s.kind = "unknown" -> "unknown"
                         [] OTHER -> "continued"]
(* Fix denotes verified repair, not just a poll observing the same failure.
There is no fairness assumption forcing a repair or an effect observation. *)
Fix == /\ s.up /\ s.permit /\ s.phase = "technical-repair"
       /\ s' = [s EXCEPT !.phase = "continued"]
ReadbackReady == /\ s.up /\ s.phase = "unknown"
                 /\ s' = [s EXCEPT !.phase = "readback"]
(* A positive or sealed-absent observation for the original effect is an
external input. Permanent UNKNOWN permits infinite stuttering in "readback". *)
ReadOriginalEffect(result) ==
  /\ s.up /\ s.phase = "readback"
  /\ s' = [s EXCEPT !.phase = IF result = "observed" THEN "continued" ELSE "technical-repair"]

(* One durable question slot keyed by original escalation. Opening or replaying
the UI never manufactures a response. Human timing and choice have no fairness
assumption. The happy-path promise begins only with an actual verified answer. *)
Show == /\ s.up /\ s.phase = "question"
        /\ s' = [s EXCEPT !.phase = "visible", !.shownTo = Person]
Answer == /\ s.up /\ s.phase = "visible" /\ s.shownTo = Person
          /\ s' = [s EXCEPT !.phase = "answered", !.answeredBy = Person]
RejectOrExpire == /\ s.up /\ s.phase \in {"visible","answered"}
                  /\ \E out \in {"expired","declined"} : s' = [s EXCEPT !.phase = out]
BadAnswer == /\ s.up /\ s.phase = "visible"
             /\ s' = [s EXCEPT !.invalidSeen = TRUE,
                      !.answeredBy = IF Variant = "trust-wrong-answer" THEN "other-person" ELSE @,
                      !.phase = IF Variant = "trust-wrong-answer" THEN "answered" ELSE @]
(* permit is fresh Svc authority: still-current case/Visit/Owner relationship,
applicable managed REVIEW guard, and resumption eligibility. Resolve and resume
are separate commits. Only the former creates the specific Svc credential. *)
Resolve == /\ s.up /\ s.permit /\ s.phase = "answered"
           /\ s' = [s EXCEPT !.phase = "resolved", !.resolveReceipt = TRUE]
Resume == /\ s.up /\ s.permit /\ s.phase = "resolved" /\ s.resolveReceipt
          /\ s' = [s EXCEPT !.phase = "resumed"]

Next == AcceptA \/ Crash \/ Restart \/ Drop \/ Noise \/ ChangeEligibility \/ ChangePermit
     \/ Redeliver \/ Admit \/ AckOriginal \/ Route \/ Fix \/ ReadbackReady
     \/ ReadOriginalEffect("observed") \/ ReadOriginalEffect("sealed-absent")
     \/ Show \/ Answer \/ RejectOrExpire \/ BadAnswer \/ Resolve \/ Resume
Fair == SF_vars(AcceptA) /\ SF_vars(Redeliver) /\ SF_vars(Admit) /\ SF_vars(AckOriginal)
     /\ SF_vars(Route) /\ SF_vars(Show) /\ SF_vars(Resolve) /\ SF_vars(Resume)
SafetySpec == Init /\ [][Next]_vars
Spec == SafetySpec /\ Fair
Available == []<>s.up
StableEligible == <>[]s.eligible
StablePermit == <>[]s.permit
NotWithdrawn == [](s.phase \notin {"expired","declined"})

Types == /\ s.kind \in Kinds /\ s.wire \in Signals \cup {Empty}
         /\ s.duty \in {Empty,Exact} /\ s.first \in {Empty,Exact}
         /\ s.starts \in 0..2 /\ s.phase \in Phases /\ s.consumedWire \in Signals \cup {Empty}
AtMostOnce == s.starts <= 1
OriginalWire == s.starts > 0 => s.consumedWire = Exact
ExactDuty == /\ (s.accepted /\ ~s.acked => s.duty = Exact)
             /\ (s.starts > 0 => s.accepted)
             /\ (s.acked => s.first = Exact /\ s.starts = 1)
SafeHuman == /\ (s.shownTo # Empty => NeedsPerson /\ s.shownTo = Person)
             /\ (s.answeredBy # Empty => s.shownTo = Person /\ s.answeredBy = Person)
             /\ (s.phase \in {"resolved","resumed"} => s.resolveReceipt /\ s.answeredBy = Person)
             /\ (s.phase \in {"expired","declined"} => ~s.resolveReceipt)
             /\ (s.phase \in {"technical-repair","unknown","readback"} => ~NeedsPerson)
(* Invariants can be checked on SafetySpec without fairness. The liveness
formulas below are checked on Spec under the stated environment assumptions. *)
FirstAdmission == (Available /\ StableEligible) => (<>(s.accepted) /\ (s.accepted ~> (s.starts = 1)))
CommitReadback == Available => ((s.starts = 1) ~> s.acked)
(* Progress here is reaching a named technical disposition. Actual repair
requires evidence and permission; no theorem promises that it succeeds. *)
TechnicalGetsRepair == (Available /\ s.kind = "technical")
                      => ((s.starts = 1) ~> (s.phase \in {"technical-repair","continued"}))
PersonSeesDuty == (Available /\ NeedsPerson) => ((s.starts = 1) ~> (s.shownTo = Person))
AnswerCanResume == (Available /\ StablePermit /\ NotWithdrawn)
                   => ((s.answeredBy = Person) ~> (s.phase = "resumed"))
(* Negated reachability probe: TLC must find an execution that saw an invalid
answer, admitted B only once, received its exact ACK and then legally resumed. *)
NoPositiveWitness == ~(s.invalidSeen /\ s.acked /\ s.starts = 1 /\ s.phase = "resumed")
NoFalseSuccess == []((s.phase \in {"expired","declined"}) => [](s.phase # "resumed"))
=============================================================================
