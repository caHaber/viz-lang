// Offline cross-check of two shipped compiler entry points. This checks the
// finite compiler-policy stratum and its direct consumers, not a compiler rebuild.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {createHash} from "node:crypto"
import {readFileSync,writeFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {createCompiler} from "../web/engine.js"

const [mode,manifest,...rest]=process.argv.slice(2)
assert.ok(rest.length===0&&(mode===undefined||
  (["--check","--write"].includes(mode)&&manifest)),
"Usage: VIZ_BIN=path VIZ_WASM=path node viz/tests/compiler-bootstrap.mjs [--check|--write MANIFEST]")
// Resolve all paths from the checkout, including under npm --prefix viz.
process.chdir(fileURLToPath(new URL("../../",import.meta.url)))
const executable=process.env.VIZ_BIN??"target/debug/viz"
const wasm=readFileSync(process.env.VIZ_WASM??"target/viz/viz.wasm")
const source=readFileSync("compiler/std/compiler.viz","utf8")
const hash=bytes=>createHash("sha256").update(bytes).digest("hex")
const id=value=>assert.match(value,/^[a-f0-9]{64}$/)
const expectedCode=code=>error=>error.code===code
const request=(op,fields={})=>({op,...fields})

function session(requests){
  const input=requests.map(x=>JSON.stringify(x)).join("\n")+"\n"
  const run=spawnSync(executable,["session"],{input,encoding:"utf8",timeout:45_000,maxBuffer:2**20})
  assert.ifError(run.error)
  assert.equal(run.status,0,run.stderr)
  const replies=run.stdout.trim().split("\n").map(line=>JSON.parse(line))
  assert.equal(replies.length,requests.length)
  return replies
}
function checked(replies){
  return replies.map(reply=>{
    assert.equal(reply.error,undefined,JSON.stringify(reply.error))
    assert.ok(Object.hasOwn(reply,"ok"))
    return reply.ok
  })
}
const analyze=source=>request("check",{source,canonical:true})
const select=(op,program,name,fields={})=>request(op,{program,name,...fields})
const imported=name=>"use std::compiler::"+name+";"
const routeNames=["unsupported","interactive_reference","reference_precision",
  "integer_map","float_map","integer_project","float_project","float_reduce"]
const flagNames=["interaction","summary","explicit","all_i64"]
const operands=["general_finite","either_signed_zero","either_unit"]

// Independent rules for the descriptor contract, prior to calling either host.
function routing(body,interaction,summary,explicit,allInteger){
  switch(body){
    case 0:return 0
    case 1:return allInteger?3:4
    case 2:
      if(interaction)return 1
      if(summary&&explicit)return 7
      if(allInteger)return 5
      return explicit?6:2
    default:throw Error("Invalid test body")
  }
}
function finiteGuard(op,left,right){
  const elision=[
    ()=>[left,right].includes(1),
    ()=>[left,right].includes(1),
    ()=>left>0||right>0,
    ()=>right===2,
  ]
  return !elision[op]()
}
// Independent, symmetric description of the three value classes. Only
// successful operations supply a fact to the next step.
function resultClass(op,left,right){
  if(op===0||op===1)return left===1?right:right===1?left:0
  if(op===2&&[left,right].includes(1))return 1
  if(op===3&&left===1&&right!==1)return 1
  if(op>=4&&left===1&&right===1)return 1
  return left===2&&right===2?2:0
}
const policies=[
  {name:"gpu_lowering",parameters:["body",...flagNames],
    order:{body:["other","kernel","chart"],flags_lsb:flagNames},
    candidates:routeNames,
    descriptors:[0,1,2].flatMap(body=>Array.from({length:16},(_,mask)=>
      [body,...[1,2,4,8].map(flag=>Boolean(mask&flag))])),
    rejected:[[-1,false,false,false,false],[3,false,false,false,false]],
    oracle:routing,edit:"0",editArgs:[2,false,true,true,false]},
  {name:"numeric_guard",parameters:["op","left","right"],
    order:{op:["add","subtract","multiply","divide"],left:operands,right:operands},
    candidates:["omit_finite_result_guard","retain_finite_result_guard"],
    descriptors:[0,1,2,3].flatMap(op=>[0,1,2].flatMap(left=>[0,1,2].map(right=>[op,left,right]))),
    rejected:[[-1,0,0],[4,0,0],[0,-1,0],[0,3,0],[0,0,-1],[0,0,3]],
    oracle:finiteGuard,edit:"false",editArgs:[0,0,0],editError:"E_ENSURES"},
  {name:"numeric_class",parameters:["op","left","right"],
    order:{op:["add","subtract","multiply","divide","minimum","maximum"],left:operands,right:operands},
    candidates:operands,
    descriptors:[0,1,2,3,4,5].flatMap(op=>[0,1,2].flatMap(l=>[0,1,2].map(r=>[op,l,r]))),
    rejected:[[-1,0,0],[6,0,0],[0,-1,0],[0,3,0],[0,0,-1],[0,0,3]],
    oracle:resultClass,edit:"2",editArgs:[5,1,2],editError:"E_ENSURES"},
]
const consumer=`
  chart projection(x:f64,y:f64){compute gpu; missing reject; scatter(x,y);}
  fn guarded(x:f64,y:f64)->f64{x + y}
`
const compiler=await createCompiler(wasm)
try{
  const wasmSource=compiler.check(source)
  const importedSources=policies.map(({name})=>imported(name))
  const [nativeSource,nativeCanonical,...nativeImports]=checked(session([
    analyze(source),analyze(wasmSource.canonical),...importedSources.map(analyze),
  ]))
  id(wasmSource.checker)
  assert.deepEqual([nativeSource.checker,nativeCanonical.checker],Array(2).fill(wasmSource.checker))
  assert.equal(nativeSource.canonical,wasmSource.canonical)
  assert.equal(nativeCanonical.canonical,wasmSource.canonical)
  assert.equal(compiler.check(nativeSource.canonical).canonical,wasmSource.canonical)
  const std=compiler.library()
  const records=[]
  for(const [index,p] of policies.entries()){
    const {name}=p,qualified="std::compiler::"+name,input=importedSources[index]
    const policyId=wasmSource.definitions[name].id
    const wasmImport=compiler.check(input),nativeImport=nativeImports[index]
    id(policyId)
    assert.deepEqual(wasmSource.definitions[name].parameters.map(parameter=>parameter.name),p.parameters)
    assert.equal(wasmImport.checker,wasmSource.checker)
    assert.equal(nativeImport.checker,wasmSource.checker)
    assert.equal(nativeImport.canonical,wasmImport.canonical)
    for(const analysis of [nativeSource,nativeCanonical,wasmImport,nativeImport])
      assert.equal(analysis.definitions[name].id,policyId)
    assert.equal(std.definitions.find(d=>d.module==="compiler"&&d.name===name)?.id,policyId)

    // Emit each policy from both the full source and the installed import.
    // The scalar closure source and the canonical full source must also emit
    // exactly those same bytes. Native artifacts are returned inline by session.
    const emitted=compiler.compile(input,name,"wasm")
    const expectedExports=[{name,kind:"function"}]
    assert.deepEqual(WebAssembly.Module.imports(emitted.module),[])
    assert.deepEqual(WebAssembly.Module.exports(emitted.module),expectedExports)
    const recordBytes=Buffer.from(emitted.bytes)
    const execute=new WebAssembly.Instance(emitted.module).exports[name]
    for(const form of [source,wasmSource.canonical,wasmImport.canonical]){
      const candidate=compiler.compile(form,name,"wasm")
      assert.equal(candidate.id,policyId)
      assert.deepEqual(Buffer.from(candidate.bytes),recordBytes)
    }
    assert.equal(emitted.id,policyId)

    const forms=[[source,nativeSource],[wasmSource.canonical,nativeCanonical],[input,nativeImport]]
    const requests=forms.flatMap(([form,{program}])=>
      [analyze(form),select("compile",program,name,{target:"wasm"})])
    requests.push(...p.descriptors.map(args=>select("run",nativeImport.program,name,{args})),
      ...p.rejected.map(args=>select("run",nativeImport.program,name,{args})))
    const nativeReplies=session(requests)
    for(const artifact of checked(nativeReplies.slice(0,6)).filter((_,i)=>i%2)){
      assert.equal(artifact.id,policyId)
      assert.equal(artifact.target,"wasm")
      assert.deepEqual(Buffer.from(artifact.binary,"base64"),recordBytes)
    }
    const inputValues=args=>args.map(value=>typeof value==="boolean"?Number(value):BigInt(value))
    const nativeOutputs=checked(nativeReplies.slice(6,6+p.descriptors.length))
    const table=Buffer.from(p.descriptors.map((args,i)=>{
      const value=p.oracle(...args)
      const interpreted=compiler.evaluate(input,name,JSON.stringify(args)).result
      assert.equal(JSON.parse(interpreted),value,qualified+" interpreter "+args)
      assert.equal(nativeOutputs[i].id,policyId)
      assert.equal(nativeOutputs[i].execution,"interpreter")
      assert.equal(nativeOutputs[i].value,value,qualified+" native "+args)
      assert.equal(Number(execute(...inputValues(args))),Number(value),qualified+" Wasm "+args)
      return Number(value)
    }))
    assert.deepEqual([...new Set(table)].sort((a,b)=>a-b),p.candidates.map((_,i)=>i))
    for(const [i,args] of p.rejected.entries()){
      assert.equal(nativeReplies[6+p.descriptors.length+i].error?.code,"E_REQUIRES")
      assert.throws(()=>compiler.evaluate(input,name,JSON.stringify(args)),expectedCode("E_REQUIRES"))
      assert.throws(()=>execute(...inputValues(args)),WebAssembly.RuntimeError)
    }

    // A guarded preview changes a local definition and its direct behavior.
    // The same source containing that draft still resolves built-in compiler
    // dependencies to the sealed policy IDs and produces the same artifacts.
    const field=compiler.fields(source,name).find(field=>field.id==="body")
    const edit=value=>[{id:field.id,hash:field.hash,value}]
    const draft=compiler.preview(source,name,edit(p.edit)).source
    const draftId=compiler.check(draft).definitions[name].id
    id(draftId)
    assert.notEqual(draftId,policyId)
    assert.throws(()=>compiler.preview(draft,name,edit(p.edit)),expectedCode("E_EDIT"))
    assert.throws(()=>compiler.preview(source,name,edit(name==="numeric_guard"?"0":"false")),expectedCode("E_TYPE"))
    const draftArgs=JSON.stringify(p.editArgs)
    if(p.editError)assert.throws(()=>compiler.evaluate(draft,name,draftArgs),expectedCode(p.editError))
    else assert.equal(compiler.evaluate(draft,name,draftArgs).result,p.edit)
    const edited=draft+"\n"+consumer
    const kernel=text=>compiler.graph(text,"projection").nodes["backend/kernel"].metadata
    const ir=text=>compiler.ir(text,"guarded")
    assert.deepEqual(compiler.compile(input,name,"wasm").bytes,emitted.bytes)
    assert.deepEqual(kernel(edited),kernel(consumer))
    assert.equal(kernel(edited).lowering_policy_id,wasmSource.definitions.gpu_lowering.id)
    assert.deepEqual(ir(edited),ir(consumer))
    assert.deepEqual(compiler.compile(edited,"guarded","wasm").bytes,
      compiler.compile(consumer,"guarded","wasm").bytes)
    assert.equal(ir(edited).finite_guards.definition_id,wasmSource.definitions.numeric_guard.id)
    assert.equal(ir(edited).operand_classes.definition_id,wasmSource.definitions.numeric_class.id)
    const [nativeDraft]=checked(session([analyze(edited)]))
    assert.equal(nativeDraft.definitions[name].id,draftId)
    const draftReplies=session([analyze(edited),
      select("graph",nativeDraft.program,"projection"),select("ir",nativeDraft.program,"guarded"),
      select("run",nativeDraft.program,name,{args:p.editArgs})])
    const [,graph,guard]=checked(draftReplies.slice(0,3))
    assert.deepEqual(graph.nodes["backend/kernel"].metadata,kernel(edited))
    assert.deepEqual(guard,ir(edited))
    if(p.editError)assert.equal(draftReplies[3].error?.code,p.editError)
    else assert.equal(checked(draftReplies.slice(3))[0].value,Number(p.edit))
    records.push({symbol:qualified,definition_id:policyId,canonical_sha256:hash(wasmImport.canonical),
      order:p.order,candidates:p.candidates,descriptor_count:table.length,
      table_hex:table.toString("hex"),table_sha256:hash(table),
      wasm_bytes:recordBytes.length,wasm_sha256:hash(recordBytes),
      guarded_draft:{definition_id:draftId,stale:"E_EDIT",invalid_type:"E_TYPE"}})
  }
  const report={format:"viz-lang:compiler-bootstrap@1",checker:wasmSource.checker,
    source_sha256:hash(source),canonical_sha256:hash(wasmSource.canonical),policies:records}
  const encoded=JSON.stringify(report,null,2)+"\n"
  if(mode==="--check")assert.equal(readFileSync(manifest,"utf8"),encoded,"Bootstrap manifest differs from checked output")
  if(mode==="--write")writeFileSync(manifest,encoded,{flag:"wx"})
  console.log("Compiler bootstrap matched 48 routing, 36 numeric guard and 54 operand class decisions across native, Wasm and independent rules.")
}finally{compiler.destroy()}
