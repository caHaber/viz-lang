import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from "node:fs"
import {join,resolve} from "node:path"
import {createRuntime} from "../web/engine.js"

const dir=resolve("target/viz")
const gallery=JSON.parse(readFileSync(join(dir,"gallery.json"),"utf8"))
const nativeBin=process.env.VIZ_BIN&&resolve(process.env.VIZ_BIN)
const near=(a,b,eps=1e-4)=>assert.ok(Math.abs(a-b)<=eps,`${a} vs ${b}`)
const nearVec=(a,b)=>a.forEach((v,i)=>near(v,b[i]))

const compareDiagrams=(wasm,nat)=>{
  assert.equal(wasm.kind,nat.kind)
  assert.equal(wasm.vertical,nat.vertical)
  nearVec(wasm.viewport,nat.viewport)
  assert.equal(wasm.nodes.length,nat.nodes.length)
  assert.equal(wasm.edges.length,nat.edges.length)
  wasm.nodes.forEach((n,i)=>{
    const m=nat.nodes[i]
    assert.deepEqual([n.id,n.label,n.layer],[m.id,m.label,m.layer])
    near(n.incoming,m.incoming); near(n.outgoing,m.outgoing); nearVec(n.bounds,m.bounds)
  })
  wasm.edges.forEach((e,i)=>{
    const f=nat.edges[i]
    assert.deepEqual([e.slot,e.source,e.target,e.feedback],[f.slot,f.source,f.target,f.feedback])
    near(e.weight,f.weight); near(e.thickness,f.thickness)
    assert.equal(Boolean(e.cell),Boolean(f.cell))
    if(e.cell)nearVec(e.cell,f.cell)
    assert.equal(Boolean(e.curve),Boolean(f.curve))
    if(e.curve)e.curve.forEach((pt,j)=>nearVec(pt,f.curve[j]))
  })
}

const runtime=await createRuntime(readFileSync("target/viz/viz.wasm"),{compute:"wasm"})
try{
  const compiler=runtime.compiler
  const {definitions}=compiler.library()
  const entries=gallery.examples.filter(e=>["flow","sankey","matrix"].includes(e.programs[0]?.mark))
  assert.ok(entries.length>0)
  const seen=new Set()
  for(const e of entries){
    seen.add(e.id)
    const p=e.programs[0]
    const dataPath=join(dir,e.assets[0].href)
    const {rows,categories}=JSON.parse(readFileSync(dataPath,"utf8"))
    const chart=await runtime.prepare(p.source,p.name,rows,categories)
    assert.equal(chart.execution.target,"Wasm")
    assert.equal(chart.execution.transfers.readback,0)
    assert.equal(chart.execution.transfers.upload,0)
    assert.equal(compiler.check(p.source).definitions[p.name].id,p.id)
    const {diagram}=runtime.layout(chart,960,560)
    assert.equal(diagram.nodes.length,categories.length)
    assert.equal(diagram.edges.length,rows.length)
    const inc=Array(categories.length).fill(0),out=Array(categories.length).fill(0)
    rows.forEach(([s,t,w],i)=>{
      const edge=diagram.edges[i]
      assert.deepEqual([edge.slot,edge.source,edge.target,edge.weight],[i,s,t,w])
      out[s]+=w; inc[t]+=w
    })
    diagram.nodes.forEach((n,i)=>{
      assert.deepEqual([n.id,n.label,n.incoming,n.outgoing],[i,categories[i],inc[i],out[i]])
    })
    if(e.id==="architecture-ir"){
      const {name,root,args}=e.numeric_flow
      const fn=e.programs[1]
      assert.equal(fn.id,root)
      assert.equal(compiler.ir(fn.source,name).definition_id,root)
      assert.equal(compiler.ir(fn.source,name,args),1)
      assert.deepEqual(compiler.irFlow(fn.source,name),{categories,rows})
      if(nativeBin)assert.deepEqual(JSON.parse(execFileSync(nativeBin,["ir","-",name,"--flow"],{input:fn.source,encoding:"utf8"})),{categories,rows})
    }
    if(e.id==="architecture-trace"){
      const {name,root,focus}=e.graph_focus
      const producer=e.programs[1]
      assert.equal(producer.id,root)
      assert.equal(compiler.graph(producer.source,name).root,root)
      assert.deepEqual(compiler.graphFlow(producer.source,name,focus),{categories,rows})
      assert.equal(focus,"links/histogram")
      if(nativeBin){
        const native=execFileSync(nativeBin,["graph","viz/examples/stream-lab.viz",name,"--flow",focus])
        assert.deepEqual(JSON.parse(native),{categories,rows})
      }
    }
    if(e.id==="architecture-dependencies"){
      const labels=[...new Set(definitions.map(d=>d.module))].sort()
      const byName=new Map(definitions.map(d=>[d.name,d]))
      const counts=new Map()
      for(const d of definitions)for(const name of d.calls){
        const callee=byName.get(name)
        assert.ok(callee,"unresolved call "+name)
        const k=labels.indexOf(d.module)*labels.length+labels.indexOf(callee.module)
        counts.set(k,(counts.get(k)??0)+1)
      }
      const expected=[...counts.keys()].sort((a,b)=>a-b).map(k=>[Math.floor(k/labels.length),k%labels.length,counts.get(k)])
      assert.deepEqual(categories,labels)
      assert.deepEqual(rows,expected)
    }
    if(e.id==="architecture-population"){
      const [all,west,east,low,high]=diagram.nodes
      assert.equal(all.incoming,0)
      assert.equal(all.outgoing,49*49)
      assert.equal(west.incoming,25*49)
      assert.equal(east.incoming,24*49)
      assert.equal(west.incoming,west.outgoing)
      assert.equal(east.incoming,east.outgoing)
      assert.equal(west.incoming+east.incoming,all.outgoing)
      assert.equal(low.incoming+high.incoming,all.outgoing)
      assert.equal(low.outgoing+high.outgoing,0)
    }
    if(nativeBin){
      const tmp=mkdtempSync(resolve("target","diagram-parity-"))
      try{
        const src=join(tmp,p.name+".viz")
        writeFileSync(src,p.source)
        const {diagram:nat}=JSON.parse(execFileSync(nativeBin,["plot",src,p.name,dataPath],{encoding:"utf8",maxBuffer:4<<20}))
        compareDiagrams(diagram,nat)
      }finally{rmSync(tmp,{recursive:true,force:true})}
    }
  }
  for(const id of ["architecture","architecture-review","architecture-population","architecture-dependencies","architecture-trace","architecture-ir","architecture-targets",
    "studio-std_flow_map","studio-std_row_flow","studio-std_dependency_matrix"])assert.ok(seen.has(id),id)
  console.log(seen.size+" directed diagrams checked in Wasm"+(nativeBin?" and native Rust":"")+". Module calls and ridge counts agree.")
}finally{runtime.destroy()}
