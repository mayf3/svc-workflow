import Duplicates
import Retention
import Resume
import Roster
import Chain
import Boot
import Effect
import Evidence
import Question
import Admission
import Exchange
import Routing
import Patrol
import Horizon
import Schedule
import Provenance

/-! Executable projections. No inputs are obtained from the network. -/
set_option autoImplicit false
open Duty Cohort Admission Worker

def bits := [false,true]
def flag (b : Bool) : String := if b then "1" else "0"

def four (run : Bool → Bool → Bool → Bool → IO Unit) : IO Unit := do
  for a in bits do
    for b in bits do
      for c in bits do
        for d in bits do
          run a b c d

def code (a b c d : Bool) := flag a ++ flag b ++ flag c ++ flag d

def updateLabel : Schedule.Verdict → String
  | .applied => "ok"
  | .denied => "access_denied"
  | .stale => "stale_target_conflict"

def scope : Scope := ⟨1,2,3,4,5,6,7,8,9⟩

def exchangeLabel : Exchange.Status → String
  | .missing => "ARTIFACT_NOT_FOUND"
  | .wrongRoot => "ROOT_MISMATCH"
  | .wrongVersion => "VERSION_MISMATCH"
  | .ok => "ok"

def optionFlag : Option Bool → String
  | none => "?"
  | some b => flag b

def auditCase (bound produced approved current : Bool) : Evidence.Audit :=
  let op : Research.ResponsibilityEvidence.Operation := ⟨100,1,2,9,10,8⟩
  let o : Research.ResponsibilityEvidence.Order := ⟨op,4,3,11,12⟩
  let registry := fun s => if bound && decide (s = scope) then some o else none
  let er : Research.ResponsibilityEvidence.Ref := ⟨11,7⟩
  let vr : Research.ResponsibilityEvidence.Ref := ⟨12,8⟩
  let j : Research.ResponsibilityEvidence.Journals := ⟨
    fun ref => if produced && decide (ref = er) then some ⟨op,.produced 13⟩ else none,
    fun ref => if decide (ref = vr) then some ⟨op,4,3,er,13,if approved then .approved else .rejected⟩ else none⟩
  ⟨registry,j,er,vr,13,true,true,!current,false⟩

def recoveryChecks : IO Unit := do
  for mask in [:16] do
    for n in [:8] do
      for i in [:4] do
        let length := Chain.costs[i]?.getD 0
        let ready := decide ((mask / 2^i) % 2 = 1)
        let x := Frontier.stage (Chain.links length) (Chain.supplied ready) n
        let amount := ((List.range length).filter fun j => x (j+1)).length
        IO.println s!"chain,{mask},{n},{i},{amount},{flag (!x 1)},{flag (x length)}"
  for applies in bits do
    for missed in [:7] do
      for budget in [:8] do
        let reads := List.replicate missed (none : Option Bool) ++ [some applies]
        let answer := Question.first (reads.take budget)
        IO.println s!"read,{flag applies},{missed},{budget},{optionFlag answer}"
  four fun bound produced approved current => do
    let a := auditCase bound produced approved current
    let doneOne := done scope (Evidence.index a)
    IO.println s!"journal,{code bound produced approved current},{flag doneOne}"
  let holder : Holder := ⟨scope,14,3,2,9,5⟩
  let g : Mandate := ⟨scope,true,true,1,3,false⟩
  let denial : Support := ⟨scope,⟨scope.operation,true,false⟩,true,false,false⟩
  let good : Effect.Request := ⟨holder,holder,2,g,denial,true⟩
  four fun fresh allowed unknown fenced => do
    let a := {good with expected := if fresh then holder else {holder with epoch := 2},
                        permission := {g with permits := allowed},
                        negative := {denial with inconsistent := unknown}, fenced := fenced}
    let x := Effect.execute scope.operation Effect.empty [a,a,a]
    let y := Effect.execute scope.operation x [good,a,good]
    let collision := Effect.lookup {scope with revision := 7} true y
    IO.println s!"effect,{code fresh allowed unknown fenced},{x.count},{y.count},{optionFlag (Effect.lookup scope true y)},{optionFlag (Effect.lookup scope false y)},{optionFlag collision}"
  let roster := [scope,{scope with root := 2},{scope with root := 3},{scope with root := 4}]
  let outstanding : Ledger := fun _ => none
  let paid : Ledger := fun s => some ⟨⟨s,⟨s.operation,true,true⟩,true,false,false⟩,true,true,true,0⟩
  let partialLedger : Ledger := fun s => if s.root = 2 then none else paid s
  let authority : Roster.Anchor := ⟨5,4,roster⟩
  let queries := [("noSource",none,authority),("emptyView",some authority,{authority with roots := []}),
      ("omitted",some authority,{authority with roots := roster.tail}),
      ("duplicate",some authority,{authority with roots := scope :: roster}),
      ("old",some authority,{authority with through := 3}),
      ("foreign",some authority,{authority with authority := 6}),
      ("reordered",some authority,{authority with roots := roster.reverse}),
      ("complete",some authority,authority)]
  for (label,source,listed) in queries do
    for allPaid in bits do
      let sample := Boot.Sample.seen 2 (if allPaid then paid else partialLedger)
      let result := ((Roster.report source listed 2 sample).map toString).getD "?"
      IO.println s!"roster,{label},{flag allPaid},{result}"
  for (label,sample) in [("unavailable",Boot.Sample.unavailable),("old",.seen 1 paid),
      ("unsettled",.seen 2 outstanding),("partial",.seen 2 partialLedger),("all",.seen 2 paid)] do
    let result := ((Boot.read roster 2 sample).map toString).getD "?"
    IO.println s!"boot,{label},{result}"

