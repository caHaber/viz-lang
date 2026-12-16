import {createHash} from "node:crypto"
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {flowDt,flowFields} from "../web/flow-data.js"
import {flowTrajectory} from "./flow-oracle.mjs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

function radicalInverse(index,base){
  let fraction=0,weight=1/base
  while(index){
    fraction+=(index%base)*weight
    index=Math.floor(index/base)
    weight/=base
  }
  return fraction
}

function flowSeeds(count,target){
  const values=new Float32Array(count*2)
  for(let i=0;i<count;i++){
    let point
    if(target){
      const turn=radicalInverse(i+1,2)*Math.PI*2
      const radius=i===0?0:Math.sqrt(radicalInverse(i+1,3))*.32
      const x=target[0]+radius*Math.cos(turn),y=target[1]+radius*Math.sin(turn)
      point=[Math.max(0,Math.min(2,x)),Math.max(0,Math.min(1,y))]
    }else{
      point=[.01+1.98*radicalInverse(i+1,2),.01+.98*radicalInverse(i+1,3)]
    }
    values.set(point,i*2)
  }
  return values
}

const fixture=JSON.parse(readFileSync(new URL("../examples/flow/reference.json",import.meta.url)))
const source=readFileSync(new URL("../examples/flow.viz",import.meta.url),"utf8")
const rt=await createRuntime(readFileSync(process.env.VIZ_FLOW_WASM||new URL("../../target/viz/viz.wasm",import.meta.url)))
for(const target of [null,[.475,.55],[0,1]]){
  const count=1152,expected=flowSeeds(count,target)
  const {points,sha256}=rt.flowSeeds(target?{kind:"cluster",count,center:target}:{kind:"halton",count})
  assert.deepEqual(points,expected)
  const packed=Buffer.alloc(points.length*4)
  points.forEach((value,i)=>packed.writeFloatLE(value,i*4))
  assert.equal(sha256,createHash("sha256").update(packed).digest("hex"))
}
const velocities={}
for(const [field,{u,v}] of Object.entries(flowFields)){
  const kernels=await Promise.all([u,v].map(name=>rt.std.wasm.compile(source,name)))
  velocities[field]=(x,y,t)=>kernels.map(kernel=>kernel.invoke(x,y,t))
  const program=rt.flowField(source,{u,v})
  assert.deepEqual(program.components.map(component=>component.name),[u,v])
  assert.equal(program.precision,"f32")
  assert.equal(program.transport.abi,"viz-lang:flow-transport@1")
  assert.equal(program.transport.frame_bytes,32)
  assert.equal(program.transport.clock_bytes,512)
  assert.deepEqual(program.transport.advance_bindings,[[0,"frame"],[1,"ring"],[2,"faults"],[4,"clock"]])
}
const exactClock=rt.flowClock(0.3125,flowDt,119)
assert.equal(exactClock.dt_rounded,true)
assert.deepEqual(new Float32Array(exactClock.steps.flat()),Float32Array.from({length:238},(_,i)=>
  i%2?flowDt:0.3125+Math.floor(i/2)*flowDt))
assert.throws(()=>rt.flowClock(16_777_216,flowDt,1),e=>e.code==="E_FLOW_PRECISION")

function close(actual,expected,tolerance){
  assert.equal(actual.length,expected.length)
  for(const [i,n] of actual.entries())assert.ok(Math.abs(n-expected[i])<=tolerance,
    `component ${i}, actual ${n}, expected ${expected[i]}, tolerance ${tolerance}`)
}
assert.equal(fixture.dt,flowDt)
for(const item of fixture.cases){
  const velocity=velocities[item.field]
  close(velocity(...item.seed,item.phase),item.velocity,2e-12)
  close(flowTrajectory(velocity,item.seed,item.phase,item.steps).point,item.position,2e-12)
}

