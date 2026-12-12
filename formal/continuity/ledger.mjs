// Run a real Core ledger and Router writer against the exact private Svc
// response. Only invocation and transport are local test doubles.
import assert from 'node:assert/strict'
import {receipt} from './receipt.mjs'
import { mkdirSync } from 'node:fs'
import { createInterface } from 'node:readline'
import { resolve } from 'node:path'
import { ExecutionLedger, attemptIdFor } from './packages/workflow-execution/src/ledger.js'
import { createWorkflowExecutionEngine } from './packages/workflow-execution/src/engine.js'
import { TurnReconciliationStore } from './packages/agent-router/src/reconciliation/store.js'
import { normalizeDueIntent } from './packages/workflow-execution/src/judgment.js'

const stream=createInterface({input:process.stdin})
const input=stream[Symbol.asyncIterator]()
const next=async()=>JSON.parse((await input.next()).value)
const {row,phase,step,archive,identity,interactive}=await next()
assert(Number.isInteger(row.slot) && row.slot>=0 && row.slot<4)
assert.equal(row.attempt,attemptIdFor(row.visit,1))
const dir=resolve('root-'+row.slot)
mkdirSync(dir,{recursive:true})
const clock=()=>1790000000000+step*1000
const ledger=new ExecutionLedger({dir,clock,resolveManagedAttempt:async()=>false})
const store=new TurnReconciliationStore({runtimeEpoch:'fixture',persistenceFile:resolve(dir,'router.json')})
assert.equal(store.startupBlockedReason,null)
const agentId='agt_fixture_'+row.slot
const sends=[]
const errors=[]
const reads=[]
const blocked=phase==='open'
const original=phase==='planned'
if(original){
  assert.equal(row.version,row.baseline)
  assert.equal(normalizeDueIntent(row.due).ok,true)
  assert.equal(row.due.ownerPrincipalId,row.assignee)
  assert.equal(row.due.dispatchIntentId,row.intent)
  assert.equal(row.due.nodeVisitId,row.visit)
  assert.equal(ledger.get(row.visit)==null,true)
} else {
  assert.equal(ledger.get(row.visit).preDeliveryWorkflowStateVersion,
    phase==='repeat'?row.version:phase==='left'?row.baseline+2:row.baseline)
}
const engine=createWorkflowExecutionEngine({
  ledger,clock,log:{log(){},warn(){},error(x){errors.push(String(x).slice(0,100))}},
  fetchDuePage:async()=>({ok:true,items:row.due?[row.due]:[]}),
  resolvePrincipalToAgent:async id=>id===row.assignee?{ok:true,agentId}:{ok:false},
  readInstanceDetail:async req=>req.workflowInstanceId===row.root?
    {ok:true,body:row.detail}:{ok:false},
  getTurnReconciliation:h=>store.getTurnReconciliation(h),
  resolveCallerCorrelation:c=>store.resolveCallerCorrelation(c),
  deliverRun:async req=>{
    const generation=original?1:2
    const planned=ledger.get(row.visit)
    assert.equal(planned.preDeliveryWorkflowStateVersion,row.version)
    assert.equal(req.requestId,attemptIdFor(row.visit,generation))
    const handle=store.mintTurnExecution({agentId,processGeneration:generation,
      sessionId:'fixture',callerCorrelation:{requestId:req.requestId}})
    if(interactive) {
      assert.equal(generation,2)
      process.stdout.write(JSON.stringify({phase:'invoke',root:row.root,visit:row.visit,
        request:req.requestId,actualBaseline:planned.preDeliveryWorkflowStateVersion})+'\n')
      const response=await next()
      assert.equal(response.request,req.requestId)
      assert.match(response.receipt,/^[a-f0-9]{64}$/)
    }
    store.settleDirect(handle,{outcome:'completed',outcomeEvidence:'exact_turn_end_success',
      terminationEvidence:'exact_terminal_then_idle'})
    const record=store.records.get(handle)
    assert.equal(record.callerCorrelation.requestId,req.requestId)
    sends.push({handle,request:req.requestId,process:record.processGeneration,
                sequence:record.turnSeq,baseline:planned.preDeliveryWorkflowStateVersion})
    return {ok:true,sessionId:'fixture',reconciliationHandle:handle,messageId:'local-'+generation}
  },
  readOwnerAssistanceResumeEvidence:async req=>{
    assert.equal(req.dispatchIntentId,row.intent)
    reads.push(req.preDeliveryWorkflowStateVersion)
    if(req.previousAttemptId===row.attempt && req.preDeliveryWorkflowStateVersion===row.baseline)
      return {ok:true,evidence:row.resume??null}
    assert.equal(req.previousAttemptId,attemptIdFor(row.visit,2))
    assert.equal(req.preDeliveryWorkflowStateVersion,row.version)
    return {ok:true,evidence:null}
  },
  buildInstruction:()=> 'isolated check'
})
if (archive) {
  assert.equal(phase,'pressure')
  const r=store.compactIssuance({agentId,persist:true})
  assert.equal(r.changed,true)
}
const run=phase==='inspect'?{ok:true,admissions:[]}:await engine.pollOnce()
assert.deepEqual(errors,[])
assert.equal(run.ok,true)
const saved=ledger.get(row.visit)
assert.deepEqual(new ExecutionLedger({dir,clock}).get(row.visit),saved)
if(original)assert.equal(sends.length,1)
if(blocked)assert.equal(saved.judgment,'run_ended_no_submission')
if(blocked||phase==='pressure'||phase==='repeat'||phase==='left')assert.equal(sends.length,0)
stream.close()
const primary=identity??sends[0]
const query=store.getTurnReconciliation(primary.handle)
const fallback=store.resolveCallerCorrelation({requestId:row.attempt})
if(query.state==='settled')assert.equal(fallback.handle,primary.handle)
console.log(JSON.stringify({phase,state:saved.state,judgment:saved.judgment??null,
  generation:saved.generation??1,consumed:saved.consumedAssistanceCaseIds??[],
  primary:query.state,alternate:fallback.state,reads,sends,
  nativeReceipt:receipt(query,fallback,agentId,primary),
  baseline:saved.preDeliveryWorkflowStateVersion,admissions:run.admissions.map(x=>x.action)}))
