// Verified project blobs in a network-disabled disposable directory.
// stdin is the only path for input material. Only redacted facts leave.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import * as old from './declared/provisioner.mjs'
import * as main from './current/provisioner.mjs'
import { createArtifactExchange, validateControlPlaneReference, CONTROL_PLANE_REFERENCE_FIELDS } from './core/src/index.js'

const input = JSON.parse(readFileSync(0,'utf8'))
const bytes = Buffer.from(input.bytes,'base64')
const sha = x => createHash('sha256').update(x).digest('hex')
assert.equal(sha(bytes),input.hash)
function checkProvisioner(code, name, spec) {
  const a = code.createWorkbenchProvisioner()
  const once = a.provisionWorkbench(spec)
  const again = a.provisionWorkbench(spec)
  assert.equal(once.workbenchId,again.workbenchId)
  assert.equal(once.manifestSha256,again.manifestSha256)
  assert.equal(code.manifestSha256(once.manifest),once.manifestSha256)
  assert.equal(once.budgetDelta,1)
  assert.equal(again.budgetDelta,0)
  assert.equal(spec.artifactExchange.mode,'reference-only')
  assert.equal(spec.artifactExchange.inlineBodyAllowed,false)
  assert.equal(spec.artifactExchange.maxControlPlaneBytes,4096)
  assert.equal(input.domain.startsWith(spec.domainId),true)
  assert.equal(input.owner.startsWith(spec.domainOwnerAgentId),true)
  if (name==='current') {
    const saved = readFileSync('current/workbench.manifest.json')
    const generated = code.canonicalJson(code.buildProjectManifest(once))
    const expected = Buffer.from(JSON.stringify(generated, null, 2)+'\n','utf8')
    assert(saved.equals(expected))
  }
  return { workbenchId: once.workbenchId, manifestHash: once.manifestSha256,
           budget: [once.budgetDelta,again.budgetDelta], sameId: true, sameHash: true }
}
const oldSpec=JSON.parse(readFileSync('declared/fixtures/blog-domain.spec.json','utf8'))
const spec=JSON.parse(readFileSync('current/workbench.spec.json','utf8'))
const declared=checkProvisioner(old,'declared',oldSpec)
const current=checkProvisioner(main,'current',spec)
const attempted = f => {
  try { f(); return 'ok' } catch (e) { if (typeof e.code !== 'string') throw e; return e.code }
}
const pinnedWithCurrent=attempted(()=>old.validateWorkbenchSpec(spec))
const before='2026-01-01T00:00:00Z'
const expiresAt='2026-02-01T00:00:00Z'
const build=()=>createArtifactExchange({now:()=>new Date(before)})
const source={workspaceId:current.workbenchId,rootInstanceId:input.root,rootVisitId:input.sourceVisit}
const put={artifactId:'blog-outline',source,version:input.version,bytes,mediaType:'text/markdown',expiresAt}
const consumer={rootInstanceId:source.rootInstanceId,version:put.version}
const ex=build()
const ref=ex.putArtifact(put)
const control=validateControlPlaneReference(ref)
assert(control.bytes<=4096)
assert.equal(ref.sha256,input.hash)
const observed=ex.getArtifact(ref,{consumer})
assert(observed.bytes.equals(bytes))
assert.equal(observed.readback,'MATCH')
const mutated=build()
const copy=Buffer.from(bytes)
const test=mutated.putArtifact({...put, bytes:copy})
mutated.entries.get(test.sha256).bytes[0]^=1
const rejected=[
  attempted(()=>ex.putArtifact({...put,bytes:Buffer.alloc(0)})),
  attempted(()=>ex.getArtifact(ref,{consumer:{...consumer,rootInstanceId:'another-root'}})),
  attempted(()=>ex.getArtifact(ref,{consumer,now:new Date(expiresAt)})),
  attempted(()=>mutated.getArtifact(test,{consumer})),
  attempted(()=>ex.getArtifact(ref,{consumer:{...consumer,version:'older'}}))
]
assert.deepEqual(rejected,['EMPTY_ARTIFACT','ROOT_MISMATCH','VERSION_EXPIRED','HASH_MISMATCH','VERSION_MISMATCH'])
const oldAfterNew={
  duplicate:attempted(()=>{ex.putArtifact(put);ex.getArtifact(ref,{consumer})}),
  restart:attempted(()=>build().getArtifact(ref,{consumer}))
}
ex.putArtifact({...put,version:'later'})
oldAfterNew.revision=attempted(()=>ex.getArtifact(ref,{consumer}))
ex.putArtifact({...put,source:{...source,rootInstanceId:'second-root'}})
oldAfterNew.otherRoot=attempted(()=>ex.getArtifact(ref,{consumer}))
const envelope={sourcePath:'fixture.md',sha256:ref.sha256,mode:'text'}
const conflicts=[
  attempted(()=>validateControlPlaneReference(envelope)),
  attempted(()=>validateControlPlaneReference({...envelope,body:bytes.toString('utf8')}))
]
// Emit a synthetic reference, never the original root, visit or bytes.
const localRef=build().putArtifact({...put, source:{workspaceId:'local',rootInstanceId:'example',rootVisitId:'example-visit'},
  version:'local-v1',bytes:Buffer.from('fixture note')})
const facts={declared,current, pinnedWithCurrent, committedManifestMatches:true,
  sameContent:observed.bytes.equals(bytes),sourceDigest:input.hash,size:bytes.length,
  wireBytes:control.bytes,allowed:CONTROL_PLANE_REFERENCE_FIELDS,localRef,conflicts,
  rejected,oldAfterNew,policy:'isolated exchange',sentToRealConsumer:false}
process.stdout.write(JSON.stringify(facts))
