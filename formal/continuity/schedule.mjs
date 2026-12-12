// Only the closed laboratory and the in-memory recording seam are connected.
// No channel adapter, agent runtime or external recipient is available.
import {naturalCandidate} from './packages/scheduler/src/eligibility.js'
import { JobStore } from './packages/scheduler/src/store.js'
import { Scheduler } from './packages/scheduler/src/scheduler.js'
import { createSelfServiceSchedulerAccess } from './packages/scheduler/src/self-service.js'
import { deriveOccurrenceId, buildOccurrenceRecord } from './packages/scheduler/src/occurrence-model.js'
import { createRecordingDelivery } from './packages/scheduler/src/seams.js'
import { open,readFile,writeFile } from 'node:fs/promises'
import assert from 'node:assert/strict'
import { resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { AsyncLocalStorage } from 'node:async_hooks'
import { performance } from 'node:perf_hooks'

process.umask(0o077)
const testCase=process.argv[2]
assert(['deliver','fail-before','lost-ack'].includes(testCase))
// Synthetic calendar for this private child only. Both pinned self-service
// handlers read Date.now directly. The store also reads Date.now for lock
// deadlines, so its entire async chain must run on elapsed real time.
const calendar=new AsyncLocalStorage()
const monotonicMs=()=>Math.floor(performance.timeOrigin+performance.now())
Date.now=()=>calendar.getStore() ?? monotonicMs()
const created=Date.parse('2026-12-14T00:06:50.000+08:00')
const slot=created+10_000
const faultClock=process.argv[3]
assert([undefined,'cross-slot','lock-timeout'].includes(faultClock))
const target=Object.freeze({mode:'announce',channel:'feishu',to:'chat:fixture'})
async function persist(path, data) {
  const f=await open(path,'wx',0o600)
  try {
    await f.writeFile(data)
    await f.sync()
  } finally { await f.close() }
}
const input=createInterface({input:process.stdin})[Symbol.asyncIterator]()
const receive=async()=>JSON.parse((await input.next()).value)
const emit=(x)=>process.stdout.write(JSON.stringify(x)+'\n')
const start=await receive()
assert.deepEqual(Object.keys(start).sort(),['candidate','original','target'])
for (const s of [start.original,start.candidate,start.target]) assert.match(s,/^[0-9a-f]{64}$/)
const agent='agt_fixture_author'
const actor=agentId=>({ agentId,callerAgentId:agentId,processGeneration:7,
  turnExecutionId:'turn:'+agentId+':7:1',channelNamespace:'feishu',
  channelConversationId:'isolated',feishuChatId:'fixture',
  feishuConversationId:'isolated',feishuMessageId:'simulated' })
const criticalInventoryPath=resolve('empty.json')
await writeFile(criticalInventoryPath,JSON.stringify({version:1,jobs:[]}))
const store=new JobStore(resolve('jobs.json'),{runLogPath:resolve('runs.jsonl'),
  ...(faultClock==='lock-timeout'?{lockTimeoutMs:100}:{})})
// Pass through all three storage operations used by create/update, including
// the original CAS, fsync, ownership checks and lock implementation.
const liveStore=Object.fromEntries(['loadDoc','mutateDoc','appendRunEvent'].map(method=>
  [method,(...args)=>calendar.exit(()=>store[method](...args))]))
const access=createSelfServiceSchedulerAccess({store:liveStore,criticalInventoryPath,assertGrant:async()=>false})
const run=(name,payload,who=agent,at=created)=>
  calendar.run(at,()=>access.handlers.scheduler[name](payload,actor(who)))
const message=v=>JSON.stringify({original:start.original,candidate:start.candidate,target:start.target,v})
const create=await run('create',{name:'private-laboratory',logical_key:'fixture:revision',
  schedule_kind:'cron',cron_expr:'7 0 * * *',timezone:'Asia/Shanghai',
  message:message(9),delivery_mode:'announce',delivery_target:'current_conversation'})
if(faultClock==='lock-timeout' && !create.ok) {
  throw new Error('OC_CLOCK_LOCK_'+create.error.code)
}
assert.equal(create.ok,true)
const disk=async()=>JSON.parse(await readFile('jobs.json','utf8'))
const read=async()=>(await disk()).jobs[0]
const checkpoint=async revision=>{
  const raw=await readFile('jobs.json')
  const {jobs,occurrences}=JSON.parse(raw.toString('utf8'))
  assert.equal(jobs.length,1)
  assert.equal(occurrences.length,0)
  assert.equal(jobs[0].scheduleRevision,revision)
  assert.deepEqual(jobs[0].delivery,target)
  await persist('revisions/'+revision+'.json',raw)
  const job=jobs[0]
  // Never substitute tomorrow's slot for the identity already granted.
  assert.equal(job.state.nextRunAtMs,slot,'OC_PROJECTED_SLOT_MOVED')
  assert.equal(job.createdAtMs,created)
  assert.equal(job.updatedAtMs,created+(revision-1)*1000)
  assert.equal(job.revisionActivatedAtMs,job.updatedAtMs)
  assert(job.updatedAtMs<slot)
  return job
}
const old=await checkpoint(1)
const revisions=[old.scheduleRevision]
const edit=(base,v)=>({job_id:old.id,message:message(v),
  expected_revision:{schedule_revision:base.scheduleRevision,updated_at_ms:base.updatedAtMs}})
const update=async(base,v)=>{
  // The independent negative control reproduces a 20.524 s preparation
  // straddling 00:07. The normal harness never selects this condition.
  const elapsed=faultClock==='cross-slot'?20_524:base.scheduleRevision*1000
  const reply=await run('update',edit(base,v),agent,created+elapsed)
  assert.equal(reply.ok,true)
  const current=await checkpoint(base.scheduleRevision+1)
  assert.equal(current.id,old.id)
  assert.deepEqual(current.schedule,old.schedule)
  assert.equal(current.scheduleRevision,base.scheduleRevision+1)
  assert.equal(current.payload.message,message(v))
  assert.deepEqual(current.delivery,target)
  revisions.push(current.scheduleRevision)
  return current
}
// Explicit destinations require an independent admin grant. No such
// grant exists in this self-service test.
const redirect=await run('update',{...edit(old,10),delivery_mode:'announce',
  destination:{channel:'fixture',to:'rejected'}})
assert.equal(redirect.ok,false)
assert.equal(redirect.error.code,'access_denied')
assert.deepEqual(old,await read())
const badCaller=await run('update',edit(old,10),'agt_fixture_unbound')
assert.equal(badCaller.ok,false)
assert.equal(badCaller.error.code,'access_denied')
assert.deepEqual(old,await read())
// Bind a future native occurrence before evidence collection. This is only
// projection by the original identity function, never a dispatch receipt.
const forecast={...old,scheduleRevision:old.scheduleRevision+3,
                payload:{...old.payload,message:message(10)}}
const planned=buildOccurrenceRecord({job:forecast,kind:'natural',
  nominalScheduledAt:old.state.nextRunAtMs,admittedAt:old.state.nextRunAtMs})
const coordinates=x=>({job:x.jobId,revision:x.scheduleRevision,occurrence:x.occurrenceId,
  run:x.runId,request:x.requestId,idempotency:x.idempotencyKey,
  payloadHash:x.payloadHash,slot:x.nominalScheduledAt})
emit({phase:'projected',call:coordinates(planned),previous:old.scheduleRevision})
const admission=await receive()
assert.equal(admission.occurrence,planned.occurrenceId)
if(!admission.authorized) {
  assert.deepEqual(await read(),old)
  assert.equal((await disk()).occurrences.length,0)
  emit({phase:'withheld',oldRevision:old.scheduleRevision,count:0})
  process.exitCode=0
} else {
const trial=await update(old,10)
const rolled=await update(trial,9)
const stale=await run('update',edit(old,10),agent,created+2500)
assert.equal(stale.ok,false)
assert.equal(stale.error.code,'stale_target_conflict')
assert.deepEqual(rolled,await read())
const active=await update(rolled,10)
let call, accepted
const recording=createRecordingDelivery()
let attempts=0
let fault
// Capture only the notification Core actually hands to the injected seam.
const delivery=async packet=>{
  attempts++
  assert.equal(attempts,1)
  assert.equal(packet.job.id,call.job)
  assert.equal(packet.job.scheduleRevision,call.revision)
  assert.deepEqual(packet.job.delivery,target)
  assert.equal(packet.result.status,'ok')
  assert.equal(packet.result.summary,packet.text)
  const expected={call,destination:target,receipt:accepted}
  assert.deepEqual(JSON.parse(packet.text),expected)
  await persist('attempts/1.json',packet.text)
  if(testCase==='fail-before') {
    fault=testCase
    throw new Error('isolated refusal before receipt')
  }
  await recording(packet)
  assert.equal(recording.deliveries.length,1)
  const actual=recording.deliveries[0]
  assert.deepEqual(actual,{jobId:call.job,...target,text:packet.text,resultStatus:'ok'})
  await persist('inbox/1.json',actual.text)
  if(testCase==='lost-ack') {
    fault=testCase
    throw new Error('isolated acknowledgement lost after receipt')
  }
}
const invokeAgent=async r=>{
  assert.equal(call,undefined)
  assert.equal(r.agentId,agent)
  assert.equal(r.message,active.payload.message)
  assert.equal(r.jobId,active.id)
  assert.deepEqual(r.deliveryTarget,target)
  r.onStart()
  const admitted=(await disk()).occurrences.find(f=>f.occurrenceId===r.occurrenceId)
  assert.equal(admitted.jobId,active.id)
  assert.equal(admitted.scheduleRevision,active.scheduleRevision)
  assert.equal(admitted.runId,r.runId)
  assert.equal(admitted.payloadHash,r.payloadHash)
  assert.equal(admitted.idempotencyKey,r.requestId)
  assert.equal(admitted.requestId,r.requestId)
  assert.equal(admitted.kind,'natural')
  assert.equal(admitted.occurrenceId,deriveOccurrenceId(admitted))
  call={job:admitted.jobId,revision:admitted.scheduleRevision,occurrence:r.occurrenceId,
    run:r.runId,request:r.requestId,idempotency:admitted.idempotencyKey,
    payloadHash:r.payloadHash,slot:admitted.nominalScheduledAt}
  assert.deepEqual(call,coordinates(planned))
  emit({phase:'entered',revisions,call,message:JSON.parse(r.message)})
  const a=await receive()
  assert.equal(a.run,r.runId)
  assert.match(a.receipt,/^[a-f0-9]{64}$/)
  accepted=a.receipt
  const artifact={call,message:JSON.parse(r.message),receipt:accepted}
  await persist('artifacts/1.json',JSON.stringify(artifact))
  const summary=JSON.stringify({call,destination:r.deliveryTarget,receipt:accepted})
  return {status:'ok',summary,durationMs:1,sessionId:r.sessionId}
}
invokeAgent.assertRunnable=id=>id===agent
const due=active.state.nextRunAtMs
assert(Number.isSafeInteger(due))
assert.equal(due,planned.nominalScheduledAt)
assert.deepEqual(coordinates(buildOccurrenceRecord({job:active,kind:'natural',
  nominalScheduledAt:due,admittedAt:due})),coordinates(planned))
let clock=active.updatedAtMs
const s=new Scheduler({store,invoker:invokeAgent,deliver:delivery,nowMs:()=>clock})
await s.start({autoStart:false,catchup:false})
clock=due+1200
const boundary=[0,5,999,1000,1200].map(ms=>({ms,...naturalCandidate({job:active,occurrences:[],nowMs:due+ms})}))
assert.equal(await s.tick(),1)
await s.whenIdle()
await s.load()
assert.equal(await s.tick(),0)
await s.whenIdle()
await s.stop()
// A fresh scheduler, store and lease at the same natural slot must
// admit no additional run, even when the sender saw no acknowledgement.
const restarted=new Scheduler({store:new JobStore(resolve('jobs.json')),
  invoker:invokeAgent,deliver:delivery,nowMs:()=>clock})
await restarted.start({autoStart:false,catchup:false})
assert.equal(await restarted.tick(),0)
await restarted.whenIdle()
await restarted.stop()
const snapshot=await disk()
assert.equal(snapshot.occurrences.length,1)
const last=snapshot.occurrences[0]
assert.equal(last.state,'succeeded')
assert.equal(last.runId,call.run)
assert.equal(last.scheduleRevision,call.revision)
assert.equal(last.occurrenceId,call.occurrence)
assert.deepEqual(coordinates(last),call)
assert.equal(attempts,1)
assert.equal(fault,testCase==='deliver'?undefined:testCase)
assert.equal(last.deliveryStatus,testCase==='deliver'?'delivered':'not-delivered')
assert.equal(recording.deliveries.length,testCase==='fail-before'?0:1)
assert.equal(snapshot.jobs[0].payload.message,message(10))
emit({phase:'complete',state:last.state,call,accepted,deliveries:recording.deliveries.length,
  deliveryAttempts:attempts,deliveryStatus:last.deliveryStatus,redirectRejected:true,
  staleRejected:true,foreignRejected:true,boundary})
}