def resumeChecks : IO Unit := do
  for fresh in bits do
    for complete in bits do
      four fun same terminal cancelled archived => do
        let row : Duplicates.Row := ⟨if same then 1 else 2,1,4,terminal,cancelled,archived⟩
        let result := Duplicates.decideAt 1 fresh complete [row]
        let verdict := if result.isSome then flag (result.getD false) else "?"
        IO.println s!"dupe,{flag fresh}{flag complete}{code same terminal cancelled archived},{flag (Duplicates.live row)},{verdict}"
  for same in bits do
    for n in [:258] do
      let kept := Retention.hot 256 n same
      IO.println s!"retention,{flag same},{n},{flag kept},{flag (Retention.query kept)}"
  for (name,p,b) in [("settled",Resume.Primary.settled,false),("fallback",.evicted,true),
      ("evicted",.evicted,false),("lost",.restartLost,false),("absent",.absent,false),
      ("pending",.pending,true)] do
    for phase in [:6] do
      let (ok,due,approved) := Resume.trial p b phase
      IO.println s!"resume,{name},{phase},{flag ok},{flag due},{flag approved}"
  let a : Resume.Attempt := ⟨1,2,1,1,true⟩
  for n in [:7] do
    let (spent,s) := Resume.repeatLoop 5 (0,a) n
    IO.println s!"limits,{n},{spent},{s.generation},{s.baseline},{s.remaining},{flag (decide (spent < 5))}"

