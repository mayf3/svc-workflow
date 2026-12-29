// Input is the selected metadata projection in physical WAL order, never the raw ledger.
import { readFileSync } from 'node:fs'
import { applyLedgerEvent } from './ledger-events.js'
import { attemptIdFor, validateIntentIds } from './attempt-identity.js'
import { staleCreditAt } from './recovery/continuation.js'
import { validateRunReceipt } from './recovery/original-evidence.js'
import { reviewDuty } from './recovery/review.js'

function requireFact(ok) {
  if (!ok) throw new Error('unsupported history')
}

function plan(previous, e) {
  validateIntentIds(e)
  const generation = (previous?.generation ?? 0) + 1
  requireFact((e.generation ?? 1) === generation && e.attemptId === attemptIdFor(e.nodeVisitId, generation))
  if (!previous) {
    requireFact(e.retryReason === undefined && e.assistanceResume === undefined && e.previousAttemptId === undefined)
    return
  }
  requireFact(previous.delivered && previous.judgment !== 'run_outcome_unknown')
  if (e.retryReason === 'owner_assistance_resolved') {
    // Core checks the exact case proof, predecessor identity, version order and consumption.
    requireFact(previous.phase === 'reconciled' && previous.judgment === 'run_ended_no_submission')
  } else {
    requireFact(e.retryReason === 'stale_no_progress' && e.assistanceResume === undefined &&
      (e.previousAttemptId === undefined || e.previousAttemptId === previous.attemptId) &&
      previous.phase === 'stale_superseded' && staleCreditAt(previous, e.preDeliveryWorkflowStateVersion))
  }
}

const attempts = new Map()
for (const e of JSON.parse(readFileSync(0, 'utf8'))) {
  const previous = attempts.get(e.nodeVisitId.toLowerCase())
  if (e.kind === 'attempt_planned') {
    plan(previous, e)
  } else {
    requireFact(previous && (e.attemptId === undefined || previous.attemptId === e.attemptId))
    if (e.kind === 'stale_superseded') {
      // A generic terminal judgment is neither a stale marker nor a retry permit.
      requireFact(previous.delivered && (previous.state === 'ACTIVE' && previous.phase === 'run_delivered' ||
        reviewDuty(previous) === 'verifyRetry'))
    } else if (e.kind === 'run_delivered') {
      // The historical reducer alone tolerates receipts that live admission rejects.
      validateRunReceipt(e)
      requireFact(!previous.delivered && previous.attemptId === e.requestId &&
        (previous.deliveryProtocol === undefined || previous.deliveryStartedAtMs !== undefined))
    } else if (e.kind === 'reconciled') {
      requireFact(['SETTLED', 'NEEDS_REVIEW'].includes(e.verdict))
    }
  }
  applyLedgerEvent(attempts, e)
}
process.stdout.write('OK')
