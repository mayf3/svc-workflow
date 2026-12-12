// Actual self-service implementation with its installed test rig. The caller
// passes only the scheduler code path. No runtime jobs or external recipients.
import assert from 'node:assert/strict'
import { readFile, realpath } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

const pkg = process.argv[2]
const harness = pathToFileURL(join(pkg, 'test/self-service/harness.js'))
const { trusted, createSelfServiceRig } = await import(harness)
const cleanup = []
const fixture = await createSelfServiceRig({ after: callback => cleanup.push(callback) })
const { store, call, dir } = fixture
const self = trusted('agt_fixture_author')
const other = trusted('agt_fixture_helper')
const v9 = 'fixture definitionVersionId=old outlineRef outlineSha256 review required'
const v10 = 'fixture definitionVersionId=new outlineRef outlineSha256 artifactTransport review required'
const expected = job => ({ schedule_revision: job.scheduleRevision, updated_at_ms: job.updatedAtMs })
const statuses = r => r.ok === true ? 'ok' : r.error.code
const read = async () => {
  const disk = JSON.parse(await readFile(join(dir, 'jobs.json'), 'utf8'))
  const saved = await store.loadDoc({ force: true })
  assert.equal(disk.jobs.length, 1)
  assert.equal(disk.occurrences.length, 0)
  assert.equal(saved.jobs[0].payload.message, disk.jobs[0].payload.message)
  return disk.jobs[0]
}
try {
  assert((await realpath(dir)).startsWith((await realpath(tmpdir())) + '/'))
  const created = await call('create', { name: 'isolated', logical_key: 'fixture:article',
    schedule_kind: 'cron', cron_expr: '7 0 * * *', timezone: 'Asia/Shanghai',
    message: v9, delivery_mode: 'none' }, self)
  assert.equal(created.ok, true)
  const before = await read()
  assert.equal(before.agentId, self.agentId)
  const args = { job_id: created.result.jobId, message: v10, expected_revision: expected(before) }
  const foreign = await call('update', args, other)
  assert.equal(foreign.ok, false)
  assert.deepEqual(await read(), before)
  const updated = await call('update', args, self)
  assert.equal(updated.ok, true)
  const after = await read()
  assert.equal(after.payload.message, v10)
  assert.deepEqual(after.schedule, before.schedule)
  assert.equal(after.id, before.id)
  assert.equal(after.agentId, before.agentId)
  assert.equal(after.delivery.mode, 'none')
  const stale = await call('update', { ...args, message: v9 }, self)
  assert.equal(stale.ok, false)
  assert.deepEqual(await read(), after)
  // A failed smoke test is simulated. Restore only with a fresh revision.
  const restore = await call('update', { ...args, message: v9, expected_revision: expected(after) }, self)
  assert.equal(restore.ok, true)
  const final = await read()
  assert.equal(final.payload.message, v9)
  assert.equal(final.id, before.id)
  assert.deepEqual(final.schedule, before.schedule)
  const delayed = await call('update', args, self)
  assert.equal(delayed.ok, false)
  assert.deepEqual(await read(), final)
  process.stdout.write(JSON.stringify({
    caller: 'synthetic', data: 'test store', grantSource: 'empty rig', create: statuses(created),
    foreign: statuses(foreign), owner: statuses(updated), stale: statuses(stale),
    rollback: statuses(restore), delayed: statuses(delayed),
    revisions: [before, after, final].map(j => j.scheduleRevision),
    messageRoundTrip: true, sameId: true, sameSchedule: true, jobs: 1, occurrences: 0,
    delivered: false, actualWorkflowStarted: false
  }))
} finally {
  for (const callback of cleanup.reverse()) await callback()
}