def main : IO Unit := do
  resumeChecks
  recoveryChecks
  for byAgent in [Patrol.Source.dispatcher,.repair] do
    let src := if byAgent == .dispatcher then "dispatch" else "repair"
    four fun due prereq held current => do
      let input : Routing.Input := ⟨due,prereq,held,false,true,false⟩
      let fresh : Patrol.View := ⟨scope,3,7,input⟩
      let expect := if current then fresh else {fresh with version := 6}
      IO.println s!"patrol,{src},{code due prereq held current},{flag (Patrol.attempt input byAgent)},{flag (Patrol.issue expect fresh byAgent)}"
  for ok in bits do
    for status in [200,201,204,299,300,409,503] do
      for matched in bits do
        IO.println s!"receipt,{flag ok},{status},{flag matched},{flag (Patrol.advanced ⟨ok,status,matched⟩)}"
  let old : Exchange.Ref := ⟨1,1,1,1,1,1⟩
  let stored := Exchange.put Exchange.empty old
  let tests := [Exchange.put stored old, Exchange.empty,
    Exchange.put stored {old with version := 2}, Exchange.put stored {old with root := 2}]
  for exchange in tests do
    IO.println s!"exchange,{exchangeLabel (Exchange.get exchange old)}"
  IO.println ("allowed," ++ String.intercalate "," Exchange.allowed)
  IO.println ("required," ++ String.intercalate "," Exchange.required)
  for active in bits do
    for available in bits do
      four fun due prereq policy agent => do
        let frame : Routing.Input := ⟨due,prereq,active,policy,agent,available⟩
        IO.println s!"route,{code due prereq active policy}{flag agent}{flag available},{flag (Routing.original frame)},{flag (Routing.intake frame)},{flag (Routing.progressRoute frame)}"
  for satisfied in bits do
    let reconcile := decide (Routing.decision satisfied .unknown = .reconcile)
    IO.println s!"unknown,{flag satisfied},{flag reconcile}"
  for e in [Edge.outline9,.outline10,.verdict9,.verdict10,.approval9,.approval10,.consent7,.readback7] do
    four fun a b c d =>
      IO.println s!"wire,{label e},{code a b c d},{flag (admits e ⟨a,b,c,d⟩)}"
  four fun a b c d =>
    IO.println s!"bytes,{code a b c d},{flag (intact ⟨a,b,c,d⟩)}"
  four fun trusted revoked conflict right =>
    let target := if right then scope else {scope with target := scope.target+1}
    let u : Support := ⟨target,⟨scope.operation,trusted,true⟩,true,revoked,conflict⟩
    let r : Cohort.Record := ⟨u,true,true,true,5⟩
    IO.println s!"goal,{code trusted revoked conflict right},{debt (fun _ => some r) [scope]}"
  for active in bits do
    for n in [1:7] do
      let r := repeatExpiry active n
      IO.println s!"worker,{flag active},{n},{r.epoch},{flag r.ledgerOpen},{flag r.effect.isNone},{r.wakes}"
  let last := repeatExpiry false 6
  let one := close last 6 true
  IO.println s!"close,{flag (!(close last 5 true).ledgerOpen)},{flag (!one.ledgerOpen)},{flag (decide (close one 6 true ≠ one))},{flag one.effect.isNone}"
  let j : Schedule.Job := ⟨12,1,1,22,9,90⟩
  let u := Schedule.own j 10 100
  let foreign := {u with actor := 2}
  let k := Schedule.change j u 24
  let rollback := Schedule.own k 9 90
  let r := Schedule.change k rollback 26
  let verdict := fun (x : Schedule.Job) (y : Schedule.Update) => updateLabel (Schedule.verdict x y)
  IO.println s!"schedule,{verdict j foreign},{verdict j u},{verdict k u},{verdict k rollback},{verdict r u},{j.epoch},{k.epoch},{r.epoch}"
  for g in [[(0,1)],[(0,1),(1,2)],[(0,1),(1,0)]] do
    let ok := Provenance.supported g (fun i => decide (i ≠ 2)) 3 0
    IO.println s!"source,{g.length},{flag ok}"
  for answer in [none,some false,some true] do
    four fun ready trusted needed current =>
      let e : Joint.Intervention.Evidence :=
        ⟨scope.operation,scope.revision,trusted,needed,answer⟩
      let a := ask scope e ⟨ready,true,current⟩ (some false)
      IO.println s!"ask,{if answer.isSome then flag (answer.getD false) else "?"},{code ready trusted needed current},{flag a}"
  for op in [false,true] do
    four fun allowed nowValid safe trusted =>
      let u : Support := ⟨scope,⟨scope.operation,trusted,op⟩,true,false,false⟩
      let g : Mandate := ⟨scope,true,allowed,1,3,false⟩
      let x := retry scope (if nowValid then 2 else 3) g u safe
      IO.println s!"retry,{flag op},{code allowed nowValid safe trusted},{flag x}"
  for rate in [:6] do
    for arrivals in [:4] do
      for n in [:13] do
        let a := fun _ : Nat => arrivals
        let s := fun _ : Nat => rate
        let crossing := decide (20 + Drain.total a n ≤ Drain.total s n)
        IO.println s!"capacity,{rate},{arrivals},{n},{flag crossing}"
  for git in bits do
    IO.println s!"repair,{flag git},{flag (repairShape true git git true true)}"
  IO.println s!"distances,{Routes.repairR 1},{Routes.articleR 2},{Routes.distributionR 1},{Routes.distributionR 1},{Routes.reviewR 2},{Routes.failedR 1},{Routes.candidateR 2}"
