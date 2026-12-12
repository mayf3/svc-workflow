import {TurnReconciliationStore as Deployed} from './installed/packages/agent-router/src/reconciliation/store.js'
import {TurnReconciliationStore as Upstream} from './upstream/packages/agent-router/src/reconciliation/store.js'
import {createOwnerAssistanceResumeOperations as OwnerA} from './installed/packages/workflow-execution/src/owner-assistance-resume-engine.js'
import {createOwnerAssistanceResumeOperations as OwnerB} from './upstream/packages/workflow-execution/src/owner-assistance-resume-engine.js'
import assert from 'node:assert/strict'
import {mkdirSync,cpSync} from 'node:fs'

function one(name,priorBusy,keep) {
  const dir=name+'/original'
  mkdirSync(dir,{recursive:true})
  const file=dir+'/recovery.json'
  const source=new Deployed({runtimeEpoch:'first',persistenceFile:file})
  const agentId='agt_synthetic'
  const requestId='recovery-fixture'
  function add(id,generation,settle) {
    const h=source.mintTurnExecution({agentId,processGeneration:generation,sessionId:'fixture',callerCorrelation:{requestId:id}})
    if(settle)source.settleDirect(h,{outcome:'completed',outcomeEvidence:'exact_turn_end_success',terminationEvidence:'exact_terminal_then_idle'})
    return h
  }
  add('preceding',1,!priorBusy)
  const h=add(requestId,2,true)
  const prior={state:'NEEDS_REVIEW',judgment:'run_ended_no_submission',delivered:{requestId,reconciliationHandle:h}}
  function inspect(s) {
    if(s.startupBlockedReason)return {blocked:s.startupBlockedReason}
    const getTurnReconciliation=s.getTurnReconciliation.bind(s)
    const resolveCallerCorrelation=s.resolveCallerCorrelation.bind(s)
    const eligible=[OwnerA,OwnerB].map(make=>{
      const o=make({getTurnReconciliation,resolveCallerCorrelation})
      return o.canOwnerResume(prior,o.queryTurnReconciliation)
    })
    return {high:s.highestIssuedGeneration(agentId),first:getTurnReconciliation(h).state,
      alternate:resolveCallerCorrelation({requestId}).state,eligible}
  }
  const before=inspect(source)
  const archived=source.compactIssuance({keepRecentGenerations:keep,persist:true})
  const compacted=inspect(source)
  function load(C,folder,epoch){return new C({runtimeEpoch:epoch,persistenceFile:folder+'/recovery.json'})}
  const installed=name+'/deployed', current=name+'/main'
  cpSync(dir,installed,{recursive:true});cpSync(dir,current,{recursive:true})
  const old=inspect(load(Deployed,installed,'reader'))
  const fresh=load(Upstream,current,'reader')
  const main=inspect(fresh)
  if(!fresh.startupBlockedReason)fresh.persistDurable()
  const restored=inspect(load(Deployed,current,'restore'))
  assert.equal(before.high,2)
  assert.deepEqual(before.eligible,[true,true])
  return {name,before,archived: archived.results[0].archivedRecords,compacted,old,main,restored}
}
const result=[one('held',true,0),one('hot',true,1),one('contiguous',false,0)]
console.log(JSON.stringify(result))