const url=process.env.VIZ_FLOW_URL||new URL("../../target/viz/viz-lang-Flow.html",import.meta.url).href
const browser=await launchChrome()
const errors=[]
const ready=(page,backend)=>page.waitForSelector(`#flowStage[data-backend="${backend}"][data-ready="true"]`,{timeout:60_000})
const snapshot=page=>page.evaluate(()=>vizFlow.snapshot)
async function warmFrames(page,backend){
  const samples=[]
  const repeats=process.env.VIZ_FLOW_TIMING==="1"?5:1
  for(let i=0;i<repeats;i++){
    const {frames}=await snapshot(page)
    await page.click("#flowReset")
    await page.waitForFunction(before=>vizFlow.snapshot.frames>before,frames)
    await ready(page,backend)
    samples.push((await snapshot(page)).lastMs)
  }
  return samples.map(n=>Number(n.toFixed(1)))
}
async function open({mobile=false,disableGpu=false,hash=""}={}){
  const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1280,height:900},
    isMobile:mobile,hasTouch:mobile,deviceScaleFactor:1,reducedMotion:"reduce"})
  page.on("pageerror",error=>errors.push(error.message))
  page.on("console",message=>{if(message.type()==="error")errors.push(message.text())})
  page.on("request",request=>{if(url.startsWith("file:")&&/^https?:/.test(request.url()))errors.push(request.url())})
  await page.addInitScript(disableGpu=>{
    if(disableGpu)Object.defineProperty(navigator,"gpu",{value:undefined})
    window.flowMaps=0
    if(window.GPUBuffer){
      const map=GPUBuffer.prototype.mapAsync
      GPUBuffer.prototype.mapAsync=function(...args){flowMaps++;return map.apply(this,args)}
    }
  },disableGpu)
  await page.goto(url+hash)
  if(disableGpu){
    await page.waitForSelector('#flowStage [role="alert"][data-webgpu-error]',{timeout:60_000})
    return page
  }
  try{await ready(page,"webgpu")}catch(error){
    const debug=await page.evaluate(()=>({
      state:window.vizFlow?.snapshot,notice:document.getElementById("flowStatus")?.textContent,
    }))
    throw Error(JSON.stringify({debug,errors}),{cause:error})
  }
  return page
}

async function comparePortableRing(page){
  const native=process.env.VIZ_FLOW_NATIVE_RING?
    JSON.parse(readFileSync(process.env.VIZ_FLOW_NATIVE_RING,"utf8")):null
  const {u,v}=flowFields.gyre
  const program=rt.flowField(source,{u,v})
  const result=await page.evaluate(async({native,program,clocks,renderer,data})=>{
    const blob=source=>URL.createObjectURL(new Blob([source],{type:"text/javascript"}))
    const dataUrl=blob(data),renderUrl=blob(renderer.replace("./flow-data.js",dataUrl))
    try{
      const {createFlowGpu}=await import(renderUrl)
      const canvas=document.createElement("canvas")
      canvas.style.width="128px";canvas.style.height="64px"
      document.body.append(canvas)
      const adapter=await navigator.gpu.requestAdapter()
      const device=await adapter.requestDevice()
      const gpu=await createFlowGpu(canvas,{device:async()=>device},program,3,
        message=>{throw Error(message)},2)
      try{
        const seeds=new Float32Array([0.3,0.5,0.8,0.1,1.5,0.76])
        const clock=new Float32Array(clocks.flat())
        const tick=119,maps=flowMaps
        gpu.reset(seeds,clock)
        await gpu.draw(0,tick)
        if(flowMaps!==maps)throw Error("automatic ring inspection")
        const read=async()=>{
          const points=[]
          for(let i=0;i<3;i++)for(let age=0;age<2;age++)points.push(await gpu.inspect(i,age))
          return points
        }
        const oneDraw=await read()
        gpu.reset(seeds,clock)
        await gpu.draw(0,17)
        await gpu.draw(17,tick-17)
        const split=await read()
        if(JSON.stringify(oneDraw)!==JSON.stringify(split))throw Error("ring differs between clock partitions")
        if(await gpu.inspectGuard()!==0)throw Error("unexpected guard failures")
        let maxAbsError=0
        if(native){
          if(native.slots!==2||native.steps!==119)throw Error("invalid native ring fixture")
          for(const [index,point] of oneDraw.entries()){
            const expected=native.points[index].map(Math.fround)
            if(point[3]!==expected[3])throw Error("invalid parity flag")
            for(let i=0;i<3;i++)maxAbsError=Math.max(maxAbsError,Math.abs(point[i]-expected[i]))
          }
        }
        return {maxAbsError,maps:flowMaps-maps,bytes:gpu.stats.inspection}
      }finally{gpu.destroy();device.destroy();canvas.remove()}
    }finally{URL.revokeObjectURL(dataUrl);URL.revokeObjectURL(renderUrl)}
  },{
    native,program,clocks:exactClock.steps,
    renderer:readFileSync(new URL("../web/flow-render.js",import.meta.url),"utf8"),
    data:readFileSync(new URL("../web/flow-data.js",import.meta.url),"utf8"),
  })
  assert.ok(result.maxAbsError<=2e-5)
  assert.equal(result.maps,13)
  assert.equal(result.bytes,12*16+4)
  console.log("Flow two-slot ring parity", {native:native?.adapter,...result})
}

