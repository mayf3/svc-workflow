// No route to an agent or platform. Only the stream to the isolated laboratory.
import {naturalCandidate} from './packages/scheduler/src/eligibility.js'
import { JobStore } from './packages/scheduler/src/store.js'
import { Scheduler } from './packages/scheduler/src/scheduler.js'
import { createSelfServiceSchedulerAccess } from './packages/scheduler/src/self-service.js'
import { deriveOccurrenceId, buildOccurrenceRecord } from './packages/scheduler/src/occurrence-model.js'
import { createRecordingDelivery } from './packages/scheduler/src/seams.js'
import { readFile,writeFile } from 'node:fs/promises'
import assert from 'node:assert/strict'
import { resolve } from 'node:path'
import { createInterface } from 'node:readline'

const input=createInterface({input:process.stdin})[Symbol.asyncIterator]()
const receive=async()=>JSON.parse((await input.next()).value)
const emit=(x)=>process.stdout.write(JSON.stringify(x)+'\n')
const start=await receive()
for (const s of [start.original,start.candidate,start.target]) assert.match(s,/^[0-9a-f]{64}$/)
const agent='agt_fixture_author'
const actor=agentId=>({ agentId,callerAgentId:agentId,processGeneration:7,
  turnExecutionId:'turn:'+agentId+':7:1',channelNamespace:'feishu',
  channelConversationId:'isolated',feishuChatId:'fixture',
  feishuConversationId:'isolated',feishuMessageId:'simulated' })
const criticalInventoryPath=resolve('empty.json')
await writeFile(criticalInventoryPath,JSON.stringify({version:1,jobs:[]}))
const store=new JobStore(resolve('jobs.json'),{runLogPath:resolve('runs.jsonl')})
const access=createSelfServiceSchedulerAccess({store,criticalInventoryPath,assertGrant:async()=>false})
const run=(name,payload,who=agent)=>access.handlers.scheduler[name](payload,actor(who))
const message=v=>JSON.stringify({original:start.original,candidate:start.candidate,target:start.target,v})
const create=await run('create',{name:'private-laboratory',logical_key:'fixture:revision',
  schedule_kind:'cron',cron_expr:'7 0 * * *',timezone:'Asia/Shanghai',
  message:message(9),delivery_mode:'none'})
assert.equal(create.ok,true)
const disk=async()=>JSON.parse(await readFile('jobs.json','utf8'))
const read=async()=>(await disk()).jobs[0]
const old=await read()
const revisions=[old.scheduleRevision]
const edit=(base,v)=>({job_id:old.id,message:message(v),
  expected_revision:{schedule_revision:base.scheduleRevision,updated_at_ms:base.updatedAtMs}})
const update=async(base,v)=>{
  const reply=await run('update',edit(base,v))
  assert.equal(reply.ok,true)
  const current=await read()
  assert.equal(current.id,old.id)
  assert.deepEqual(current.schedule,old.schedule)
  assert.equal(current.scheduleRevision,base.scheduleRevision+1)
  assert.equal(current.payload.message,message(v))
  assert.equal(current.delivery.mode,'none')
  revisions.push(current.scheduleRevision)
  return current
}
const badCaller=await run('update',edit(old,10),'agt_fixture_unbound')
assert.equal(badCaller.ok,false)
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
const stale=await run('update',edit(old,10))
assert.equal(stale.ok,false)
assert.deepEqual(rolled,await read())
const active=await update(rolled,10)
let call, accepted
const delivery=createRecordingDelivery()
const invokeAgent=async r=>{
  assert.equal(call,undefined)
  assert.equal(r.agentId,agent)
  assert.equal(r.message,active.payload.message)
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
  return {status:'ok',summary:accepted,durationMs:1,sessionId:r.sessionId}
}
invokeAgent.assertRunnable=id=>id===agent
const due=active.state.nextRunAtMs
assert(Number.isSafeInteger(due))
let clock=active.updatedAtMs
const s=new Scheduler({store,invoker:invokeAgent,deliver:delivery,nowMs:()=>clock})
await s.start({autoStart:false,catchup:false})
clock=due+1200
const boundary=[0,5,999,1000,1200].map(ms=>({ms,...naturalCandidate({job:active,occurrences:[],nowMs:due+ms})}))
assert.equal(await s.tick(),1)
await s.whenIdle()
await s.load()
await s.stop()
const snapshot=await disk()
assert.equal(snapshot.occurrences.length,1)
const last=snapshot.occurrences[0]
assert.equal(last.state,'succeeded')
assert.equal(last.runId,call.run)
assert.equal(last.scheduleRevision,call.revision)
assert.equal(last.occurrenceId,call.occurrence)
assert.equal(delivery.deliveries.length,0)
assert.equal(snapshot.jobs[0].payload.message,message(10))
emit({phase:'complete',state:last.state,call,accepted,deliveries:delivery.deliveries.length,
  staleRejected:true,foreignRejected:true,boundary})
}
