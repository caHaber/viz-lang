// Pointer-free Wasm replies can be reused. Their JavaScript projections
// must stay independent, and a new checked program gets its own evidence.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {denseInput} from "../web/dense.js"

const wasm=readFileSync(process.argv[2] ?? new URL("../../target/viz/viz.wasm",import.meta.url))
const runtime=await createRuntime(wasm,{compute:"wasm"})
const compiler=runtime.compiler
try {
  const expr="pub fn twice(x:f64)->f64{x*2.0}"
  const firstModule=compiler.compile(expr,"twice","wasm")
  assert.equal(firstModule.cache.module,false)
  firstModule.bytes.fill(0)
  const secondModule=compiler.compile(expr,"twice","wasm")
  assert.equal(secondModule.cache.module,true)
  assert.equal(new WebAssembly.Instance(secondModule.module).exports.twice(3),6)
  const nextModule=compiler.compile(expr.replace("2.0","3.0"),"twice","wasm")
  assert.equal(nextModule.cache.module,false)
  assert.equal(new WebAssembly.Instance(nextModule.module).exports.twice(3),9)
  assert.throws(()=>compiler.compile(expr.replace("2.0","true"),"twice","wasm"),{code:"E_TYPE"})
  assert.equal(compiler.compile(expr,"twice","wasm").cache.module,true)
  const source="use std::charts::spiral;"
  const cold=compiler.check(source)
  assert.equal(cold.cache_hit,false)
  assert.ok(cold.checked.includes("spiral"))
  const id=cold.definitions.spiral.id
  const warm=compiler.check(source)
  assert.equal(warm.cache_hit,true)
  assert.deepEqual(warm.checked,[])
  warm.definitions.spiral.id="local mutation"
  assert.equal(compiler.check(source).definitions.spiral.id,id)
  const graph=compiler.graph(source,"spiral")
  const table=compiler.graphFlow(source,"spiral")
  assert.deepEqual(table.categories,Object.keys(graph.nodes).sort())
  for(const [from,to,weight] of table.rows){
    assert.equal(weight,1)
    assert.ok(graph.nodes[table.categories[to]].dependencies.includes(table.categories[from]))
  }
  const focused=compiler.graphFlow(source,"spiral","links/histogram")
  const slot=focused.categories.indexOf("links/histogram")
  assert.ok(slot>=0&&focused.rows.every(([a,b])=>a===slot||b===slot))
  const saved=structuredClone(focused)
  focused.rows[0][0]=100
  assert.deepEqual(runtime.graphFlow(source,"spiral","links/histogram"),saved)
  assert.throws(()=>compiler.graphFlow(source,"spiral","absent"),{code:"E_GRAPH_FLOW"})
  graph.nodes["links/bin"].metadata.name="changed"
  assert.equal(compiler.graph(source,"spiral").nodes["links/bin"].metadata.name,"linked_bin")
  compiler.fields(source,"linked_bin")[0].value="not a field"
  assert.match(compiler.fields(source,"linked_bin")[0].value,/floor/)
  const original=compiler.library().definitions.find(d=>d.name==="spiral")
  assert.equal(original.id,id)
  const clone=compiler.library()
  clone.definitions.splice(0)
  assert.ok(compiler.library().definitions.some(d=>d.name==="linked_selected"))
  for(let i=0;i<2;i++)assert.throws(()=>compiler.graph(source,"missing"),{code:"E_UNKNOWN"})
  const edited=original.linked_source.replace(/title "[^"]+"/,'title "Counterfactual"')
  const check=compiler.check(edited)
  assert.equal(check.cache_hit,false)
  assert.notEqual(check.definitions.spiral.id,id)
  assert.equal(check.definitions.linked_bin.id,cold.definitions.linked_bin.id)
  assert.equal(compiler.graph(edited,"spiral").root,check.definitions.spiral.id)
  assert.equal(compiler.graph(source,"spiral").root,id)
  for(let i=0;i<10;i++)compiler.check(edited.replace("Counterfactual","Plot "+i))
  assert.equal(compiler.check(source).cache_hit,false,"evicted programs must be checked again")
  assert.equal(compiler.check(source).cache_hit,true)
  const a=denseInput("spiral",65536),b=denseInput("spiral",262144)
  assert.deepEqual(a.values,b.values.subarray(0,a.values.length))
  const wave=denseInput("interference",65536)
  assert.deepEqual([...wave.values.subarray(0,2)],[-1.5,-1.5])
  assert.deepEqual([...wave.values.subarray(-2)],[1.5,1.5])
  const scalar=name=>new WebAssembly.Instance(compiler.compile("use std::geometry::"+name+";",name,"wasm").module).exports[name]
  const phase=scalar("spiral_phase"),lift=scalar("spiral_lift")
  const height=scalar("interference_height")
  // The standard library uses a polynomial approximation to a sine in
  // turns. Bound it against an independent trigonometric reference.
  for(let i=0;i<1024;i++){
    const [radius,arm,jitter,depth]=a.values.subarray(i*4,i*4+4)
    const t=phase(radius,arm,jitter)
    assert.equal(t,arm+.83*radius+(.055-.03*radius)*jitter)
    const expected=.11*Math.sin(4*Math.PI*t)*radius+(.045+.21*(1-radius)**2)*depth
    assert.ok(Math.abs(lift(radius,t,depth)-expected)<.00013)
    const [x,y]=wave.values.subarray(i*126,i*126+2)
    const radial=x=>Math.cos(2*Math.PI*2.2*Math.hypot(x,y))/(1+2*Math.hypot(x,y))
    assert.ok(Math.abs(height(x,y)-(radial(x-.52)+radial(x+.52)))<.0023)
    assert.equal(height(x,y),height(-x,-y))
  }
  const braid=compiler.closure("use std::charts::braid;","braid")
  const probe=runtime.referenceSample(braid.source,"braid",[[0,0,.25],[.5,.3,.1]])
  assert.equal(probe.id,braid.id)
  assert.equal(probe.device_plan_executed,false)
  assert.deepEqual(probe.links.projection,["x","y"])
  assert.equal(probe.links.selection,"linked_selected")
  assert.equal(probe.chart.series[0].points.length,2)
  assert.throws(()=>runtime.referenceSample(braid.source,"braid",Array(4097).fill([0,0,0])),{code:"E_LIMIT"})
  await assert.rejects(()=>runtime.prepare(braid.source,"braid",[[0,0,.25]],[],{resident:false}),/GPU/)
  const plume=scalar("thermal_plume")
  for(let i=0;i<4096;i++){
    const v=plume((i%16)/7.5-1,((i>>4)%16)/7.5-1,(i>>8)/7.5-1)
    assert.ok(Number.isFinite(v)&&v>=0&&v<=27.5)
  }
  const read=file=>readFileSync(new URL("../../"+file,import.meta.url),"utf8")
  const multi=read("examples/observatory/iris.viz")
  const unit=compiler.closure(multi,"iris_summary")
  assert.deepEqual(unit.definitions,["iris_summary"])
  assert.equal(compiler.check(unit.source).definitions.iris_summary.id,unit.id)
  assert.throws(()=>compiler.closure(multi,"unknown"),{code:"E_IMPORT"})
  const tickRoot="use std::stats::cartesian_tick_step;"
  const tick=compiler.compile(tickRoot,"cartesian_tick_step","wasm")
  const chooser=new WebAssembly.Instance(tick.module).exports.cartesian_tick_step
  for(const [rough,decade,whole,expected] of [
    [1,1,false,1],[2,1,false,2],[2.01,1,false,2.5],[2.5,1,true,3],
    [4,1,false,5],[5.01,1,false,10],[.011,.01,true,1],[1.5e308,1e308,false,0],
    [Number.MIN_VALUE,Number.MIN_VALUE,false,Number.MIN_VALUE]
  ]){
    assert.equal(chooser(rough,decade,+whole),expected)
    assert.equal(Number(compiler.evaluate(tickRoot,"cartesian_tick_step",JSON.stringify([rough,decade,whole])).result),expected)
  }
  assert.throws(()=>chooser(-1,1,0),WebAssembly.RuntimeError)
  const axes=compiler.graph(read("viz/examples/envelope.viz"),"envelope").nodes["backend/layout_ticks"]
  assert.equal(axes.metadata.definition_id,tick.id)
  assert.equal(axes.metadata.placement,"cpu")
  const libs=compiler.library().definitions
  for(const [chart,symbols] of [
    ["histogram",["histogram_slot","axis_fraction","cartesian_tick_step","cartesian_domain_endpoint"]],
    ["cloud",["axis_fraction","spatial_tick_step","spatial_domain_endpoint"]],
    ["proportions",[]]
  ]){
    const nodes=compiler.graph("use std::charts::"+chart+";",chart).nodes
    const ops=Object.values(nodes).filter(n=>n.kind==="reference_layout")
    assert.deepEqual(ops.map(op=>op.metadata.symbol.split("::").at(-1)).sort(),symbols.sort())
    for(const op of ops){
      const def=libs.find(d=>("std::"+d.module+"::"+d.name)===op.metadata.symbol)
      assert.equal(op.metadata.definition_id,def.id)
      assert.equal(op.metadata.execution,"generated_rust")
    }
    if(chart!=="proportions")assert.ok(nodes["backend/axis_fraction"].dependencies.includes("backend/layout_domain"))
    if(chart==="histogram")assert.ok(nodes["backend/histogram_slot"].dependencies.includes("backend/axis_fraction"))
  }
  const exactNumber = value => Object.is(value,-0) ? "-0.0" : JSON.stringify(value)
  for(const [name,spatial] of [["cartesian_domain_endpoint",false],["spatial_domain_endpoint",true]]){
    const source="use std::viz::"+name+";"
    const compiled=compiler.compile(source,name,"wasm")
    const endpoint=new WebAssembly.Instance(compiled.module).exports[name]
    for(const [low,high] of [
      [-0,0],[-0,1],[-1,-0],[20,20],[-20,-20],
      [Number.MIN_VALUE,Number.MIN_VALUE],[-Number.MIN_VALUE,-Number.MIN_VALUE],
      [Number.MAX_VALUE,Number.MAX_VALUE],[-Number.MAX_VALUE,-Number.MAX_VALUE],[-Number.MAX_VALUE,Number.MAX_VALUE],
    ]){
      const pad=spatial?Math.max(0.05*Math.abs(low),1):low===0?1:Math.max(Math.abs(low)*0.1,Number.MIN_VALUE)
      for(const upper of [false,true]){
        const expected=low<high?(upper?high:low):upper?Math.min(high+pad,Number.MAX_VALUE):Math.max(low-pad,-Number.MAX_VALUE)
        assert.ok(Object.is(endpoint(low,high,+upper),expected),name)
        const args="["+[exactNumber(low),exactNumber(high),String(upper)].join(",")+"]"
        assert.ok(Object.is(Number(compiler.evaluate(source,name,args).result),expected),name)
      }
    }
    assert.throws(()=>endpoint(1,-1,1),WebAssembly.RuntimeError)
    assert.throws(()=>endpoint(0,Infinity,1),WebAssembly.RuntimeError)
  }
  const spatialChart=runtime.bind("use std::charts::cloud;","cloud",[[1,2,3]])
  assert.throws(()=>runtime.layout(spatialChart,400,300,[[1,0],[1,2],[3,4]]),{code:"E_LAYOUT"})
  assert.ok(runtime.layout(spatialChart,400,300).lines.length)
  const identity="fn id(n:i64)->i64{n}"
  assert.equal(compiler.evaluate(identity,"id","[9223372036854775807]").result,"9223372036854775807")
  assert.throws(()=>compiler.evaluate(identity,"id","[9223372036854775808]"),{code:"E_ARG"})
  assert.throws(()=>compiler.evaluate(identity,"id",["1"]),TypeError)
  assert.throws(()=>compiler.evaluate(identity,"id","[true]"),{code:"E_ARG"})
  const profile='pub chart a(x:f64,y:f64){missing gap;line(x,y);}'
  for(const y of [1,null,2]){
    const chart=runtime.bind(profile,"a",[[0,0],[1,y],[2,2]])
    const scene=runtime.layout(chart,400,260)
    assert.equal(scene.hits.length,y===null?2:3)
    if(y!==null)assert.equal(scene.hits[1].value[1],y)
  }
  console.log("Wasm query isolation, invalidation, layout and 1,024 independent geometry references passed")
} finally {runtime.destroy()}
