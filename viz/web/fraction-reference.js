// Bounded CPU fixture for the bundled synthetic ridge only. Here the checked
// Arrow adapter supplies raw fields and the linked chart supplies the port ABI.
const ridge="streamed_ridge"
const input="fraction_input"
const rawChart=`chart ${input}(x:f64,y:f64,z:f64) { missing reject; scatter3d(x,y,z); }`
const brush=[0,0,.5,1,0,1]
const f32=Math.fround
const axes=["x","y","z"]
const units=["km","km","cm"]
const same=(a,b)=>JSON.stringify(a)===JSON.stringify(b)
const fail=reason=>{throw Error("Ridge fraction fixture: "+reason)}

export async function ridgeFractionFixture(runtime,source,arrow){
  if(!(ArrayBuffer.isView(arrow)||arrow instanceof ArrayBuffer)||!arrow.byteLength||arrow.byteLength>65536)
    fail("expected bounded Arrow IPC bytes")
  const {nodes}=runtime.compiler.graph(source,ridge)
  const kernel=nodes["backend/kernel"]?.metadata
  if(!same(nodes.schema?.metadata?.columns,axes.map(axis=>[axis,"F64"]))||
     nodes.missing?.metadata?.policy!=="reject"||
     kernel?.stage!=="project"||kernel.precision!=="f32"||kernel.columns!==3||kernel.marks!==1||
     nodes["marks/0/geometry"]?.metadata?.kind!=="scatter3d"||
     nodes["marks/0/x"]?.expression!=="x"||
     nodes["marks/0/y"]?.expression!=="y"||
     nodes["marks/0/z"]?.expression!=="z / 100.0"||
     !same(nodes["links/projection"]?.metadata,axes.slice(0,2))||
     nodes["links/histogram"]?.metadata?.channel!=="z")
    fail("expected the checked ridge projection and schema")

  const checked=await runtime.prepareArrow(rawChart,input,arrow)
  const {execution,series}=checked
  const {columns,metadata,rows}=execution.input
  if(execution.target!=="Wasm"||execution.transfers.upload!==0||execution.transfers.readback!==0||
     execution.input.format!=="Arrow IPC"||rows<1||rows>4096||
     execution.retained!==rows||execution.dropped!==0||series.length!==1||series[0].points.length!==rows||
     metadata?.frame!=="local-enu"||metadata?.source!=="viz-lang synthetic folded ridge"||
     columns.length!==3||columns.some(({name,type,metadata},i)=>
       name!==axes[i]||type!=="F32"||metadata?.unit!==units[i]))
    fail("expected the bounded typed synthetic ridge dataset")

  const plan=runtime.compiler.histogramChart(source,ridge,rows)
  const stock=runtime.compiler.check("use std::links::linked_bin;").definitions.linked_bin
  const selection=await runtime.std.wasm.compile("use std::links::linked_selected;","linked_selected")
  const {bins}=plan
  if(plan.producerKernel!==kernel.kernel_id||plan.producerRows!==rows||
     !same(plan.projectionAxes,axes.slice(0,2))||plan.axis!=="z"||
     bins!==nodes["links/histogram"].metadata.bins||
     plan.binDefinitionId!==stock.id||nodes["links/bin"]?.metadata?.id!==stock.id||
     nodes["links/selection"]?.metadata?.id!==selection.id||
     plan.automaticReadbackBytes!==0||plan.uploadBytes!==0)
    fail("expected the checked standard bin and selection port")

  const projected=series[0].points.map(point=>{
    if(!point||point.length!==3)fail("expected a projected row for every input")
    return [f32(point[0]),f32(point[1]),f32(f32(point[2])/100)]
  })
  const normalized=runtime.linkedNormalize(projected,nodes["links/normalization"].metadata.id)
  const result=Array.from({length:bins},(_,bin)=>[bin,bins,0,0])
  for(let offset=0;offset<normalized.length;offset+=3){
    const [x,y,z]=normalized.subarray(offset,offset+3)
    // The canonical bin kernel multiplies in Float32 on the device.
    // Round before floor so an interior Float32 boundary lands on its right.
    const bin=Math.min(Math.floor(f32(z*bins)),bins-1)
    result[bin][2]++
    if(selection.invoke(x,y,z,...brush))result[bin][3]++
  }
  return result
}
