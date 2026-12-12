// Private, synthetic original only. Bind the whole settled query response,
// including the result, correlation, actor and execution coordinates.
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'

function canonical(k, v) {
  if (v && typeof v === 'object' && !Array.isArray(v)) {
    return Object.fromEntries(Object.keys(v).sort().map(key => [key, v[key]]))
  }
  return v
}
export function receipt(primary, alternate, agentId, identity) {
  if (primary.state !== 'settled') return null
  const r = primary.snapshot
  assert.equal(alternate.state, 'settled')
  assert.equal(alternate.handle, identity.handle)
  assert.deepEqual(alternate.snapshot, r)
  assert.equal(r.handle, identity.handle)
  assert.equal(r.turnExecutionId, identity.handle)
  assert.equal(r.callerCorrelation.requestId, identity.request)
  assert.equal(r.agentId, agentId)
  assert.equal(r.processGeneration, identity.process)
  assert.ok(identity.handle.endsWith(':g'+identity.process+':s'+identity.sequence))
  assert.equal(r.state, 'settled')
  assert.ok(r.outcome && r.terminationEvidence)
  return createHash('sha256').update(JSON.stringify(r,canonical)).digest('hex')
}
