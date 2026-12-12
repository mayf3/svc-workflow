// Only the isolated repair initiator's one-turn Router image is supplied.
// Each check uses a new process and a disposable copy.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {resolve} from 'node:path'
import {TurnReconciliationStore} from './packages/agent-router/src/reconciliation/store.js'
import {receipt} from './receipt.mjs'

const {identity, slot, challenge} = JSON.parse(readFileSync(0,'utf8'))
assert.ok(Number.isInteger(slot) && (slot === 0 || slot === 1))
assert.match(challenge,/^[a-f0-9]{64}$/)
const runtimeEpoch = 'checker-' + challenge
const store = new TurnReconciliationStore({runtimeEpoch, persistenceFile:resolve('turn.json')})
assert.equal(store.startupBlockedReason,null)
assert.equal(store.records.size,1)
const active = store.records.get(identity.handle)
assert.equal(active.turnSeq,identity.sequence)
const agentId = 'agt_fixture_' + slot
const query = store.getTurnReconciliation(identity.handle)
const byRequest = store.resolveCallerCorrelation({requestId:identity.request})
const result = receipt(query,byRequest,agentId,identity)
console.log(JSON.stringify({challenge, result, high:store.highestIssuedGeneration(agentId)}))
