// Focused browser integration using the staged checker with the host modules.
// Run with VIZ_SURFACE_WASM pointing to a paired volume-surface Wasm image.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const wasm=resolve(process.env.VIZ_SURFACE_WASM??fileURLToPath(new URL("target/viz/viz.wasm",root)))
const modules=["engine.js","volume-render.js","volume-data.js","volume-column.js","stream.js"]
const origin="http://127.0.0.1"
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:840,height:600},deviceScaleFactor:1})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route(origin+"/*",route=>{
    const filename=new URL(route.request().url()).pathname.slice(1)
    if(filename==="")return route.fulfill({contentType:"text/html",
      body:'<canvas width="1" height="1" style="width:350px;height:245px"></canvas>'})
    if(filename==="viz.wasm")return route.fulfill({path:wasm,contentType:"application/wasm"})
    if(modules.includes(filename))return route.fulfill({path:fileURLToPath(new URL("viz/web/"+filename,root)),
      contentType:"text/javascript"})
    return route.abort()
  })
  await page.goto(origin)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter,"WebGPU is required for this renderer test")
  if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")

  await page.evaluate(async()=>{
    const {createRuntime}=await import("/engine.js")
    const {createVolumeGpu}=await import("/volume-render.js")
    const wasm=await (await fetch("/viz.wasm")).arrayBuffer()
    const rt=await createRuntime(wasm)
    const device=await rt.device()
    const shader=rt.volumeShader("surface")
    if(!shader.wgsl.includes("extract_surface"))throw Error("Use a staged checker with surface nets.")
    const counts={bufferCreates:[],textureCreates:[],shaderReads:[],writes:[],clears:[],
      indirect:0,dispatch:0,maps:[],copies:[],scopes:0}
    function trace(proto,name,inspect){
      const original=proto[name]
      proto[name]=function(...args){inspect(this,args);return original.apply(this,args)}
    }
    trace(GPUDevice.prototype,"createBuffer",(_,args)=>counts.bufferCreates.push(args[0].label??""))
    trace(GPUDevice.prototype,"createTexture",(_,args)=>counts.textureCreates.push(args[0].label??""))
    trace(GPUDevice.prototype,"pushErrorScope",()=>counts.scopes++)
    trace(GPUDevice.prototype,"popErrorScope",()=>counts.scopes--)
    trace(GPUQueue.prototype,"writeBuffer",(_,args)=>counts.writes.push(args[2].byteLength))
    trace(GPUCommandEncoder.prototype,"clearBuffer",(_,args)=>counts.clears.push(args[0].size))
    trace(GPURenderPassEncoder.prototype,"drawIndirect",()=>counts.indirect++)
    trace(GPUComputePassEncoder.prototype,"dispatchWorkgroups",()=>counts.dispatch++)
    trace(GPUBuffer.prototype,"mapAsync",(buffer,args)=>counts.maps.push({label:buffer.label,mode:args[0]}))
    trace(GPUCommandEncoder.prototype,"copyBufferToBuffer",(_,args)=>counts.copies.push(args[4]))
    const dimensions=[7,5,4],spacing=[2,3,4],origin=[-3,-2,1]
    const metadata={format:"viz-volume@1",title:"Analytic plane",provenance:"Synthetic coordinate ramp",
      data_kind:"synthetic",frame:"local-cartesian-z-up",order:"x-fastest",sample_type:"float32-le",
      spatial_units:"m",value_units:"K",dimensions,spacing,origin,
      extent:dimensions.map((n,i)=>[origin[i],origin[i]+(n-1)*spacing[i]])}
    const recipes=[]
    async function grid(axis){
      const [nx,ny,nz]=dimensions
      const values=new Float32Array(nx*ny*nz)
      for(let z=0;z<nz;z++)for(let y=0;y<ny;y++)for(let x=0;x<nx;x++)
        values[x+nx*(y+ny*z)]=[x,y,z][axis]
      const recipe=await rt.volumeGrid(metadata,values)
      recipes.push(recipe)
      return recipe
    }
    const failures=[]
    const canvas=document.querySelector("canvas")
    const renderer=await createVolumeGpu(canvas,{device:()=>rt.device(),admitVolumeTexture:rt.admitVolumeTexture,volumeShader(style){
      counts.shaderReads.push(style??"ray_march")
      return rt.volumeShader(style)
    }},error=>failures.push(error))
    const view={yaw:.55,pitch:.3,zoom:1.8,opacity:.8,threshold:.5,clip:null}
    const a=await grid(0)
    const b=await grid(1)
    await renderer.upload(a,a.takeValues(),()=>true)
    window.test={rt,device,renderer,counts,failures,canvas,view,a,b,grid,recipes}
  })
  const result=await page.evaluate(async()=>{
    const {device,renderer,counts,failures,canvas,view,a,b,grid}=window.test
    const draw=(patch={},style="surface",interactive=false,recipe=a)=>
      renderer.draw(recipe,{...view,...patch},null,interactive,style)
    const ray=await draw({},"ray_march")
    const before={traffic:renderer.traffic(),buffers:[...counts.bufferCreates],textures:[...counts.textureCreates],
      shaders:[...counts.shaderReads]}
    const first=await draw()
    const {surface}=first.plan
    const firstPixels=canvas.toDataURL()
    const moved=await draw({yaw:.9,threshold:.5+Number.EPSILON})
    const clipped=await draw({clip:[2,1]})
    const clippedPixels=canvas.toDataURL()
    const smaller=await draw({clip:[2,1]},"surface",true)
    const afterResize=renderer.traffic()
    const changed=await draw({threshold:1.5},"surface",true)
    const automatic={maps:counts.maps.length,copies:counts.copies.length}
    const firstCount=await renderer.inspectSurface()
    // Invalidate the explicit inspection before its map settles.
    const pending=renderer.inspectSurface()
    const rayAgain=draw({},"ray_march")
    const staleCount=await pending
    await rayAgain
    const rayCount=await renderer.inspectSurface()
    const obsolete=draw({threshold:3})
    const latest=draw({threshold:1.5})
    const superseded=await obsolete
    await latest
    const reused=renderer.traffic()
    const candidate=await grid(2)
    const discarded=await renderer.upload(candidate,candidate.takeValues(),()=>false)
    const afterRejected=await renderer.inspectSurface()
    await renderer.upload(b,b.takeValues(),()=>true)
    const retired=await renderer.inspectSurface()
    const wrongOwner=await draw()
    await draw({},"surface",false,b)
    const secondCount=await renderer.inspectSurface()
    // Reject a lookalike before any upload. Exercise allocation failure with
    // a real admitted handle so that recovery uses the same resident texture.
    const c=await grid(1),samples=c.takeValues()
    let lookalike
    try{await renderer.upload({plan:c.plan,frame:c.frame},samples,()=>true)}
    catch(error){lookalike=error.code}
    if(lookalike!=="E_VOLUME_HANDLE")throw Error("Unregistered volume recipe was accepted")
    await renderer.upload(c,samples,()=>true)
    const create=GPUDevice.prototype.createBuffer
    let rejected
    try{
      GPUDevice.prototype.createBuffer=function(desc){
        if(desc.label==="Volume surface edges")throw Error("Injected edge allocation failure")
        return create.call(this,desc)
      }
      await draw({},"surface",false,c)
    }catch(error){rejected=error.code}
    finally{GPUDevice.prototype.createBuffer=create}
    const recovered=await draw({},"ray_march",false,c)
    const final=renderer.traffic()
    renderer.destroy()
    await device.queue.onSubmittedWorkDone()
    // The destruction callbacks use a settled work promise before destroy.
    await new Promise(resolve=>setTimeout(resolve,0))
    const destroyed=renderer.traffic()
    const closed=await renderer.inspectSurface()
    return {before,ray,first,moved,clipped,smaller,changed,afterResize,reused,surface,
      pixelsChanged:firstPixels!==clippedPixels,automatic,firstCount,staleCount,rayCount,superseded,discarded,afterRejected,
      retired,wrongOwner,secondCount,rejected,recovered,final,destroyed,closed,counts,failures}
  })
  const {before,first,surface,afterResize,reused,final,destroyed,counts}=result
  assert.equal(before.traffic.surface_bytes,0)
  assert.equal(before.traffic.surface_draws,0)
  assert.equal(before.traffic.surface_extractions,0)
  assert.deepEqual(before.shaders,["ray_march"])
  assert.ok(before.buffers.every(label=>!label.includes("surface")))
  assert.ok(before.textures.every(label=>!label.includes("surface")))
  assert.deepEqual(surface.cells,[8,6,5])
  assert.equal(surface.point_bytes,32*8*6*5)
  assert.equal(surface.edge_bytes,4*(6*5*4+7*4*4+7*5*3))
  assert.equal(surface.indirect_bytes,16)
  assert.equal(surface.depth_bytes,first.width*first.height*4)
  assert.notEqual(result.ray.identity,first.identity)
  assert.notEqual(result.moved.identity,first.identity)
  assert.notEqual(result.clipped.identity,result.moved.identity)
  assert.ok(result.pixelsChanged,"changing the physical clip must change the drawn image")
  assert.ok(result.smaller.width<first.width)
  assert.equal(afterResize.surface_extractions,1)
  assert.equal(afterResize.surface_draws,4)
  assert.equal(afterResize.texture_writes,1)
  assert.equal(afterResize.surface_bytes,surface.point_bytes+surface.edge_bytes+surface.indirect_bytes+
    result.smaller.plan.surface.depth_bytes)
  assert.deepEqual(result.automatic,{maps:0,copies:0})
  assert.deepEqual(result.firstCount,{bytes:4,quads:5*4})
  assert.equal(result.staleCount,null)
  assert.equal(result.rayCount,null)
  assert.equal(result.superseded,null)
  assert.equal(reused.surface_extractions,2)
  assert.equal(reused.texture_upload_bytes,7*5*4*4)
  assert.equal(result.discarded,null)
  assert.deepEqual(result.afterRejected,result.firstCount)
  assert.equal(result.retired,null)
  assert.equal(result.wrongOwner,null)
  assert.deepEqual(result.secondCount,{bytes:4,quads:7*4})
  assert.equal(result.rejected,"E_VOLUME_SURFACE")
  assert.ok(result.recovered.identity)
  assert.equal(final.surface_extractions,3)
  assert.equal(final.surface_draws,7)
  assert.equal(final.texture_writes,4)
  assert.equal(final.surface_inspection_bytes,16)
  assert.equal(final.automatic_readback_bytes,0)
  assert.equal(final.uniform_upload_bytes,64*final.submits)
  assert.equal(final.completed_submits,final.submits)
  assert.equal(counts.dispatch,final.surface_extractions)
  assert.equal(counts.indirect,final.surface_draws)
  assert.deepEqual(counts.shaderReads,["ray_march","surface"])
  assert.deepEqual(counts.clears,[16,16,16])
  assert.deepEqual(counts.writes,Array(final.submits).fill(64))
  assert.deepEqual(counts.copies,[4,4,4,4])
  assert.equal(counts.maps.length,4)
  assert.ok(counts.maps.every(map=>map.label==="Explicit volume surface count inspection"))
  assert.equal(counts.scopes,0)
  assert.equal(destroyed.surface_bytes,0)
  assert.equal(result.closed,null)
  assert.deepEqual(result.failures,[])
  assert.deepEqual(errors,[])
  await page.evaluate(()=>window.test.rt.destroy())
  console.log("Checked volume surface rendering and lifecycle passed",adapter)
}finally{await browser.close()}
