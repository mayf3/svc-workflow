import * as tool from './provisioner.mjs'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import {createHash} from 'node:crypto'

const result = {}
for (const project of ['blog-publishing','workflow-ops']) {
  const spec=JSON.parse(fs.readFileSync(project+'/workbench.spec.json'))
  const w=tool.createWorkbenchProvisioner()
  const built=w.provisionWorkbench(spec)
  const rerun=w.provisionWorkbench(spec)
  assert.equal(built.budgetDelta,1)
  assert.equal(rerun.budgetDelta,0)
  const canonical=tool.manifestSha256(built.manifest)
  const body=tool.canonicalJson(tool.buildProjectManifest(built))
  assert.equal(canonical,body.manifestSha256)
  const saved=fs.readFileSync(project+'/workbench.manifest.json')
  assert.deepEqual(saved,Buffer.from(JSON.stringify(body,null,2)+'\n'))
  assert.equal(body.artifactExchange.inlineBodyAllowed,false)
  assert.equal(body.artifactExchange.mode,'reference-only')
  assert.equal(body.businessKey,project)
  const hash=createHash('sha256').update(saved).digest('hex')
  assert.notEqual(canonical,hash)
  result[project]={fileSha256:hash,canonicalSha256:canonical,extraCost:rerun.budgetDelta}
}
console.log(JSON.stringify(result))
