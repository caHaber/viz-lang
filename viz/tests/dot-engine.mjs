// Exercise the 2D dot interpolation pipeline against real browser WebGPU.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
const engineSource=readFileSync(new URL("../web/engine.js",import.meta.url))
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:320,height:260},deviceScaleFactor:1})
  page.setDefaultTimeout(60_000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  const host="https://dot-motion.test/"
  await page.route(host+"**",route=>{
    const path=new URL(route.request().url()).pathname
    return path==="/engine.js"?route.fulfill({contentType:"text/javascript",body:engineSource}):
      route.fulfill({contentType:"text/html",body:'<!doctype html><body style="margin:0"><canvas width="240" height="200"></canvas></body>'})
  })
  await page.goto(host)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  await page.evaluate(async()=>{
    const {webGPU,camera}=await import("/engine.js")
    const device=await (await navigator.gpu.requestAdapter()).requestDevice()
    const stats={created:[],pipelines:[],writes:[],destroyed:[],submits:0,maps:0}
    const failures=[]
    device.addEventListener("uncapturederror",event=>failures.push(event.error.message))
    const watch=(type,method,observe)=>{
      const fn=type.prototype[method]
      type.prototype[method]=function(...args){observe(this,...args);return fn.apply(this,args)}
    }
    watch(GPUDevice,"createBuffer",(_device,{label})=>stats.created.push(label??"settings"))
    watch(GPUDevice,"createRenderPipeline",(_device,{label})=>stats.pipelines.push(label))
    watch(GPUQueue,"writeBuffer",(_queue,buffer,offset,data,_start,size)=>
      stats.writes.push({label:buffer.label||"settings",offset,bytes:size??data.byteLength}))
    watch(GPUBuffer,"destroy",buffer=>stats.destroyed.push(buffer.label))
    watch(GPUQueue,"submit",()=>stats.submits++)
    watch(GPUBuffer,"mapAsync",()=>stats.maps++)
    const colors=["#202d85","#de4500","#d99e73","#de4500","#161e4a","#d5dbd8","#f7f6f1","#4d5870"]
    const engine=await webGPU(document.querySelector("canvas"),colors,message=>failures.push(message),{device:()=>device})
    const cam=camera(240,200,false,{yaw:0,pitch:0,zoom:1})
    const scene={spatial:false,dots:new Float32Array([170,64,0,0,7,42,148,0,1,7]),
      lines:new Float32Array(),triangles:new Float32Array()}
    engine.draw(scene,cam)
    await engine.ready()
    window.dotTest={engine,device,cam,scene,stats,failures,
      begin(){
        scene.dotOrigins=new Float32Array([42,64,170,148])
        scene.dotProgress=0
      },
      async draw(progress){
        scene.dotProgress=progress
        engine.draw(scene,cam)
        await engine.ready()
      },
    }
  })

  const stats=()=>page.evaluate(()=>dotTest.stats)
  const canvas=page.locator("canvas")
  const pixels=async coordinates=>page.evaluate(async({base64,coordinates})=>{
    const response=await fetch("data:image/png;base64,"+base64)
    const bitmap=await createImageBitmap(await response.blob())
    const copy=new OffscreenCanvas(bitmap.width,bitmap.height)
    const pen=copy.getContext("2d")
    pen.drawImage(bitmap,0,0)
    bitmap.close()
    return coordinates.map(([x,y])=>Array.from(pen.getImageData(x,y,1,1).data))
  },{base64:(await canvas.screenshot()).toString("base64"),coordinates})

  const staticStats=await stats()
  assert.deepEqual(staticStats.pipelines,["lines","triangles","dots"])
  assert.deepEqual(staticStats.writes,[{label:"dots",offset:0,bytes:40},{label:"settings",offset:0,bytes:160}])
  const locations=[[42,64],[106,64],[170,64],[42,148],[106,148],[170,148]]
  const blue=[32,45,133,255],orange=[222,69,0,255],paper=[247,246,241,255]
  assert.deepEqual(await pixels(locations),[paper,paper,blue,orange,paper,paper])

  await page.evaluate(async()=>{dotTest.begin();await dotTest.draw(0)})
  const initial=await stats()
  assert.deepEqual(initial.pipelines.slice(staticStats.pipelines.length),["moving dots"])
  assert.deepEqual(initial.created.slice(staticStats.created.length),["dot origins"])
  assert.deepEqual(initial.writes.slice(staticStats.writes.length),[
    {label:"dot origins",offset:0,bytes:16},{label:"settings",offset:0,bytes:160},{label:"settings",offset:160,bytes:4},
  ])
  assert.deepEqual(await pixels(locations),[blue,paper,paper,paper,paper,orange])

  await page.evaluate(()=>dotTest.draw(.5))
  assert.deepEqual(await pixels(locations),[paper,blue,paper,paper,orange,paper])
  await page.evaluate(()=>dotTest.draw(1))
  assert.deepEqual(await pixels(locations),[paper,paper,blue,orange,paper,paper])
  await page.evaluate(()=>dotTest.draw(1))
  const settled=await stats()
  assert.deepEqual(settled.writes.slice(initial.writes.length),[
    {label:"settings",offset:160,bytes:4},{label:"settings",offset:160,bytes:4},
  ])
  assert.deepEqual(settled.created,initial.created)
  assert.deepEqual(settled.pipelines,initial.pipelines)
  assert.equal(settled.submits-initial.submits,3)
  assert.equal(settled.maps,0)

  const rejected=await page.evaluate(()=>{
    const {engine,scene,cam}=dotTest
    const attempts=[
      [{...scene,dotOrigins:new Float32Array([0,0])},"TypeError"],
      [{...scene,dotOrigins:new Float32Array([0,0,NaN,0])},"RangeError"],
      [{...scene,dotProgress:1.01},"RangeError"],
      [{...scene,dotProgress:NaN},"RangeError"],
      [{...scene,dotProgress:undefined},"RangeError"],
      [{...scene,dotOrigins:undefined},"TypeError"],
      [{...scene,spatial:true},"TypeError"],
      [{...scene,resident:{}},"TypeError"],
    ]
    return attempts.map(([attempt,want])=>{
      try{engine.draw(attempt,cam);return "Accepted malformed input"}
      catch(error){return error.name===want?null:error.message}
    })
  })
  assert.ok(rejected.every(result=>result===null),JSON.stringify(rejected))
  assert.deepEqual(await stats(),settled,"Rejected draws must leave the prior resources and frame intact")

  await page.evaluate(async()=>{
    const {scene,draw}=dotTest
    scene.dotOrigins=new Float32Array([42,64,170,148])
    await draw(.5)
  })
  const replaced=await stats()
  assert.deepEqual(replaced.destroyed.slice(settled.destroyed.length),["dot origins"])
  assert.deepEqual(replaced.created.slice(settled.created.length),["dot origins"])
  assert.deepEqual(replaced.writes.slice(settled.writes.length),[
    {label:"dot origins",offset:0,bytes:16},{label:"settings",offset:160,bytes:4},
  ])
  await page.evaluate(async()=>{
    const {engine,scene,cam}=dotTest
    delete scene.dotOrigins
    delete scene.dotProgress
    engine.draw(scene,cam)
    await engine.ready()
  })
  const restored=await stats()
  assert.deepEqual(restored.destroyed.slice(replaced.destroyed.length),["dot origins"])
  assert.deepEqual(restored.writes.slice(replaced.writes.length),[{label:"settings",offset:0,bytes:160}])
  assert.deepEqual(await pixels(locations),[paper,paper,blue,orange,paper,paper])
  const cleanup=await page.evaluate(async()=>{
    const {engine,device,begin,draw,stats,failures}=dotTest
    begin()
    await draw(.25)
    const before=stats.destroyed.length
    engine.destroy()
    engine.destroy()
    device.destroy()
    return {destroyed:stats.destroyed.slice(before),failures}
  })
  assert.equal(cleanup.destroyed.filter(label=>label==="dot origins").length,1)
  assert.deepEqual(cleanup.failures,[])
  assert.deepEqual(errors,[])
  console.log("WebGPU dot interpolation drew both endpoints and the midpoint, wrote 4 B per changed progress, and released origin buffers.")
}finally{await browser.close()}
