// All actor names and requests are generated here. No system records or processes.
import { TurnReconciliationStore } from './packages/agent-router/src/reconciliation/store.js'
import { RECONCILIATION_CAPS as limits } from './packages/agent-router/src/reconciliation/capacity.js'
import { writeDurableRecoveryStore } from './packages/agent-router/src/reconciliation/durable-file.js'
import { createOwnerAssistanceResumeOperations } from './packages/workflow-execution/src/owner-assistance-resume-engine.js'
import { resolve } from 'node:path'
import assert from 'node:assert/strict'

const cap=limits.MAX_RECONCILIATION_RECORDS_PER_AGENT
assert.equal(cap,256)
function experiment(shared) {
  const store=new TurnReconciliationStore({runtimeEpoch:'first'})
  const requestId='ordinary-assistance-fixture'
  function add(agentId,id) {
    const ref=store.mintTurnExecution({agentId,processGeneration:1,sessionId:'fixture',callerCorrelation:{requestId:id}})
    store.settleDirect(ref,{outcome:'completed',outcomeEvidence:'exact_turn_end_success',terminationEvidence:'exact_terminal_then_idle'})
    return ref
  }
  const key=add('agt_first',requestId)
  const prior={state:'NEEDS_REVIEW',judgment:'run_ended_no_submission',delivered:{requestId,reconciliationHandle:key}}
  function check(source) {
    assert.equal(source.startupBlockedReason,null)
    const getTurnReconciliation=source.getTurnReconciliation.bind(source)
    const resolveCallerCorrelation=source.resolveCallerCorrelation.bind(source)
    const ops=createOwnerAssistanceResumeOperations({getTurnReconciliation,resolveCallerCorrelation})
    const a=getTurnReconciliation(key)
    const b=resolveCallerCorrelation({requestId})
    const r=ops.canOwnerResume(prior,ops.queryTurnReconciliation)
    assert.deepEqual(a,getTurnReconciliation(key))
    return [a.state,b.state,b.handle===key,r]
  }
  const rows=[]
  const restarts=[]
  for (let n=0;n<=cap+1;n++) {
    if (n) add(shared?'agt_first':'agt_second','unrelated-'+n)
    const state=check(store)
    rows.push(state)
    if (n===0 || n>=cap-1) {
      const persistenceFile=resolve('snapshot-'+String(shared)+'-'+n+'.json')
      writeDurableRecoveryStore(persistenceFile,store)
      const restored=new TurnReconciliationStore({runtimeEpoch:'second',persistenceFile})
      const reread=check(restored)
      assert.deepEqual(state,reread)
      restarts.push([n,...reread])
    }
  }
  return {shared,rows,restarts}
}
process.stdout.write(JSON.stringify({cap,series:[experiment(false),experiment(true)]}))
