// Offline inputs only. Both resolution callbacks are test doubles.
import {
  backoffForRetry,
  hasNonTerminalOccurrence,
  retryCandidate,
} from "./packages/scheduler/src/eligibility.js"
import assert from "node:assert/strict"
import { createOwnerAssistanceResumeOperations } from "./packages/workflow-execution/src/owner-assistance-resume-engine.js"
import * as ledger from "./packages/scheduler/src/occurrence-model.js"

const table = []
for (let i = 0; i < 512; i++) {
  const bit = (n) => Boolean(i & (1 << n))
  const job = {
    id: "j",
    enabled: bit(0),
    scheduleRevision: 1,
    retry: { auto: bit(1) },
    schedule: { kind: "every" },
  }
  const chain = i >> 6
  const occurrences = []
  for (let z = 0; z <= chain; z++) {
    occurrences.push({
      jobId: "j",
      occurrenceId: "exec" + z,
      ...(z ? { retryOfOccurrenceId: "exec" + (z - 1) } : {}),
      state: bit(2) || z < chain ? "failed" : "succeeded",
      scheduleRevision: bit(3) ? 1 : 0,
      admittedAt: 2 * z,
      endedAt: 2 * z + 1,
    })
  }
  if (!bit(4)) {
    occurrences.push({
      jobId: "j",
      occurrenceId: "pending",
      state: "admitted",
      admittedAt: 2 * chain + 2,
      scheduleRevision: 1,
    })
  }
  const delay = backoffForRetry("every", chain)
  const nowMs = 2 * chain + 1 + delay - (bit(5) ? 0 : 1)
  const retry = retryCandidate({ job, occurrences, nowMs })
  if (retry) {
    assert.equal(retry.retryOfOccurrenceId, "exec" + chain)
    assert.equal(retry.chain, chain)
  }
  const free = !hasNonTerminalOccurrence(occurrences, "j")
  table.push(
    delay + Number(Boolean(free && retry && !retry.exhausted && retry.due)),
  )
}

const names = [
  undefined,
  "settled",
  "evicted",
  "restart_lost",
  "never_existed",
  "pending",
  "recovering",
  "throw",
]
const rows = []
for (let i = 0; i < 2048; i++) {
  const bit = (k) => Boolean(i & (1 << k))
  const query = (k) => {
    if (k === 7) throw new Error("fixture not available")
    return k === 0 ? undefined : { state: names[k] }
  }
  const call = createOwnerAssistanceResumeOperations({
    getTurnReconciliation: (ref) => {
      assert.equal(ref, "fixed")
      return query(i % 8)
    },
    resolveCallerCorrelation: bit(10)
      ? ({ requestId }) => {
        assert.equal(requestId, "bound")
        return query((i >> 3) % 8)
      }
      : undefined,
  })
  const item = {
    state: bit(6) ? "NEEDS_REVIEW" : "RUNNING",
    judgment: bit(7) ? "run_ended_no_submission" : "different",
  }
  if (bit(8)) {
    item.delivered = {
      requestId: "bound",
      reconciliationHandle: bit(9) ? "fixed" : undefined,
    }
  }
  const v = call.queryTurnReconciliation(item)
  const selected = names.indexOf(v?.state)
  const ok = call.canOwnerResume(item, call.queryTurnReconciliation)
  assert.ok(selected >= 0 && selected <= 6 && typeof ok === "boolean")
  rows.push(selected + 8 * Number(ok))
}

const types = ["natural", "retry", "catchup"]
const slots = [
  "nominalScheduledAt",
  "retryOfOccurrenceId",
  "catchUpOfNominalAt",
]
const base = {
  id: "lab",
  scheduleRevision: 3,
  agentId: "lab",
  payload: { kind: "agentTurn", message: "fixture" },
}
// All 24 combinations of kind and *presence* of three well-typed fields.
// Each query calls the original ledger's ID selector. This is intentionally
// not a claim that unspecified extra fields are allowed by every API.
const selection = []
for (const [idx, kind] of types.entries()) {
  const ex = ledger.buildOccurrenceRecord({
    job: base,
    kind,
    nominalScheduledAt: 20,
    retryOfOccurrenceId: "prior",
    catchUpOfNominalAt: 31,
    admittedAt: 40,
  })
  ledger.validateOccurrenceRecord(ex)
  assert.deepEqual(slots.filter((s) => s in ex), [slots[idx]])
  for (let mask = 0; mask < 8; mask++) {
    const input = {
      jobId: base.id,
      scheduleRevision: base.scheduleRevision,
      kind,
    }
    for (let k = 0; k < 3; k++) {
      if (mask & (1 << k)) input[slots[k]] = [20, "prior", 31][k]
    }
    try {
      const id = ledger.deriveOccurrenceId(input)
      assert.equal(id, ex.occurrenceId)
      selection.push(idx + 1)
    } catch (e) {
      if (
        !(e instanceof TypeError) ||
        !e.message.includes("requires its slot coordinate")
      ) throw e
      selection.push(0)
    }
  }
}

process.stdout.write(
  JSON.stringify({ policy: table, resume: rows, slot: selection }),
)
