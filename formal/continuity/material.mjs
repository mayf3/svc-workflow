// This is the isolated native provider and two private readers. The component
// only ever sees receipts. The two roles and the grants below are test inputs.
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {createArtifactExchange,validateControlPlaneReference,createTransportMorphism,
        validateTransportMorphism} from './packages/transport-morphism/src/index.js'

const input=JSON.parse(readFileSync(0,'utf8'))
const hash=b=>createHash('sha256').update(b).digest('hex')
const bytes=Buffer.from(input.bytes,'base64')
assert.equal(hash(bytes),input.hash)
const now=new Date('2026-01-01T00:00:00Z'),expiresAt='2026-02-01T00:00:00Z'
const ex=createArtifactExchange({now:()=>now})
const source={workspaceId:'source',rootInstanceId:input.root,rootVisitId:input.visit}
const version=input.revision
const ref=ex.putArtifact({artifactId:'blog-outline',mediaType:'text/markdown',bytes,
                          source,version,expiresAt})
const meta=validateControlPlaneReference(ref)
assert(meta.bytes<=4096)
assert.equal(ref.sha256,input.hash)
assert.throws(()=>validateControlPlaneReference({...ref,body:'denied'}))
const origin={workspaceId:'source',rootId:input.root,version}
const morphism=createTransportMorphism({source:origin,bytes,expiresAt})
const grants=['review','use']
const read=(name,held)=>{
  const consumer={...origin,workspaceId:name}
  const response=ex.getArtifact(ref,{consumer:{rootInstanceId:consumer.rootId,version}})
  assert.equal(response.readback,'MATCH')
  const checked=validateTransportMorphism({morphism,consumer,bytes:response.bytes,
                                         now,legalDownstreamWorkspaces:held})
  assert(!checked.sameSource && checked.sameVersion && checked.sameRoot)
  // Exercise independent consumption; do not evaluate or return any text.
  const decoded=new TextDecoder('utf-8',{fatal:true}).decode(response.bytes)
  assert(decoded.length>0 && decoded.trim().length>0)
  return {consumer:checked.consumerWorkspaceId,hash:checked.sha256,length:response.bytes.length,
          status:checked.readback,consumed:hash(Buffer.from(decoded,'utf8'))===input.hash}
}
assert.throws(()=>read('unauthorized',grants))
assert.throws(()=>read('use',['review']))
assert.throws(()=>ex.getArtifact(ref,{consumer:{rootInstanceId:input.root+'-other',version}}))
const evidence=input.withdrawn
  ? [read('review',['review'])] : grants.map(id=>read(id,grants))
if(input.withdrawn)assert.throws(()=>read('use',['review']))
assert(evidence.every(r=>r.consumed))
console.log(JSON.stringify({hash:input.hash,length:bytes.length,controlBytes:meta.bytes,
  bodyOnControl:false,foreignRejected:true,partialDenied:true,wrongRootRejected:true,
  readers:evidence}))
