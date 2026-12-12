// Only the local installed Core module reads the isolated application's DTOs.
// Prior-turn retention is deliberately varied. The delivery adapter is absent.
import { readFileSync } from 'node:fs'
import assert from 'node:assert/strict'
import { createOwnerAssistanceResumeOperations, detailMatchesActivation } from './packages/workflow-execution/src/owner-assistance-resume-engine.js'
import { normalizeDueIntent } from './packages/workflow-execution/src/judgment.js'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { ExecutionLedger, attemptIdFor } from './packages/workflow-execution/src/ledger.js'
import { createWorkflowExecutionEngine } from './packages/workflow-execution/src/engine.js'

// A self-contained real disk ledger per run, recreated from disk before
// every poll. The stub records calls but cannot contact an Agent.
async function play(record, mode, repeated=false) {
  const { intent,views } = record
  const dir=mkdtempSync(join(tmpdir(),'ledger-'))
  const trace=[]
  const sends=[]
  const reads=[]
  let time=1_790_000_000_000
  let view
  let phase
  let state='settled'
  const prior=attemptIdFor(intent.nodeVisitId,1)
  assert.equal(record.prev,prior)
  assert.equal(record.management,'owner_obligation_not_managed')
  const primary=({ settled:'settled',fallback:'evicted',evicted:'evicted',lost:'restart_lost',
    absent:'never_existed',pending:'pending' })[mode]
  const clock=()=>time
  const errors=[]
  function checkIdentity(a,b) {
    if (a!==b) errors.push('identity mismatch')
    assert.equal(a,b)
  }
  async function poll(index,delay) {
    time+=delay
    phase=index
    view=views[index]
    const ledger=new ExecutionLedger({ dir,clock,resolveManagedAttempt:async()=>record.management!=='owner_obligation_not_managed' })
    const engine=createWorkflowExecutionEngine({
      ledger,clock,log:{ log(){},warn(){},error(...x){ errors.push(String(x[0]).slice(-120)) } },
      // Restrict the read to the original intent so no other synthetic
      // workflow can be selected by this test.
      fetchDuePage:async()=>({ok:true,items:view.feed.items.filter(x=>x.dispatchIntentId===intent.dispatchIntentId)}),
      resolvePrincipalToAgent:async id=>id===intent.ownerPrincipalId?{ok:true,agentId:'agt_test-agent'}:{ok:false},
      readInstanceDetail:async req=>req.workflowInstanceId===intent.workflowInstanceId
        ?{ok:true,body:view.detail}:{ok:false},
      getTurnReconciliation:handle=>({state:handle==='turn:1'?state:'settled'}),
      resolveCallerCorrelation:({requestId})=>requestId===prior && ['fallback','pending'].includes(mode)
        ?{state:'settled',handle:'turn:prior'}:{state:'never_existed'},
      deliverRun:async req=>{
        sends.push(phase)
        checkIdentity(req.requestId,attemptIdFor(intent.nodeVisitId,sends.length))
        return {ok:true,sessionId:'fixture',reconciliationHandle:'turn:'+sends.length,messageId:'local-'+sends.length}
      },
      readOwnerAssistanceResumeEvidence:async req=>{
        checkIdentity(req.dispatchIntentId,intent.dispatchIntentId)
        const gen=(req.preDeliveryWorkflowStateVersion-record.baseline)/2+1
        checkIdentity(req.previousAttemptId,attemptIdFor(intent.nodeVisitId,gen))
        reads.push([phase,req.preDeliveryWorkflowStateVersion])
        const item=req.preDeliveryWorkflowStateVersion===record.baseline ? view.fromBaseline
          : req.preDeliveryWorkflowStateVersion+1===view.fromSecond?.evidence?.requestEventSequence
          ? view.fromSecond : view.fromCurrent
        if (item.evidence) {
          checkIdentity(item.evidence.ingress,'assignee')
          checkIdentity(item.evidence.lastAttemptId,null)
          checkIdentity(item.evidence.requestEventSequence,req.preDeliveryWorkflowStateVersion+1)
        }
        return {ok:true,...item}
      },
      buildInstruction:()=> 'fixture only',
    })
    const result=await engine.pollOnce()
    assert.equal(result.ok,true)
    const row=ledger.get(intent.nodeVisitId)
    assert(row)
    const replay=new ExecutionLedger({dir,clock})
    const restored=replay.get(intent.nodeVisitId)
    assert.deepEqual(restored,row)
    trace.push({phase,generation:row.generation??1,state:row.state,judgment:row.judgment??null,
      admissions:result.admissions.map(r=>r.action),count:sends.length,
      previous:row.preDeliveryWorkflowStateVersion,
      seen:(row.consumedAssistanceCaseIds??[]).map(x=>record.ids.indexOf(x)+1)})
  }
  await poll(0,0)
  await poll(1,10)
  assert.equal(trace[1].judgment,'run_ended_no_submission')
  state=primary
  await poll(1,2*86400*1000)
  if (repeated) {
    for (let i=2;i<=10;i+=2) {
      if (i>2) await poll(i-1,10)
      await poll(i,10)
      await poll(i,10)
    }
    await poll(10,7200*1000)
  } else {
    await poll(2,10)
    await poll(2,10)
    await poll(2,7200*1000)
    await poll(3,10)
    await poll(4,10)
    await poll(4,10)
    await poll(5,10)
  }
  assert.deepEqual(errors,[])
  return {mode,sends,reads,trace}
}

