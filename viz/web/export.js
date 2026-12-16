// The native exporter embeds the runtime and an immutable checked input.
const $out=id=>document.getElementById(id)
const colors=applyPalette("coast")
const decode64=decodeBase64Bytes
const packet=JSON.parse(new TextDecoder().decode(decode64("/*PAYLOAD*/")))
const {source,name,rows,categories,kernel,receipt}=packet
const arrow=packet.ipc&&decode64(packet.ipc)
let disconnected=false
const showError=e=>{
  if(e.code==="E_WEBGPU"){
    disconnected=true
    $out("save").disabled=true
    $out("camera").hidden=true
    $out("compare").hidden=true
    $out("feedback").textContent=""
    delete $out("renderer").dataset.renderer
    $out("renderer").textContent="WebGPU unavailable"
  }
  $out("plot-error").textContent=[e.code,e.message].filter(Boolean).join(" · ")
}
async function showExport(){
  const bytes=decode64("/*WASM*/")
  const runtime=await createRuntime(bytes,{receipts:receipt?[receipt]:[],
    modules:packet.gpu_module?[{id:packet.abi.kernel,bytes:decode64(packet.gpu_module)}]:[]})
  let chart
  $out("source").textContent=source
  $out("checks").textContent=JSON.stringify({receipt,abi:packet.abi,build:packet.build},null,2)
  if(kernel){$out("wgsl").hidden=false;$out("shader").textContent=kernel}
  const view=await createView($out("stage"),runtime,{colors,onError:showError})
  const bind=(rt,options={})=>arrow?rt.prepareArrow(source,name,arrow,categories,options):rt.prepare(source,name,rows,categories,options)
  chart=await bind(runtime,{resident:true})
  if(chart.execution.id!==packet.id)throw new Error("The bundled chart does not match its build")
  view.update(chart)
  await view.ready()
  if(disconnected)return
  const execution=chart.execution
  document.title=(chart.title||name)+" · viz-lang"
  $out("title").textContent=chart.title||name
  $out("renderer").textContent=view.renderer+" rendering"
  $out("renderer").dataset.renderer=view.renderer
  $out("kind").textContent=[chart.kind,execution.rows.toLocaleString("en-US")+" input rows",
    execution.groups.length?execution.groups.length+" groups":"",
    execution.dropped?execution.dropped+" dropped":""].filter(Boolean).join("  ·  ")
  for(const s of chart.series){
    const label=document.createElement("span")
    const dot=document.createElement("i")
    dot.style.background=colors[s.color]
    label.append(dot,s.name)
    $out("legend").append(label)
  }
  $out("feedback").textContent=chart.interaction?.select?
    "Tap a mark or use the arrow keys and Enter to pin it. Escape clears the pin.":
    view.scene.spatial?"Drag to rotate. Use Shift + arrows to inspect points.":"Hover, tap or use arrow keys to inspect points."
  $out("camera").hidden=!view.scene.spatial
  $out("home").onclick=view.reset
  $out("minus").onclick=()=>view.zoom(.86)
  $out("plus").onclick=()=>view.zoom(1.16)
  $out("save").disabled=false
  $out("save").onclick=async()=>{
    try{
      const a=document.createElement("a")
      a.href=URL.createObjectURL(await view.png())
      a.download=name+".png"
      a.click()
      setTimeout(()=>URL.revokeObjectURL(a.href),5000)
    }catch(e){showError(e)}
  }
  const gpu=execution.target==="WebGPU compute"
  $out("summary").textContent=gpu?
    (execution.approximate?"WebGPU · approximate f32":"WebGPU · guarded i32"):"Wasm · reference arithmetic"
  const note=[]
  if(execution.resident)note.push("GPU layout used zero coordinate readback. Axis labels requested "+execution.transfers.metadata+" bytes.")
  if(packet.build.revision)note.push("Checked database revision "+packet.build.revision+".")
  if(execution.proved.length){
    note.push("Z3 proved the viz-lang contract for "+execution.proved.join(", ")+". The GPU checks integer ranges at runtime.")
  }
  if(execution.approximate)note.push("The shader rounds coordinates to single precision. Compare with the original f64 calculation below.")
  if(execution.reason)note.push(execution.reason.replace(/[.]$/,"")+".")
  if(!note.length)note.push("The compiler checked the column types and expressions before the chart ran.")
  $out("evidence").textContent=note.join(" ")
  $out("compare").hidden=!gpu
  $out("compare").onclick=async()=>{
    $out("compare").disabled=true
    let cpu
    try{
      cpu=await createRuntime(bytes,{compute:"wasm"})
      const reference=await bind(cpu)
      // Full readback is an explicit review request, never part of drawing.
      const observed=chart.resident?await bind(runtime):chart
      if(observed.execution.target!=="WebGPU compute")throw new Error("GPU comparison unavailable")
      const audit=observed.execution.transfers.readback
      let max=0,mismatches=0,points=0
      observed.series.forEach((s,i)=>s.points.forEach((point,j)=>{
        const expected=reference.series[i].points[j]
        if((point===null)!==(expected===null)){mismatches++;return}
        if(point){
          points++
          for(let k=0;k<3;k++)max=Math.max(max,Math.abs(point[k]-expected[k]))
        }
      }))
      $out("comparison").textContent=mismatches?mismatches+" inconsistent gaps or filters":
        !max?"All "+points+" plotted points and all omissions match Wasm exactly.":
        points+" points · Largest absolute coordinate difference "+max.toExponential(4)
      if(chart.resident)$out("comparison").textContent+=" Comparison read "+audit.toLocaleString("en-US")+" bytes."
    }catch(e){showError(e)}finally{cpu?.destroy();$out("compare").disabled=false}
  }
  $out("checks").textContent=JSON.stringify({execution,receipt,abi:packet.abi,build:packet.build},null,2)
}
showExport().catch(showError)
