// Disposable, single-agent streams. Only status, counts and same-key
// predicates leave the worker. No real records are supplied.
import {TurnReconciliationStore as Active} from './installed/packages/agent-router/src/reconciliation/store.js'
import {TurnReconciliationStore as Peer} from './upstream/packages/agent-router/src/reconciliation/store.js'
import {RECONCILIATION_CAPS as caps} from './installed/packages/agent-router/src/reconciliation/capacity.js'
import {writeDurableRecoveryStore} from './installed/packages/agent-router/src/reconciliation/durable-file.js'
import {createOwnerAssistanceResumeOperations as ownerA} from './installed/packages/workflow-execution/src/owner-assistance-resume-engine.js'
import {createOwnerAssistanceResumeOperations as ownerB} from './upstream/packages/workflow-execution/src/owner-assistance-resume-engine.js'
import {cpSync, mkdirSync, readFileSync, readdirSync} from 'node:fs'
import {resolve} from 'node:path'
import assert from 'node:assert/strict'
import {receipt} from './receipt.mjs'

const agentId = 'agt_pressure_control'
function run(generations, n) {
  const source = new Active({runtimeEpoch: 'fixture'})
  const root = (generations ? 'groups-' : 'count-') + n
  const target = generations ? 9 : 1
  const size = generations ? 16+n : 1+n
  const requestId = 'original-' + target
  let key
  let original
  for (let number=1; number<=size; ++number) {
    const h = source.mintTurnExecution({
      agentId, processGeneration: generations ? number : 1, sessionId: 'test',
      callerCorrelation: {requestId: 'original-' + number},
    })
    source.settleDirect(h, {outcome: 'completed', outcomeEvidence: 'exact_turn_end_success',
      terminationEvidence: 'exact_terminal_then_idle'})
    if (number === target) {
      key = h
      original = digest(source)
    }
  }
  function digest(store) {
    return receipt(store.getTurnReconciliation(key),store.resolveCallerCorrelation({requestId}),
      agentId,{handle:key,request:requestId,process:generations ? target : 1,sequence:target})
  }
  assert.ok(original)
  const prior = {state: 'NEEDS_REVIEW', judgment: 'run_ended_no_submission',
    delivered: {requestId, reconciliationHandle: key}}
  function observe(store) {
    assert.ok(!store.startupBlockedReason)
    const getTurnReconciliation = store.getTurnReconciliation.bind(store)
    const resolveCallerCorrelation = store.resolveCallerCorrelation.bind(store)
    const secondary = resolveCallerCorrelation({requestId})
    const eligible = [ownerA,ownerB].map(make => {
      const api = make({getTurnReconciliation,resolveCallerCorrelation})
      return api.canOwnerResume(prior,api.queryTurnReconciliation)
    })
    return {result: digest(store), primary: getTurnReconciliation(key).state, secondary: secondary.state,
      sameKey: secondary.handle === key, eligible, count: store.records.size,
      high: store.highestIssuedGeneration(agentId)}
  }
  function archived(path) {
    return readdirSync(path).filter(f => f.includes('issuance-archive') && f.endsWith('.jsonl'))
      .flatMap(f => readFileSync(resolve(path,f),'utf8').split('\n').filter(Boolean))
      .flatMap(l => JSON.parse(l).records ?? [])
      .filter(r => r.handle === key && r.callerCorrelation?.requestId === requestId
        && r.state === 'settled' && r.agentId === agentId && r.turnSeq === target
        && r.processGeneration === (generations ? target : 1)).length
  }
  const hot = observe(source)
  mkdirSync(root)
  writeDurableRecoveryStore(resolve(root,'store.json'), source)
  cpSync(root, root+'-direct', {recursive:true})
  const read = (ctor,folder) => observe(new ctor({
    runtimeEpoch:'reopen', persistenceFile: resolve(folder,'store.json')
  }))
  const direct = read(Peer,root+'-direct')
  const first = read(Active,root)
  const copies = archived(root)
  const second = read(Peer,root)
  const restored = read(Active,root)
  assert.equal(copies, archived(root))
  return {generations,n,original,hot,direct,first,second,restored,copies}
}
assert.deepEqual([caps.MAX_RECONCILIATION_RECORDS_PER_AGENT,
  caps.MAX_ISSUANCE_HOT_GENERATIONS_PER_AGENT,caps.ISSUANCE_HOT_SETTLED_TAIL], [256,16,8])
// The clock is local to this disposable process. No durations are tested here.
const clock = Date.now
Date.now = () => 1790000000000
const counts = [0,254,255,256,257].map(n => run(false,n))
const groups = [0,1,2,8].map(n => run(true,n))
// Force equal keys and clocks. Changing only the outcome must change the
// receipt even when both queries say 'settled' and return exactly the same key.
function fork(outcome) {
  const requestId = 'fork-same-key'
  const s = new Active({runtimeEpoch:'comparison'})
  const handle = s.mintTurnExecution({agentId,processGeneration:1,sessionId:'synthetic',
    callerCorrelation:{requestId}})
  s.settleDirect(handle,{outcome,outcomeEvidence:
    outcome === 'completed' ? 'exact_turn_end_success' : 'exact_turn_end_failure',
    terminationEvidence:'exact_terminal_then_idle'})
  const identity = {handle,request:requestId,process:1,sequence:1}
  const inspect = store => {
    const primary = store.getTurnReconciliation(handle)
    const alternate = store.resolveCallerCorrelation({requestId})
    assert.equal(primary.snapshot.outcome,outcome)
    return {identity, snapshot:primary.snapshot, result:receipt(primary,alternate,agentId,identity)}
  }
  const file = resolve('fork-'+outcome+'.json')
  writeDurableRecoveryStore(file,s)
  const results = [inspect(s),...[Active,Peer].map(ctor =>
    inspect(new ctor({runtimeEpoch:'reader',persistenceFile:file})))]
  assert.ok(results[0].result && results.every(r => r.result === results[0].result))
  return results[0]
}
const ok = fork('completed')
const fail = fork('failed')
Date.now = clock
function withoutOutcome(s) {
  const {outcome, outcomeEvidence, settlementResult, ...other} = s
  assert.equal(settlementResult,outcome)
  assert.ok(outcomeEvidence)
  return other
}
assert.deepEqual(ok.identity,fail.identity)
assert.deepEqual(withoutOutcome(ok.snapshot),withoutOutcome(fail.snapshot))
assert.notEqual(ok.result,fail.result)
console.log(JSON.stringify({rows:[...counts,...groups],fork:{ok:ok.result,fail:fail.result}}))