const {records,budget} = JSON.parse(readFileSync(0, 'utf8'))
const modes = ['settled', 'fallback', 'evicted', 'lost', 'absent', 'pending']
const actions = d => (d.detail.authorized_actions ?? []).map(a => a.operation)
const results = []
let deliveries = 0
for (const record of records) {
  const { family, intent, baseline, prev, ids, views } = record
  assert.equal(normalizeDueIntent(intent).ok, true)
  const start = { ...intent, state: 'NEEDS_REVIEW', judgment: 'run_ended_no_submission',
    attemptId: prev, preDeliveryWorkflowStateVersion: baseline,
    delivered: { requestId: prev, reconciliationHandle: 'old' } }
  const input = { intent, existing: start, retryReason: 'owner_assistance_resolved' }
  let view
  let source
  let witness
  let altered
  const operations = createOwnerAssistanceResumeOperations({
    duePageLimit: 100,
    fetchDuePage: async () => ({ ok: true, ...view.feed }),
    resolvePrincipalToAgent: async id => id === intent.ownerPrincipalId ? { ok: true, agentId: 'local' } : { ok: false },
    readInstanceDetail: async req => req.workflowInstanceId === intent.workflowInstanceId && req.agentId === 'local'
      ? { ok: true, body: view.detail } : { ok: false },
    readOwnerAssistanceResumeEvidence: async req => {
      if (req.dispatchIntentId !== intent.dispatchIntentId || req.previousAttemptId !== prev ||
          req.preDeliveryWorkflowStateVersion !== baseline) return { ok: false }
      return { ok: true, evidence: witness }
    },
    getTurnReconciliation: key => {
      assert.equal(key,'old')
      if (altered) return { state: 'pending' }
      return { state: ({ settled:'settled', fallback:'evicted', evicted:'evicted', lost:'restart_lost',
        absent:'never_existed', pending:'pending' })[source] }
    },
    resolveCallerCorrelation: ({ requestId }) => requestId === prev && ['fallback','pending'].includes(source)
      ? { state:'settled' } : { state:'never_existed' },
    deliverRun: async () => { ++deliveries; throw new Error('not part of this read-only plan check') },
  })
  const { prepareAttemptPlan: prepare, queryTurnReconciliation: read } = operations
  const stages = []
  for (const [index, snapshot] of views.entries()) {
    view = snapshot
    witness = view.fromBaseline.evidence
    const body = view.detail
    const eligible = detailMatchesActivation(body, intent)
    const item = {
      version: body.detail.instance.workflow_state_version,
      sameVisit: eligible,
      timer: body.detail.current_visit?.eligibility?.classification ?? null,
      due: view.feed.items.some(x => x.dispatchIntentId === intent.dispatchIntentId),
      status: body.detail.authorized_actions_status ?? null,
      readOnly: view.readOnlyDetail.detail.authorized_actions_status ?? null,
      readOnlyActions: actions(view.readOnlyDetail).length,
      actorTransition: actions(body).includes('transition'),
      ownerResolve: actions(view.ownerDetail).includes('resolve_assistance'),
      actorResolve: actions(body).includes('resolve_assistance'),
      evidence: witness === null ? null : [witness.requestEventSequence,witness.resolutionEventSequence],
      caseOrdinal: witness === null ? 0 : ids.indexOf(witness.assistanceCaseId)+1,
      shiftedOrdinal: view.fromSecond?.evidence ? ids.indexOf(view.fromSecond.evidence.assistanceCaseId)+1 : 0,
      sameVersionEvidence: view.fromCurrent.evidence !== null, checks: [],
    }
    for (const mode of modes) {
      source = mode
      altered = false
      const previousSettled = operations.canOwnerResume(start, read)
      const capture = await prepare.capture(input)
      const plan = await prepare.collect(input, capture)
      const validated = plan !== undefined && await prepare.validate(input,plan,capture)
      const next = { ...intent, attemptId:'fresh', preDeliveryWorkflowStateVersion:item.version }
      const recheck = Boolean(plan && await operations.verifyPlannedOwnerResume(next))
      const approved = Boolean(previousSettled && validated && recheck)
      // Only inspect approval conditions. No attempt is planned or delivered.
      item.checks.push([mode,previousSettled,Boolean(plan),validated,recheck,approved])
    }
    if (index === 2) {
      source='settled'
      altered=false
      const capture=await prepare.capture(input)
      const plan=await prepare.collect(input,capture)
      assert(plan)
      const races=[]
      for (const i of [3,4,5]) {
        view=views[i]
        races.push(await prepare.validate(input,plan,capture))
      }
      view=snapshot
      altered=true
      races.push(await prepare.validate(input,plan,capture))
      altered=false
      witness={...snapshot.fromBaseline.evidence,requestEventSequence:baseline}
      races.push(Boolean(await prepare.collect(input,capture)))
      witness={...snapshot.fromBaseline.evidence,nodeVisitId:ids[0]}
      races.push(Boolean(await prepare.collect(input,capture)))
      item.changed=races
    }
    stages.push(item)
  }
  const experiments=[]
  for (const mode of modes) experiments.push(await play(record,mode))
  results.push({ family,baseline,management:record.management,stock:record.stock,stages,experiments })
}
const capped = { baseline:budget.baseline, rejection:budget.rejection,
  management:budget.management,
  views:budget.views.map(v=>[v.detail.detail.instance.workflow_state_version,
    detailMatchesActivation(v.detail,budget.intent),
    v.feed.items.some(x=>x.dispatchIntentId===budget.intent.dispatchIntentId),
    actions(v.detail).includes('transition'),
    actions(v.ownerDetail).includes('resolve_assistance')]),
  trial:await play(budget,'settled',true) }
assert.equal(deliveries,0)
process.stdout.write(JSON.stringify({ results, capped, deliveries, outcomesAreSimulated:true }))
