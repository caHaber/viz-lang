import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"

// Workflow diagrams describe the installed paths and optional native generators. The other datasets
// come directly from this compiler build and its checked ridge fixture.
export function architectureStudies(library,bins,query,ridgeSource,numericSource){
  const {definitions}=library
  const stock=(name)=>{
    const d=definitions.find(d=>d.module==="charts"&&d.name===name)
    if(!d)throw Error("Missing diagram definition "+name)
    return {name,source:d.linked_source,definition:d.id,kind:d.mark}
  }
  const workflow=(id,title,context,labels,notes,edges,start)=>({
    ...stock("flow_map"),id,title,context,notes,start,
    data:{categories:labels,rows:edges.map(([from,to])=>[from,to,1])}
  })
  const compiler=workflow("architecture","From source to a frame",
    "Rust bootstraps viz. Three checked .viz functions select a GPU route, carry known zero and unit operands through arithmetic and decide which numeric results need a finite check. Select a branch to follow a program to the CPU or GPU.",
    [".viz source","Checked graph","Evaluate","Wasm","WGSL","Optional Rust","CPU layout","Portable CPU","WebGPU","Cargo","Native","JIT or ELF"],
    [
      "A chart names typed columns, its missing-data policy and expressions for each mark. Agents can ask which fields they may edit.",
      "The checker resolves names, types, contracts and dependencies. With viz session, an agent can retain a checked program, try an edit and reuse unchanged compiled functions.",
      "The installed viz executable interprets supported functions with viz run and computes reference chart geometry with viz plot.",
      "viz wasm emits a portable scalar WebAssembly module directly. A WebGPU launch module has a different ABI and needs a GPU host.",
      "The checked gpu_lowering function selects a candidate stage and precision. Further checks can reject the candidate. viz wgsl emits WGSL and validates it with Naga.",
      "Choose viz emit to generate Rust for an existing project. Agents working with a standalone .viz program can skip this branch.",
      "The runtime can inspect geometry without drawing. Live charts require WebGPU and show a warning if it is unavailable.",
      "A Wasm host runs the scalar module. The optional session disk cache reuses these modules by content across processes. Studio carries its own compiler and layout runtime.",
      "Native wgpu and browser WebGPU can keep projections and counters resident. Brushing reuses buffers. Inspection and export account for reads separately.",
      "Rust callers can opt into Cargo builds and Rust crate interop. Building the bootstrap compiler is work for the distributor.",
      "An optional build of viz includes Cranelift or LLVM. It uses the same ordered numeric plan as the scalar Wasm compiler for supported f64 expressions. Inspect the plan with viz ir.",
      "viz jit runs a supported function in memory. viz object writes a relocatable Linux object for ARM64 or x86-64. Open CPU targets to compare the generators."
    ],[[0,1],[1,2],[1,3],[1,4],[1,5],[1,10],[2,6],[3,7],[4,8],[5,9],[10,11]],1)
  const targets=workflow("architecture-targets","Direct native compilation",
    "An experimental build of viz can include either generator or both. Use viz jit for in-process execution and viz object for Linux object files. The table records the earlier ARM64 comparison on the four fixed kernels.",
    ["Typed IR","Cranelift","LLVM","JIT","ELF object","Host CPU","ARM64","x86-64"],
    [
      "A checked numeric plan preserves operand order, types, guards and the first error. The experiment feeds this plan to both generators. Charts have a separate layout and buffer plan.",
      "Cranelift uses its speed setting. The first measurement includes code generation, finalization and entry lookup. Recompilation builds new code inside the same process.",
      "LLVM validates and optimizes the module at O2. LLJIT links its object in memory. A separate measurement covers emitting a relocatable object.",
      "viz jit calls the machine code in this process. Keep viz session open to reuse compatible compiled functions. The argument values may change between calls.",
      "viz object emits a relocatable file with a checked f64 entry point. A separate linker is needed to build a standalone native application from the object.",
      "The in-process JIT uses the machine running viz. Contract and finite-number checks run in the generated function. The optional LLVM backend also needs its shared library.",
      "A Raspberry Pi 5 ran the ARM64 code. Both generators matched the frozen results and error statuses for the four numeric kernels, including signed zero and rejected inputs.",
      "Both generators emit x86-64 objects. A separate Linux test executes the results under emulation to compare values and guard failures. Speed measurements need physical x86-64 hardware."
    ],[[0,1],[0,2],[1,3],[2,3],[1,4],[2,4],[3,5],[4,6],[4,7]],1)
  const measurement=JSON.parse(readFileSync("docs/research/cpu-arm64.json","utf8"))
  if(measurement.schema!=="viz-lang:cpu-summary@1"||measurement.target!=="aarch64-unknown-linux-gnu"||
     measurement.hashes.source!==createHash("sha256").update(numericSource).digest("hex"))
    throw Error("The ARM64 results must name the exact measured numeric source")
  targets.measurement=measurement
  targets.kernels=Object.fromEntries(Object.keys(measurement.kernels).map(name=>
    [name,query.ir(numericSource,name).source.trim()]))
  const review=workflow("architecture-review","From draft to revision",
    "A conceptual review of one checked project. Both routes use the same store. A failed review leaves the published revision unchanged.",
    ["Snapshot","Private draft","Edit logic","Edit rules","Review","Revise","Publish"],
    [
      "An initialized SQLite project records checked definitions, their callers and a revision. A portable Studio snapshot pins selected inputs and rules.",
      "An agent reads field descriptors and prepares a hash-guarded proposal. Studio keeps the working copy private until its owner exports the patch.",
      "An implementation proposal changes how a chart computes a result. Its existing contracts, fixtures and device budgets still apply.",
      "A requirement proposal states a reason and is reviewed separately. Numeric fixture edits bind the exact chart, dataset, rule and current assertion values.",
      "Preview checks affected definitions and fixtures. The report distinguishes solver proofs, runtime checks and observations on supplied inputs.",
      "A conflict or failed assertion leaves the project intact. Studio shows which fixed checks changed. Native review also explains checks that stay private to the project.",
      "Apply rechecks the current head and publishes the complete checked revision atomically. Independent changes can share a base when their assumptions still hold."
    ],[[0,1],[1,2],[1,3],[2,4],[3,4],[4,5],[4,6],[5,1]],4)
  const split=Math.floor(bins.length/2)
  const western=bins.reduce((sum,row)=>sum+row[3],0)
  const total=bins.reduce((sum,row)=>sum+row[2],0)
  const lower=bins.slice(0,split)
  const westLow=lower.reduce((sum,row)=>sum+row[3],0)
  const eastLow=lower.reduce((sum,row)=>sum+row[2]-row[3],0)
  const population={
    ...stock("row_flow"),id:"architecture-population",title:"Where the rows go",start:0,
    context:"Synthetic folded ridge · "+total.toLocaleString("en-US")+" Arrow rows. Ribbon width is proportional to the number of rows. The western half includes the centre column.",
    data:{categories:["All rows","West","East","Lower bins","Upper bins"],rows:[
      [0,1,western],[0,2,total-western],[1,3,westLow],[1,4,western-westLow],[2,3,eastLow],[2,4,total-western-eastLow]
    ].filter(row=>row[2]>0)},
    notes:[
      "A 49 × 49 synthetic ridge is read from Arrow IPC. Each location contributes once to the left side and once to the final distribution.",
      "The checked rectangular brush selects the western half of the normalized projection, including x = 0.5.",
      "The complementary eastern half contains every point to the right of the centre column. It excludes the selected rows.",
      "The first "+split+" of "+bins.length+" equal-width elevation bins. Inputs on an interior boundary enter the bin on its right.",
      "The remaining elevation bins include the maximum. Compare the widths contributed by the two halves of the ridge."
    ]
  }
  const labels=[...new Set(definitions.map(d=>d.module))].sort()
  const moduleId=d=>labels.indexOf(d.module)
  const byName=new Map(definitions.map(d=>[d.name,d]))
  const calls=new Map()
  for(const d of definitions)for(const name of d.calls){
    const callee=byName.get(name)
    if(!callee)throw Error("Unresolved library call "+name)
    const key=moduleId(d)*labels.length+moduleId(callee)
    if(!calls.has(key))calls.set(key,[])
    calls.get(key).push(d.name+" → "+name)
  }
  const keys=[...calls.keys()].sort((a,b)=>a-b)
  const dependencies={
    ...stock("dependency_matrix"),id:"architecture-dependencies",title:"Which modules depend on each other?",start:0,
    context:"Built from "+definitions.length+" checked standard definitions. Rows are callers. Each cell counts distinct direct caller–callee pairs, including calls within a module.",
    data:{categories:labels,rows:keys.map(k=>[Math.floor(k/labels.length),k%labels.length,calls.get(k).length])},
    details:keys.map(k=>calls.get(k).sort()),
    notes:labels.map(label=>definitions.filter(d=>d.module===label).length+" checked definitions in std::"+label+". Select a filled cell to inspect the exact calls.")
  }
  const name="streamed_ridge",focus="links/histogram"
  const {source,id}=query.closure(ridgeSource,name)
  const data=query.graphFlow(source,name,focus)
  const trace={
    ...stock("flow_map"),id:"architecture-trace",title:"Inside a checked chart",
    context:"Each arrow points from a direct dependency to the operation that uses it. Select a node to see its ID and trace a different part of the chart.",
    start:data.categories.indexOf(focus),data,trace:{source,name,focus,root:id}
  }
  const contrast=query.closure(numericSource,"contrast")
  const plan=query.ir(contrast.source,"contrast")
  const instructions={
    ...stock("flow_map"),id:"architecture-ir",title:"Inside a numeric kernel",
    context:"Each node is one ordered instruction. Arrows carry f64 values. Change an input or make the denominator zero to see which operations run and which are skipped.",
    start:plan.result,data:query.irFlow(contrast.source,"contrast"),
    numeric:{source:contrast.source,name:"contrast",root:contrast.id,args:[3,1,2]}
  }
  return [compiler,review,population,dependencies,trace,targets,instructions]
}
