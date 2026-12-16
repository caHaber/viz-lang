// Queue-complete linked histogram parity for the compiler's browser output.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const textureTarget=process.argv.includes("--texture-target")
const site=new URL("../../target/viz/",import.meta.url)
const chartSource=(bins,using="")=>`pub chart field(a: f64, b: f64, c: f64) {
        compute gpu;
        missing reject;
        link { projection z, y; histogram x, ${bins}; ${using} }
        performance { resident gpu; max_readback 0.bytes; max_allocations 4; complexity linear; }
        rows |> filter(a <= 1.0) |> scatter3d(a, b, c);
      }`
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:900,height:550}})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route("https://viz.test/**",route=>{
    const path=new URL(route.request().url()).pathname.slice(1)
    if(!path)return route.fulfill({contentType:"text/html",body:"<!doctype html><body></body>"})
    if(!["engine.js","view.js","interaction.js","dot-motion.js","palettes.js","viz.wasm"].includes(path))return route.abort()
    return route.fulfill({
      contentType:path.endsWith(".wasm")?"application/wasm":"text/javascript",
      body:readFileSync(new URL(path,site)),
    })
  })
  if(textureTarget)await page.addInitScript(()=>{
    // Some adapters can execute render passes but cannot present a swap chain
    // in headless Chrome. Use a real attachment to cover compute and draw.
    const getContext=HTMLCanvasElement.prototype.getContext
    HTMLCanvasElement.prototype.getContext=function(type,...args){
      if(type!=="webgpu")return getContext.call(this,type,...args)
      const canvas=this
      let device,format,texture,size
      return {
        configure(options){({device,format}=options)},
        getCurrentTexture(){
          const nextSize=[canvas.width,canvas.height]
          if(size!==nextSize.join()){
            texture?.destroy()
            size=nextSize.join()
            texture=device.createTexture({size:nextSize,format,usage:GPUTextureUsage.RENDER_ATTACHMENT})
          }
          return texture
        },
        unconfigure(){texture?.destroy()},
      }
    }
  })
  await page.goto("https://viz.test/")
  const custom=`
kernel next_bin(value:f64, bins:f64) -> f64 {
  fmin(floor(value * bins) + 1.0, bins - 1.0)
}
fn open_selection(x:f64,y:f64,z:f64,left:f64,bottom:f64,right:f64,top:f64,low:f64,high:f64) -> bool {
  x >= left && y >= bottom && x <= right && y <= top && z >= low && z < high
}
`+chartSource(4,"using next_bin, open_selection;")
  const compiled=await page.evaluate(async({source,custom})=>{
    const {createCompiler}=await import("/engine.js")
    const compiler=await createCompiler()
    try{
      const definitions=compiler.library().definitions
      const base=compiler.check(source)
      const edited=compiler.check(custom)
      const [body]=compiler.fields(custom,"next_bin")
      const proposal=compiler.preview(custom,"next_bin",[{
        id:body.id,hash:body.hash,value:"fmin(floor(value * bins) + 2.0, bins - 1.0)",
      }])
      const revised=compiler.check(proposal.source)
      let stale
      try{
        compiler.preview(proposal.source,"next_bin",[{id:body.id,hash:body.hash,value:body.value}])
      }catch(error){stale=error.code}
      const scalar=compiler.compile(proposal.source,"next_bin","wasm")
      const nextBin=new WebAssembly.Instance(scalar.module).exports.next_bin
      const fields=compiler.fields(custom,"field")
      const graph=compiler.graph(custom,"field")
      const revisedGraph=compiler.graph(proposal.source,"field")
      return {
        entries:definitions.filter(d=>d.module==="links").map(d=>d.name).sort(),
        defaultCalls:base.definitions.field.calls,
        editedCalls:edited.definitions.field.calls,
        changed:edited.definitions.field.id!==revised.definitions.field.id,
        bins:fields.find(field=>field.id==="links/bins")?.value,
        bin:fields.find(field=>field.id==="links/bin")?.value,
        stale,
        histogramChanged:graph.nodes["links/histogram"].hash!==revisedGraph.nodes["links/histogram"].hash,
        scalar:[nextBin(0,4),nextBin(.25,4),nextBin(1,4)],
        graph,
      }
    }finally{compiler.destroy()}
  },{source:chartSource(4),custom})
  assert.deepEqual(compiled.entries,["linked_bin","linked_decile_rank","linked_density_gain","linked_selected","linked_unit_disk_q10","linked_unit_fraction"])
  assert.deepEqual([...compiled.defaultCalls].sort(),["linked_bin","linked_selected"])
  assert.deepEqual([...compiled.editedCalls].sort(),["next_bin","open_selection"])
  assert.equal(compiled.changed,true)
  assert.equal(compiled.bins,4)
  assert.equal(compiled.bin,"next_bin")
  assert.equal(compiled.stale,"E_EDIT")
  assert.equal(compiled.histogramChanged,true)
  assert.deepEqual(compiled.scalar,[2,3,3])
  assert.equal(compiled.graph.nodes["links/histogram"].metadata.bins,4)
  console.log("Browser Wasm catalogue, linked dependencies, field descriptors and edited bin semantics passed")
  if(!process.argv.includes("--compiler-only")){
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter,"Linked parity requires a browser WebGPU adapter")
    console.log("Linked parity adapter",adapter)
    assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1",
      "Linked hardware parity requires a hardware adapter. Set VIZ_ALLOW_SOFTWARE_GPU=1 to run software parity.")

    // Fixture coordinates are exact binary fractions in a known [0,1] domain.
    // Repeat them across workgroups, and filter out a sentinel that would change
    // the domain if a masked position were accidentally included.
    const fixture=[
      {point:[0,0,0],count:17}, {point:[.25,.25,.75],count:21},
      {point:[.5,.5,.5],count:88}, {point:[.5,.75,.25],count:44},
      {point:[.75,0,.5],count:37}, {point:[1,1,1],count:50},
    ]
    const states=[
      {brush:[0,0,1,1],slice:[0,1]},
      {brush:[.25,.25,.75,.75],slice:[.5,.5]},
      {brush:[1,1,1,1],slice:[1,1]},
      {brush:[0,0,0,0],slice:[0,0]},
      {brush:[.25,.25,.75,.75],slice:[.625,.625]},
      {brush:[0,0,1,1],slice:[0,1]},
    ]

    for(const {bins,source,edited} of [
      {bins:4,source:chartSource(4)},
      {bins:128,source:chartSource(128)},
      {bins:4,source:custom,edited:true},
    ]){
      const observed=await page.evaluate(async({fixture,states,source,interact})=>{
        const {createRuntime}=await import("/engine.js")
        const {createView}=await import("/view.js")
        const runtime=await createRuntime()
        const node=document.createElement("div")
        node.style.cssText="width:900px;height:550px;position:relative"
        document.body.append(node)
        const errors=[]
        const view=await createView(node,runtime,{
          renderer:"webgpu",labels:false,onError:error=>errors.push(error.message),
        })
        const values=fixture.flatMap(({point,count})=>Array.from({length:count},()=>point).flat())
        values.push(4,4,4)
        const table=runtime.table(["a","b","c"],new Float32Array(values))
        const entries=[]
        const originalMap=GPUBuffer.prototype.mapAsync
        const originalWrite=GPUQueue.prototype.writeBuffer
        const recorded=[]
        GPUQueue.prototype.writeBuffer=function(buffer,offset,source,start,size){
          if(buffer.label==="Linked view")recorded.push({offset,size:size??source.byteLength})
          return originalWrite.apply(this,arguments)
        }
        let maps=0
        GPUBuffer.prototype.mapAsync=function(...args){
          maps++
          return originalMap.apply(this,args)
        }
        try{
          const chart=await runtime.prepareTable(source,"field",table)
          if(view.renderer!=="WebGPU"||!chart.resident)throw Error(JSON.stringify(chart.execution))
          const live=chart.resident
          live.device.addEventListener("uncapturederror",event=>errors.push(event.error.message))
          view.update(chart)
          await view.ready()
          const initial={maps,transfers:{...live.transfers},settings:{...live.interaction},marks:live.linkedMarks,recipe:live.linkedHistogram,shader:live.shader}
          view.redraw()
          const unchanged=live.interaction.last_uniform_upload_bytes
          view.rotate(.04,.05)
          view.redraw()
          const camera=live.interaction.last_uniform_upload_bytes
          const reductions=live.reductions
          view.redraw()
          const stable=live.interaction.last_uniform_upload_bytes
          initial.telemetry={unchanged,camera,stable,reductions}
          for(const {brush,slice} of states){
            view.brush(brush)
            view.slice(slice)
            await view.ready()
            const reductions=live.reductions
            view.rotate(.1,.1)
            view.redraw()
            await view.ready()
            const before={maps,transfers:{...live.transfers},reductions:live.reductions}
            const summary=await view.selection()
            // Test-only explicit inspection of both complete bin arrays.
            const staging=live.device.createBuffer({
              size:live.bins.size,usage:GPUBufferUsage.MAP_READ|GPUBufferUsage.COPY_DST,
            })
            let words
            try{
              const cmd=live.device.createCommandEncoder()
              cmd.copyBufferToBuffer(live.bins,0,staging,0,staging.size)
              live.device.queue.submit([cmd.finish()])
              await staging.mapAsync(GPUMapMode.READ)
              words=Array.from(new Uint32Array(staging.getMappedRange()))
            }finally{staging.destroy()}
            entries.push({reductions,before,summary,words,inspection:live.transfers.inspection})
          }
          let interaction
          if(interact){
            const overlay=node.querySelector("canvas[role=img]")
            const status=node.querySelector("[role=status]")
            const key=(key,shiftKey=false)=>overlay.dispatchEvent(new KeyboardEvent("keydown",{key,shiftKey,cancelable:true}))
            const pointer=(type,pointerId,x,y)=>overlay.dispatchEvent(new PointerEvent(type,{
              pointerId,pointerType:"touch",clientX:x,clientY:y,
            }))
            overlay.setPointerCapture=()=>{}
            const snapshot=()=>({focus:view.focus,status:status.textContent})
            const initialMaps=maps
            key("p")
            key("ArrowRight")
            key("ArrowUp")
            const moved=snapshot()
            key("ArrowRight",true)
            key("ArrowUp",true)
            const resized=snapshot()
            key("s")
            key("ArrowLeft")
            key("ArrowUp",true)
            const sliced=snapshot()
            key("ArrowDown",true)
            const resizedSlice=snapshot()
            key("Escape")
            const cleared=snapshot()
            const [x,y,w,h]=view.scene.panels.projection
            const rect=overlay.getBoundingClientRect()
            const a=rect.x+x+w*.25,b=rect.y+y+h*.25
            pointer("pointerdown",1,a,b)
            const started=snapshot()
            pointer("pointerdown",2,a+w*.25,b+h*.25)
            pointer("pointermove",2,a+w*.25,b+h*.25)
            pointer("pointerup",2,a+w*.25,b+h*.25)
            const isolated=snapshot()
            pointer("pointermove",1,a+w*.5,b+h*.5)
            pointer("pointerup",1,a+w*.5,b+h*.5)
            const dragged=snapshot()
            key("o")
            const yaw=view.view.yaw
            key("ArrowRight")
            const rotated=view.view.yaw>yaw
            await new Promise(requestAnimationFrame)
            await view.ready()
            const automaticMaps=maps-initialMaps
            const pending=view.selection()
            view.brush([0,0,1,1])
            const stale=await pending
            key("Home")
            const reset=snapshot()
            interaction={label:overlay.getAttribute("aria-label"),moved,resized,sliced,resizedSlice,cleared,
              started,isolated,dragged,rotated,automaticMaps,stale,reset}
          }
          // The optional prefix is an independent resident reduction. These
          // inspections come after the ordinary zero-map histogram checks.
          view.brush(states[1].brush)
          view.slice(states[1].slice)
          const raw=await view.inspectDistribution()
          const before={maps,reductions:live.reductions,bytes:live.transfers.inspection}
          view.setDistribution("cumulative")
          view.redraw()
          view.rotate(.04,-.05)
          view.redraw()
          await view.ready()
          const changed={maps,reductions:live.reductions,stats:{...live.interaction}}
          const prefix=await view.inspectDistribution()
          view.setDistribution("histogram")
          const original=await view.inspectDistribution()
          view.setDistribution("cumulative")
          const toggles=live.interaction.cumulative_dispatches
          const pending=view.inspectDistribution()
          view.brush([.314,.317,.32,.321])
          const stale=await pending
          const empty=await view.inspectDistribution()
          const counted={raw,before,changed,prefix,original,toggles,stale,empty,inspection:live.transfers.inspection}
          const settings={...live.interaction}
          const markers={recipe:live.distribution.equalTailRecipe}
          try{await view.inspectEqualTail()}catch(error){markers.hidden=error.message}
          if(!markers.recipe){
            try{view.setEqualTail(true)}catch(error){markers.unsupported=error.message}
          }else{
            const zero={maps,bytes:live.transfers.inspection,reductions:live.reductions}
            view.setEqualTail(true)
            view.setDistribution("histogram")
            view.rotate(.04,-.03)
            view.redraw()
            view.setEqualTail(false)
            view.setDistribution("cumulative")
            view.setEqualTail(true)
            await view.ready()
            markers.disabledMaps=maps-zero.maps
            markers.reductions=live.reductions-zero.reductions
            markers.reuse={...live.interaction}
            markers.empty=await view.inspectEqualTail()
            const older=view.inspectEqualTail()
            view.brush(states[1].brush)
            markers.older=await older
            markers.narrow=await view.inspectEqualTail()
            view.setEqualTail(false)
            view.clearSelection()
            view.redraw()
            markers.beforeReturn=live.interaction.equal_tail_dispatches
            view.setEqualTail(true)
            markers.full=await view.inspectEqualTail()
            markers.final={...live.interaction}
            markers.maps=maps-zero.maps
            markers.bytes=live.transfers.inspection-zero.bytes
            markers.readback=live.transfers.readback
          }
          return {initial,entries,errors,interaction,recorded:recorded.slice(0,settings.uniform_writes),counted,settings,markers}
        }finally{
          GPUQueue.prototype.writeBuffer=originalWrite
          GPUBuffer.prototype.mapAsync=originalMap
          view.destroy()
          table.destroy()
          runtime.destroy()
          node.remove()
        }
      },{fixture,states,source,interact:bins===4&&!edited})

      assert.deepEqual(observed.errors,[])
      if(observed.interaction){
        const {label,moved,resized,sliced,resizedSlice,cleared,started,isolated,dragged,rotated,automaticMaps,stale,reset}=observed.interaction
        const span=([low,high])=>high-low
        const projectionWidths=({focus:{brush:[left,bottom,right,top]}})=>[right-left,top-bottom]
        assert.match(label,/P for projection brush, S for histogram slice, O to orbit/)
        assert.ok(projectionWidths(moved).every(width=>Math.abs(width-.25)<1e-9))
        assert.ok(projectionWidths(resized).every(width=>width>.25))
        assert.match(resized.status,/Projection brush: horizontal .*vertical/)
        assert.ok(span(resizedSlice.focus.slice)<span(sliced.focus.slice))
        assert.match(resizedSlice.status,/Histogram slice:/)
        assert.deepEqual(cleared,{focus:{brush:[0,0,1,1],slice:[0,1]},status:"Selection cleared."})
        assert.deepEqual(isolated,started,"the second pointer must not replace or end the first")
        assert.ok(projectionWidths(dragged).every(width=>Math.abs(width-.5)<.001))
        assert.equal(rotated,true)
        assert.equal(automaticMaps,0)
        assert.equal(stale,null,"a count for an older brush must not be published")
        assert.deepEqual(reset,{focus:{brush:[0,0,1,1],slice:[0,1]},status:"Orbit reset. Selection cleared."})
      }
      const {markers}=observed
      assert.equal(observed.initial.settings.equal_tail_bytes,0)
      assert.equal(observed.initial.settings.equal_tail_dispatches,0)
      assert.match(markers.hidden,/Show equal-tail/)
      if(edited){
        assert.ok(!markers.recipe)
        assert.match(markers.unsupported,/No checked equal-tail plan/)
      }else{
        assert.equal(markers.recipe.abi,"viz-lang:linked-equal-tail@1")
        for(const id of [markers.recipe.binDefinitionId,markers.recipe.rankDefinitionId])assert.match(id,/^[0-9a-f]{64}$/)
        assert.equal(markers.disabledMaps,0)
        assert.equal(markers.reductions,0)
        assert.equal(markers.reuse.equal_tail_dispatches,1)
        assert.equal(markers.reuse.equal_tail_bytes,32)
        const ranks=points=>{
          const a=points.flatMap(({point,count})=>Array(count).fill(Math.min(bins-1,Math.floor(point[0]*bins)))).sort((x,y)=>x-y)
          const bin=q=>a[Math.ceil(a.length*q/10)-1]??null
          return {count:a.length,p10:bin(1),p50:bin(5),p90:bin(9)}
        }
        const all=ranks(fixture)
        assert.deepEqual(markers.empty,{all,selected:ranks([])})
        assert.equal(markers.older,null)
        assert.deepEqual(markers.narrow,{all,selected:ranks(fixture.filter(({point})=>point[0]===.5))})
        assert.equal(markers.beforeReturn,2)
        assert.deepEqual(markers.full,{all,selected:all})
        assert.equal(markers.final.equal_tail_dispatches,3)
        assert.equal(markers.maps,4)
        assert.equal(markers.bytes,4*32)
        assert.equal(markers.readback,0)
      }
      const {raw,before,changed,prefix,original,toggles,stale,empty,inspection}=observed.counted
      const histogram=observed.initial.recipe
      assert.equal(histogram.abi,"viz-lang:linked-histogram@2")
      assert.equal(histogram.shaderHash,createHash("sha256").update(JSON.stringify(observed.initial.shader)).digest("hex"))
      assert.deepEqual(histogram.brushClear,[{offset:4,bytes:4},{offset:16+4*bins,bytes:4*bins}])
      const draws=observed.settings
      assert.equal(draws.full_histogram_dispatches,1)
      assert.equal(draws.brush_dispatches,draws.histogram_dispatches-1)
      assert.ok(draws.brush_dispatches>4)
      assert.equal(draws.histogram_clear_bytes,16+8*bins+draws.brush_dispatches*(4+4*bins))
      assert.equal(observed.initial.settings.cumulative_bytes,0)
      assert.equal(observed.initial.settings.cumulative_dispatches,0)
      assert.equal(changed.maps,before.maps)
      assert.equal(changed.reductions,before.reductions)
      assert.equal(changed.stats.cumulative_dispatches,1)
      assert.equal(changed.stats.cumulative_bytes,(4+2*bins)*4)
      assert.equal(prefix.mode,"cumulative")
      assert.equal(prefix.denominator,257)
      assert.equal(prefix.all.at(-1),257)
      assert.equal(prefix.brushed.at(-1),raw.selected)
      assert.deepEqual(raw,original)
      const running=values=>values.map((_,i)=>values.slice(0,i+1).reduce((sum,n)=>sum+n,0))
      assert.deepEqual(prefix.all,running(raw.all))
      assert.deepEqual(prefix.brushed,running(raw.brushed))
      assert.equal(toggles,1)
      assert.equal(stale,null)
      assert.deepEqual(empty.brushed,Array(bins).fill(0))
      assert.equal(observed.settings.cumulative_dispatches,2)
      assert.equal(inspection-before.bytes,raw.bytes*4)
      assert.equal(observed.initial.marks.style,"cross")
      assert.equal(observed.initial.marks.vertexEntry,"sparse_particles")
      assert.equal(observed.initial.marks.topology,"triangle-list")
      assert.equal(observed.initial.settings.uniform_upload_bytes,256)
      assert.deepEqual(observed.initial.telemetry,{unchanged:0,camera:16,stable:0,reductions:1})
      assert.equal(observed.settings.uniform_writes,observed.recorded.length)
      assert.equal(observed.settings.uniform_upload_bytes,observed.recorded.reduce((sum,write)=>sum+write.size,0))
      assert.deepEqual(observed.recorded[0],{offset:0,size:256})
      for(const {offset,size} of observed.recorded.slice(1)){
        assert.ok(size<=24&&((offset>=8&&offset+size<=32)||(offset>=176&&offset+size<=200)),JSON.stringify({offset,size}))
      }
      assert.equal(observed.initial.maps,0)
      assert.equal(observed.initial.transfers.upload,258*3*4)
      assert.equal(observed.initial.transfers.inspection,0)
      assert.equal(observed.initial.transfers.readback,0)
      assert.equal(observed.initial.transfers.metadata,0)
      for(const [i,{brush,slice}] of states.entries()){
        const all=Array(bins).fill(0), selected=Array(bins).fill(0)
        for(const {point:[x,y,z],count} of fixture){
          const bin=Math.min(bins-1,Math.floor(x*bins)+(edited?1:0))
          all[bin]+=count
          if(z>=brush[0]&&y>=brush[1]&&z<=brush[2]&&y<=brush[3]&&x>=slice[0]&&(edited?x<slice[1]:x<=slice[1])){
            selected[bin]+=count
          }
        }
        const expected={total:257,selected:selected.reduce((sum,count)=>sum+count,0),largest:Math.max(...all)}
        const {reductions,before,summary,words,inspection}=observed.entries[i]
        assert.deepEqual(summary,expected,`${bins} bins, brush state ${i}`)
        assert.deepEqual(words,[expected.total,expected.selected,expected.largest,0,...all,...selected])
        assert.equal(before.reductions,reductions,"unchanged redraw must reuse counters")
        assert.equal(before.maps,2*i,"only the prior explicit inspections may map a buffer")
        assert.equal(before.transfers.inspection,12*i)
        assert.equal(inspection,12*(i+1))
        assert.equal(before.transfers.readback,0)
        assert.equal(before.transfers.metadata,0)
        assert.equal(before.transfers.upload,observed.initial.transfers.upload)
      }
    }
    // The same checked shader must select the correct entry point and
    // instance count in both directions across the sparse cutoff.
    const switches=await page.evaluate(async source=>{
      const {createRuntime}=await import("/engine.js")
      const {createView}=await import("/view.js")
      const runtime=await createRuntime()
      const el=document.createElement("div")
      document.body.append(el)
      el.style.cssText="position:relative;width:640px;height:400px"
      const view=await createView(el,runtime,{renderer:"webgpu",labels:false})
      const calls=[],results=[]
      const original=GPURenderPassEncoder.prototype.draw
      GPURenderPassEncoder.prototype.draw=function(count,instances,...args){
        if(count!==24)calls.push([count,instances])
        return original.apply(this,arguments)
      }
      try{
        for(const n of [8192,8193,8192]){
          const data=new Float32Array(3*n)
          for(let i=0;i<n;i++)data.set([i/n,(i%230)/230,(i%97)/97],i*3)
          const table=runtime.table(["a","b","c"],data)
          const model=await runtime.prepareTable(source,"field",table)
          table.destroy()
          view.update(model)
          await view.ready()
          const selection=await view.selection()
          results.push([model.resident.linkedMarks.style,calls.at(-1),selection.total,model.resident.transfers.readback])
        }
        return results
      }finally{
        GPURenderPassEncoder.prototype.draw=original
        view.destroy()
        runtime.destroy()
        el.remove()
      }
    },chartSource(4))
    assert.deepEqual(switches,[["cross",[6,16384],8192,0],["point",[8193,2],8193,0],["cross",[6,16384],8192,0]])
    console.log(`Linked histogram and brush parity passed on a ${adapter.software?"software":"hardware"} WebGPU adapter with ${textureTarget?"a standalone render attachment":"canvas presentation"}`)
  }
  assert.deepEqual(errors,[])
}finally{await browser.close()}