try{
  const desktop=await open()
  const adapter=await webGpuAdapter(desktop)
  assert.ok(adapter)
  assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1")
  assert.equal(await desktop.textContent("#flowGallery"),url.startsWith("file:")?"Studio":"Gallery")
  const opening=await snapshot(desktop)
  assert.equal(opening.tick,60)
  assert.equal(opening.playing,false)
  assert.equal(opening.count,1152)
  assert.equal(opening.stats.seedUpload,opening.count*16)
  assert.equal(opening.stats.uniformBytes,32+512)
  assert.equal(opening.stats.storageBytes,opening.count*72*16+4)
  assert.equal(opening.stats.clockUpload,60*8)
  assert.equal(opening.stats.batches,1)
  assert.match(await desktop.textContent("#flowMetrics"),/0 B automatic readback/)
  assert.match(await desktop.textContent("#flowContract"),/f32/)
  const original=await desktop.locator("#flowStage").screenshot()
  assert.ok(original.length>20_000,"particle field contains more than a clear color and grid")
  const gyreMs=await warmFrames(desktop,"webgpu")
  const selected=17
  await desktop.locator("#flowSeed").evaluate((node,index)=>{
    node.value=String(index+1);node.dispatchEvent(new Event("input",{bubbles:true}))
  },selected)
  const pick=await snapshot(desktop)
  const seed=Array.from(flowSeeds(opening.count).slice(selected*2,selected*2+2))
  close(pick.seed,seed,0)
  close(pick.reference.point,flowTrajectory(velocities.gyre,seed,0,60).point,2e-12)
  assert.equal(await desktop.evaluate(()=>flowMaps),0)
  const pos=await desktop.evaluate(index=>vizFlow.inspectDevice(index),selected)
  close(pos.slice(0,3),[...pick.reference.point,pick.reference.speed],2e-4)
  assert.equal(pos[3],1)
  assert.equal(await desktop.evaluate(()=>flowMaps),1)

  await desktop.locator("#flowOverlay").press("ArrowRight")
  await desktop.locator("#flowOverlay").press("Enter")
  await desktop.waitForFunction(()=>vizFlow.snapshot.tick===0&&vizFlow.snapshot.target)
  await ready(desktop,"webgpu")
  close((await snapshot(desktop)).target,[.475,.55],1e-10)
  const releaseBytes=(await snapshot(desktop)).stats.seedUpload
  await desktop.click("#flowStep")
  await desktop.waitForFunction(()=>vizFlow.snapshot.tick===1)
  await desktop.locator("#flowOverlay").press("Space")
  await desktop.waitForFunction(()=>vizFlow.snapshot.tick>=5)
  await desktop.locator("#flowOverlay").press("Space")
  await ready(desktop,"webgpu")
  assert.equal((await snapshot(desktop)).playing,false)
  assert.equal((await snapshot(desktop)).stats.seedUpload,releaseBytes)
  await desktop.selectOption("#flowField","cell")
  await ready(desktop,"webgpu")
  const cell=await snapshot(desktop)
  assert.equal(cell.field,"cell")
  assert.equal(cell.tick,60)
  assert.equal(new URL(desktop.url()).hash,"#cell")
  assert.notDeepEqual(await desktop.locator("#flowStage").screenshot(),original)
  close(cell.reference.point,flowTrajectory(velocities.cell,cell.seed,0,60).point,2e-12)
  const cellPos=await desktop.evaluate(()=>vizFlow.inspectDevice(0))
  close(cellPos.slice(0,3),[...cell.reference.point,cell.reference.speed],2e-4)
  assert.equal(cellPos[3],1)
  const cellMs=await warmFrames(desktop,"webgpu")
  assert.equal(await desktop.evaluate(()=>flowMaps),2)
  assert.equal(await desktop.evaluate(()=>vizFlow.inspectGuard()),0)
  assert.equal((await snapshot(desktop)).stats.guardInspection,4)
  assert.equal(await desktop.evaluate(()=>flowMaps),3)
  await comparePortableRing(desktop)
  console.log("Flow WebGPU",adapter.description||adapter.architecture||adapter.vendor,adapter.software?"(software)":"(hardware)",
    {gyreMs,cellMs,residentBytes:opening.stats.storageBytes,seedUpload:opening.stats.seedUpload,automaticReadback:0})
  await desktop.close()

  const mobile=await open({mobile:true,hash:"#cell"})
  const mobileOpening=await snapshot(mobile)
  assert.equal(mobileOpening.field,"cell")
  assert.equal(mobileOpening.backend,"webgpu")
  assert.match(await mobile.textContent("#flowMode"),/WebGPU/)
  assert.ok(await mobile.evaluate(()=>document.body.scrollWidth<=innerWidth))
  const mobileGpuMs=await warmFrames(mobile,"webgpu")
  const box=await mobile.locator("#flowOverlay").boundingBox()
  await mobile.touchscreen.tap(box.x+box.width*.44,box.y+box.height*.46)
  await mobile.waitForFunction(()=>vizFlow.snapshot.target&&vizFlow.snapshot.tick===0)
  await ready(mobile,"webgpu")
  const released=await snapshot(mobile)
  close(released.reference.point,released.seed,0)
  await mobile.locator("#flowPhase").press("ArrowRight")
  await mobile.waitForFunction(()=>vizFlow.snapshot.phase===.25)
  await mobile.click("#flowStep")
  await mobile.waitForFunction(()=>vizFlow.snapshot.tick===1)
  const stepped=await snapshot(mobile)
  close(stepped.reference.point,flowTrajectory(velocities.cell,stepped.seed,.25,1).point,2e-12)
  assert.equal(await mobile.evaluate(()=>flowMaps),0)
  console.log("Flow mobile WebGPU", {mobileGpuMs,particles:mobileOpening.count})
  await mobile.close()

  const noGpu=await open({disableGpu:true,hash:"#cell"})
  const alert=noGpu.locator('#flowStage [role="alert"][data-webgpu-error]')
  assert.match(await alert.textContent(),/WebGPU/i)
  assert.equal(await noGpu.locator("#flowStage canvas").count(),0)
  assert.equal((await snapshot(noGpu)).backend,undefined)
  for(const id of ["#flowPlay","#flowStep","#flowReset","#flowRelease","#flowPhase","#flowSeed","#flowShare","#flowExport","#flowTrack"]){
    assert.ok(await noGpu.locator(id).isDisabled(),`${id} should be disabled when WebGPU is unavailable`)
  }
  assert.deepEqual(errors,[])
  await noGpu.close()
}finally{await browser.close()}
