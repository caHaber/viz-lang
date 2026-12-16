// The two workflow diagrams describe the implementation. The other two
// datasets come directly from this compiler build and its checked ridge fixture.
export function architectureStudies(library,bins){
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
    "Choose a node or arrow to inspect a compilation path. The arrows show dependencies. Timing is measured separately.",
    [".viz source","Checked graph","Rust","Wasm","WGSL","Native CPU","Browser CPU","WebGPU"],
    [
      "A chart names typed columns, its missing-data policy and the expressions for each mark. Agents can ask the compiler which fields they may edit.",
      "The checker resolves names, types and dependencies. Its graph records semantic identities and the operations that each change would affect.",
      "Generate Rust for a checked function or chart projection. Keep existing Cargo libraries and introduce checked definitions one at a time.",
      "The compiler runs inside a browser. Scalar modules and the reference layout can run locally, even without a WebGPU adapter.",
      "Eligible projections and kernels lower to validated shaders. A device plan records precision, limits and the inputs that must move.",
      "Rust callers can evaluate the generated functions and request a reference layout. The native CLI can also run checked device plans through wgpu.",
      "Studio checks local edits and prepares reference geometry in Wasm. The host presents the scene and routes keyboard, touch and pointer events.",
      "Native wgpu and browser WebGPU can keep projections and counters resident. Brushing reuses those buffers. Inspection and export account for reads separately."
    ],[[0,1],[1,2],[1,3],[1,4],[2,5],[3,6],[4,7]],1)
  const review=workflow("architecture-review","From draft to revision",
    "A conceptual review of one checked project. Both routes use the same store. A failed review leaves the published revision unchanged.",
    ["Snapshot","Private draft","Edit logic","Edit rules","Review","Revise","Publish"],
    [
      "An initialized SQLite project records checked definitions, their callers and a revision. A portable Studio snapshot pins selected inputs and rules.",
      "An agent reads field descriptors and prepares a hash-guarded proposal. Studio keeps the working copy private until its owner exports the patch.",
      "An implementation proposal changes how a chart computes a result. Its existing contracts, fixtures and device budgets still apply.",
      "A requirement proposal states a reason and is reviewed separately. Numeric fixture edits bind the exact chart, dataset, rule and current assertion values.",
      "Preview checks affected definitions and fixtures. The report distinguishes solver proofs, runtime checks and observations on supplied inputs.",
      "A conflict or failed assertion leaves the project intact. Inspect the differences, revise the draft, then submit it for a fresh review.",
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
  return [compiler,review,population,dependencies]
}
