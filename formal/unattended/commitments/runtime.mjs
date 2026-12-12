// No network, no service directories, no real commands.
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import assert from 'node:assert/strict'
const moduleAt = name => import(pathToFileURL(join(process.argv[2], 'packages/workflow-execution/src', name)))
const delivery = await moduleAt('delivery-reentry.js')
const kernel = await moduleAt('responsibility-kernel.js')
const attempt = { state: 'NEEDS_REVIEW', phase: 'delivery_failed',
  reason: 'delivery_rejected:SESSION_WORKSPACE_MISMATCH', workflowInstanceId: 'example',
  nodeVisitId: 'old', dispatchIntentId: 'dispatch', attemptId: 'first' }
const decision = delivery.decideDeliveryReentry(attempt)
const registered = kernel.toResponsibilityRegistration(attempt, decision)
assert.equal(registered.effect_evidence, 'effect_unknown')
assert.equal(registered.wake_condition, null)
const tests = []
for (const state of kernel.R_STATE) {
  for (const satisfied of [true, false]) {
    const row = { state, claimEpoch: 1, acSatisfied: satisfied, responsible: true }
    const action = kernel.decide(row, registered.effect_evidence)
    assert.equal(action, 'open_durable_reconciliation_no_redispatch')
    tests.push({ state, satisfied, action })
  }
}
process.stdout.write(JSON.stringify({ tests, decision: decision.action, originalKey: registered.original_op_key,
  effect: registered.effect_evidence, reason: registered.wait_reason, wake: registered.wake_condition,
  phase: attempt.phase, newPrompt: !decision.detail.zeroNewPrompt }))
