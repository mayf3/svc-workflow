// Private fixture only. The host fixes the receiver list and supplies an
// opaque source-workbench binding. No material or source identity is logged.
import {readFileSync} from 'node:fs'
import {createHash} from 'node:crypto'
import {createArtifactExchange, validateControlPlaneReference, createTransportMorphism,
        validateTransportMorphism} from './packages/transport-morphism/src/index.js'

const hash = value => createHash('sha256').update(value).digest('hex')
const digest = fields => hash(JSON.stringify(fields))
function check(ok) {
  if (!ok) throw new Error('invalid isolated receipt')
}

function exchange(input) {
  const {binding, root, visit, revision:version, withdrawn} = input
  check(typeof withdrawn === 'boolean' && typeof binding === 'string' &&
        /^[0-9a-f]{64}$/.test(binding) && binding !== '0'.repeat(64))
  check([root, visit, version].every(x => typeof x === 'string' && /^[A-Za-z0-9][A-Za-z0-9.:_-]*$/.test(x)))
  const bytes = Buffer.from(input.bytes, 'base64')
  check(bytes.length > 0 && hash(bytes) === input.hash)
  const now = new Date('2026-01-01T00:00:00Z'), expiresAt = '2026-02-01T00:00:00Z'
  const ex = createArtifactExchange({now:()=>now})
  const source = Object.freeze({workspaceId:binding, rootInstanceId:root, rootVisitId:visit})
  const artifactId = 'blog-outline', mediaType = 'text/markdown'
  const expected = validateControlPlaneReference({
    artifactId, workbenchId:binding, sha256:input.hash, rootInstanceId:root, rootVisitId:visit,
    version, sizeBytes:bytes.length, mediaType,
  })
  const ref = Object.freeze(ex.putArtifact({artifactId, mediaType, bytes, source, version, expiresAt}))
  const meta = validateControlPlaneReference(ref)
  check(meta.bytes <= 4096 && meta.canonicalJson === expected.canonicalJson)
  const control = hash(meta.canonicalJson)
  const coordinate = digest(['oc-coordinate-v1', ref.workbenchId, control])
  const origin = Object.freeze({workspaceId:ref.workbenchId, rootId:ref.rootInstanceId, version:ref.version})
  const morphism = createTransportMorphism({source:origin, bytes, expiresAt})
  let inlineDenied = false
  try { validateControlPlaneReference({...ref, body:'denied'}) }
  catch (err) { inlineDenied = err.code === 'INLINE_BODY_FORBIDDEN' }
  check(inlineDenied)

  // Only these fixture workspaces are eligible. Negative controls may narrow
  // this list, never expand it. A denial must occur before touching the store.
  const reviewOnly = Object.freeze(['review'])
  const allowed = withdrawn ? reviewOnly : Object.freeze(['review', 'use'])
  const forbidden = new Error('preflight denied')
  let attempts = 0, preflightDenied = 0, deniedReads = 0, nativeRootDenied = 0
  function fetch(consumer) {
    attempts++
    return ex.getArtifact(ref, {consumer})
  }
  function read(name, held) {
    if (!allowed.includes(name) || !held.includes(name)) throw forbidden
    const consumer = {...origin, workspaceId:name}
    const entry = ex.entries.get(ref.sha256)
    // Native getArtifact checks root/version/hash. Verify the other actual
    // store coordinates too, including the producing Visit and workbench.
    check(entry && entry.expiresAt === expiresAt &&
          ['workbenchId','rootInstanceId','rootVisitId','artifactId','version',
           'mediaType','sizeBytes'].every(key => entry[key] === ref[key]))
    const response = fetch({rootInstanceId:consumer.rootId, version:consumer.version})
    check(response.readback === 'MATCH' && response.sha256 === ref.sha256 &&
          response.artifactId === ref.artifactId && response.version === ref.version &&
          response.sizeBytes === ref.sizeBytes && response.bytes.length === ref.sizeBytes)
    const checked = validateTransportMorphism({
      morphism, consumer, bytes:response.bytes, now, legalDownstreamWorkspaces:held,
    })
    check(checked.schema === 'transport-morphism-receipt-v1' && checked.CoreSafetyValid === true &&
          !checked.sameSource && checked.sameVersion && checked.sameRoot &&
          checked.rootId === ref.rootInstanceId && checked.version === ref.version &&
          checked.sourceWorkspaceId === ref.workbenchId && checked.consumerWorkspaceId === name &&
          checked.readback === 'MATCH' && checked.sha256 === ref.sha256)
    const decoded = new TextDecoder('utf-8', {fatal:true}).decode(response.bytes)
    const consumed = decoded.trim().length > 0 && hash(Buffer.from(decoded,'utf8')) === ref.sha256
    check(consumed)
    const receipt = digest(['oc-receipt-v1', checked.sourceWorkspaceId, coordinate, control,
      checked.consumerWorkspaceId, 'reference', checked.sha256, response.bytes.length,
      checked.readback, consumed])
    return {consumer:checked.consumerWorkspaceId, hash:checked.sha256, length:response.bytes.length,
      status:checked.readback, consumed, binding:checked.sourceWorkspaceId, coordinate, control,
      preflight:true, receipt}
  }
  function deny(name, held) {
    const before = attempts
    let denied = false
    try { read(name, held) }
    catch (err) { denied = err === forbidden }
    deniedReads += attempts - before
    check(denied && attempts === before)
    preflightDenied++
  }
  deny('unauthorized', allowed)
  deny('use', reviewOnly)
  // Independent native rejection test under the fixture producer, not an
  // attempted fetch by an unauthorized downstream workspace.
  try { fetch({rootInstanceId:root+'-other', version}) }
  catch (err) { if (err.code === 'ROOT_MISMATCH') nativeRootDenied++ }
  check(nativeRootDenied === 1)
  const readers = allowed.map(name => read(name, allowed))
  if (withdrawn) deny('use', allowed)
  const reads = attempts - nativeRootDenied
  check(deniedReads === 0 && reads === readers.length)
  return {hash:ref.sha256, length:ref.sizeBytes, controlBytes:meta.bytes, bodyOnControl:false,
    foreignRejected:true, partialDenied:true, wrongRootRejected:true, readers, binding:ref.workbenchId,
    coordinate, control, preflightDenied, deniedReads, reads, nativeRootDenied}
}

try {
  console.log(JSON.stringify(exchange(JSON.parse(readFileSync(0,'utf8')))))
} catch {
  // Do not expose native error messages, inputs or material through diagnostics.
  process.exitCode = 1
}
