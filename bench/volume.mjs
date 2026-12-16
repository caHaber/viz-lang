// The bundled volume page, with timing at the browser WebGPU queue boundary.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {cpus} from "node:os"
import {launchChrome,webGpuAdapter} from "../viz/tests/chrome.mjs"
import {createRuntime} from "../viz/web/engine.js"
import {decodeVolume,generateVolume,thermalVolumeSpec} from "../viz/web/volume-data.js"

const numberOfSamples=Number(process.env.VIZ_VOLUME_SAMPLES||21)
assert.ok(Number.isInteger(numberOfSamples)&&numberOfSamples>=15&&numberOfSamples<=31,
  "VIZ_VOLUME_SAMPLES must be an integer from 15 to 31")
const gridOrder=(process.env.VIZ_VOLUME_ORDER||"plume,strata").split(",")
assert.deepEqual(gridOrder.slice().sort(),["plume","strata"],"VIZ_VOLUME_ORDER must contain plume and strata once each")
const warmups=4
const wasm=readFileSync(process.env.VIZ_VOLUME_WASM||new URL("../target/viz/viz.wasm",import.meta.url))
const shelfJson=readFileSync(new URL("../viz/examples/volume/strata.json",import.meta.url),"utf8")
const url=process.env.VIZ_VOLUME_URL||new URL("../target/viz/viz-lang-Volume.html",import.meta.url).href
const fixedUrl=process.env.VIZ_VOLUME_FIXED_URL
const digest=bytes=>createHash("sha256").update(bytes).digest("hex")
const pointBytes=values=>Buffer.from(values.buffer,values.byteOffset,values.byteLength)
function summary(raw){
  const sorted=raw.slice().sort((a,b)=>a-b)
  const percentile=p=>+sorted[Math.ceil(sorted.length*p)-1].toFixed(4)
  return {p50_ms:percentile(.5),p95_ms:percentile(.95),raw_ms:raw.map(ms=>+ms.toFixed(4))}
}

async function scalarSetup(){
  const rt=await createRuntime(wasm,{compute:"wasm"})
  try{
    const compileStart=performance.now()
    const {invoke}=await rt.std.wasm.compile("use std::geometry::thermal_plume;","thermal_plume")
    const firstScalarCompileMs=performance.now()-compileStart
    const spec=thermalVolumeSpec()
    const loop=()=>generateVolume(spec,(x,y,z)=>invoke(x,y,z)).values
    const scalar=loop(),plume=rt.thermalVolume(),plumeGrid=plume.plan.grid
    const plumeValues=plume.takeValues()
    assert.ok(pointBytes(plumeValues).equals(pointBytes(scalar)),"plume lanes must produce identical Float32 bytes")
    plume.destroy()
    const plumeSamples=[[],[]],shelfDecode=[],shelfCheck=[],shelfGridIds=new Set()
    for(let i=-warmups;i<numberOfSamples;i++){
      const first=(i+warmups)%2
      for(const lane of [first,1-first]){
        const began=performance.now()
        if(lane===0){
          const legacy=loop()
          const elapsed=performance.now()-began
          assert.equal(legacy.byteLength,plumeValues.byteLength)
          if(i>=0)plumeSamples[lane].push(elapsed)
        }else{
          const recipe=rt.thermalVolume()
          const values=recipe.takeValues()
          const elapsed=performance.now()-began
          assert.equal(recipe.plan.grid,plumeGrid)
          assert.equal(values.byteLength,plumeValues.byteLength)
          recipe.destroy()
          if(i>=0)plumeSamples[lane].push(elapsed)
        }
      }
      const began=performance.now()
      const file=decodeVolume(JSON.parse(shelfJson),Buffer.byteLength(shelfJson))
      const decoded=performance.now()
      const recipe=await rt.volumeGrid(file.metadata,file.values)
      const values=recipe.takeValues()
      const checked=performance.now()
      assert.ok(pointBytes(values).equals(pointBytes(file.values)))
      shelfGridIds.add(recipe.plan.grid)
      recipe.destroy()
      if(i>=0){
        shelfDecode.push(decoded-began)
        shelfCheck.push(checked-decoded)
      }
    }
    assert.equal(shelfGridIds.size,1)
    return {checker:plume.checker,shader_hash:rt.volumeShader().shader_hash,plume:{grid:plumeGrid,gridBytes:plumeValues.byteLength,firstScalarCompileMs,
      oldJsLoopWithPrecompiledScalar:summary(plumeSamples[0]),checkedThermalRecipe:summary(plumeSamples[1])},
      strata:{grid:[...shelfGridIds][0],fileBytes:Buffer.byteLength(shelfJson),
        decodeFile:summary(shelfDecode),checkGridAndTakeValues:summary(shelfCheck)}}
  }finally{rt.destroy()}
}

async function runBrowser(documentUrl,progressive,expected){
  const browser=await launchChrome()
  try{
    const page=await browser.newPage({viewport:{width:1280,height:900},deviceScaleFactor:1,reducedMotion:"reduce"})
    const errors=[]
    page.on("pageerror",error=>errors.push(error.message))
    await page.addInitScript(()=>{
      const traffic={textureBytes:0,textureWrites:0,uniformBytes:0,uniformWrites:0,submits:0,maps:0,draws:[],uploads:[]}
      window.volumeQueueBench=traffic
      if(!globalThis.GPUQueue||!globalThis.GPUBuffer)return
      const {writeTexture,writeBuffer,submit,onSubmittedWorkDone}=GPUQueue.prototype
      const {mapAsync}=GPUBuffer.prototype
      let writeStarted,pending,pendingUpload
      GPUQueue.prototype.writeTexture=function(destination,data,...args){
        const started=performance.now()
        const result=writeTexture.call(this,destination,data,...args)
        pendingUpload={started,written:performance.now(),bytes:data.byteLength}
        traffic.textureWrites++
        traffic.textureBytes+=data.byteLength
        return result
      }
      GPUQueue.prototype.writeBuffer=function(buffer,offset,data,...args){
        writeStarted=performance.now()
        const result=writeBuffer.call(this,buffer,offset,data,...args)
        traffic.uniformWrites++
        traffic.uniformBytes+=data.byteLength
        return result
      }
      GPUQueue.prototype.submit=function(...args){
        const result=submit.apply(this,args)
        const submitted=performance.now()
        const canvas=document.getElementById("volumeCanvas")
        pending={writeStarted,submitted,size:[canvas.width,canvas.height]}
        traffic.submits++
        return result
      }
      GPUQueue.prototype.onSubmittedWorkDone=function(...args){
        const queued=performance.now()
        const done=onSubmittedWorkDone.apply(this,args)
        const draw=pending
        const upload=pendingUpload
        pending=pendingUpload=undefined
        if(draw)void done.then(()=>{
          const completed=performance.now()
          traffic.draws.push({...draw,completed})
        },()=>{})
        if(upload)void done.then(()=>{
          const {started,written,bytes}=upload
          traffic.uploads.push({bytes,writeCallMs:written-started,validationAndSchedulingMs:queued-written,
            queueWaitMs:performance.now()-queued})
        },()=>{})
        return done
      }
      GPUBuffer.prototype.mapAsync=function(...args){
        traffic.maps++
        return mapAsync.apply(this,args)
      }
    })
    const results={}
    let adapter
    for(const grid of gridOrder){
      await page.goto("about:blank")
      const target=new URL(documentUrl)
      target.hash=grid
      await page.goto(target.href)
      const settled='#volumeStage[data-backend="webgpu"][data-ready="true"]'
      await page.waitForSelector(settled,{timeout:60_000})
      adapter??=await webGpuAdapter(page)
      assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"),"Enable explicit opt-in for software WebGPU")
      const initial=await page.evaluate(()=>{
        const bench=window.volumeQueueBench
        const receipt=vizVolume.receipt()
        if(bench.uploads.length!==1||bench.uploads[0].bytes!==receipt.input.sample_bytes)
          throw Error("Expected one initial texture upload with the current grid's payload")
        const clip=document.getElementById("volumeClip")
        const canvas=document.getElementById("volumeCanvas")
        const slider=document.getElementById("volumeSlice")
        canvas.addEventListener("pointermove",()=>{
          if(bench.nextSlice===undefined)return
          slider.value=String(Math.round(Number(slider.max)*bench.nextSlice))
          bench.nextSlice=undefined
          slider.dispatchEvent(new Event("input",{bubbles:true}))
        },true)
        clip.checked=true
        clip.dispatchEvent(new Event("input",{bubbles:true}))
        return {...receipt,uploadTrace:bench.uploads[0]}
      })
      assert.equal(initial.checker,expected.checker,"Both browser bundles and the scalar benchmark must use the same checker")
      assert.equal(initial.grid_id,expected[grid].grid)
      assert.equal(initial.plan.shader_hash,expected.shader_hash)
      await page.waitForSelector(settled)
      const canvas=page.locator("#volumeCanvas")
      await canvas.scrollIntoViewIfNeeded()
      const box=await canvas.boundingBox()
      const x=box.x+box.width/2,y=box.y+box.height/2
      await page.mouse.move(x,y)
      await page.mouse.down()
      const observe=()=>page.evaluate(()=>{
        const {draws,uploads,nextSlice,...totals}=window.volumeQueueBench
        return totals
      })
      let before
      const observations=[]
      for(let i=-warmups;i<numberOfSamples;i++){
        if(i===0)before=await observe()
        const range=.25+((i+warmups)%9)*.055
        const {started,drawIndex}=await page.evaluate(nextSlice=>{
          const bench=window.volumeQueueBench
          bench.nextSlice=nextSlice
          return {started:performance.now(),drawIndex:bench.draws.length}
        },range)
        await page.mouse.move(x+(i%2?0:12),y)
        await page.waitForFunction(index=>window.volumeQueueBench.draws.length>index,drawIndex,{timeout:30_000})
        const frame=await page.evaluate(index=>{
          const bench=window.volumeQueueBench
          if(bench.draws.length!==index+1)throw Error("Expected one frame for the coalesced drag and clip update")
          return bench.draws[index]
        },drawIndex)
        const {writeStarted,submitted,completed,size}=frame
        assert.equal(Math.max(...size),progressive?240:480)
        if(i>=0)observations.push({preSubmitMs:submitted-writeStarted,queueWaitMs:completed-submitted,
          actionToQueueCompleteMs:completed-started,hostBeforeEncodeMs:writeStarted-started})
      }
      const after=await observe()
      const releaseStart=await page.evaluate(()=>performance.now())
      await page.mouse.up()
      await page.waitForSelector(settled)
      const final=await page.evaluate(()=>({receipt:vizVolume.receipt(),draw:window.volumeQueueBench.draws.at(-1)}))
      const finish=await observe()
      assert.equal(finish.submits-after.submits,progressive?1:0)
      assert.equal(finish.textureBytes,after.textureBytes)
      assert.equal(finish.maps,0)
      assert.equal(Math.max(...final.receipt.request.viewport),480)
      // Wait for the compositor after the queue before capturing the final raster.
      await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
      const screenshot=await canvas.screenshot()
      const result={grid:final.receipt.grid_id,shaderHash:final.receipt.plan.shader_hash,
        interactiveRaster:progressive?final.receipt.observed.webgpu.interactive_resolution:final.draw.size,
        settledRaster:final.receipt.request.viewport,finalRequest:final.receipt.request,finalPixelsSha256:digest(screenshot),
        firstUpload:{...initial.observed.webgpu.texture_upload,...initial.uploadTrace},
        settling:progressive?{ms:final.draw.completed-releaseStart,size:final.draw.size}:null,
        observed:Object.fromEntries(Object.keys(after).map(key=>[key,after[key]-before[key]])),
        app:{beforeUniformBytes:before.uniformBytes,session:final.receipt.observed.webgpu.session}}
      assert.deepEqual(result.observed,{textureBytes:0,textureWrites:0,uniformBytes:numberOfSamples*64,
        uniformWrites:numberOfSamples,submits:numberOfSamples,maps:0})
      assert.equal(result.app.session.uniform_upload_bytes-result.app.beforeUniformBytes,
        (numberOfSamples+(progressive?1:0))*64)
      assert.equal(result.app.session.completed_submits,result.app.session.submits)
      assert.equal(result.app.session.automatic_readback_bytes,0)
      results[grid]={...result,timings:Object.fromEntries(Object.keys(observations[0]).map(key=>[
        key,summary(observations.map(sample=>sample[key])),
      ]))}
    }
    assert.deepEqual(errors,[])
    return {browserVersion:browser.version(),adapter,gridOrder,grids:results}
  }finally{await browser.close()}
}

const scalar=await scalarSetup()
const fixedFirst=Boolean(fixedUrl&&process.env.VIZ_VOLUME_FIXED_FIRST==="1")
let previousFixed=fixedFirst?await runBrowser(fixedUrl,false,scalar):undefined
const browser=await runBrowser(url,true,scalar)
if(fixedUrl&&!previousFixed)previousFixed=await runBrowser(fixedUrl,false,scalar)
for(const grid of ["plume","strata"]){
  assert.equal(browser.grids[grid].grid,scalar[grid].grid)
  assert.equal(browser.grids[grid].shaderHash,scalar.shader_hash)
  if(previousFixed){
    assert.deepEqual(browser.grids[grid].finalRequest,previousFixed.grids[grid].finalRequest,grid+" settled request")
    assert.equal(browser.grids[grid].finalPixelsSha256,previousFixed.grids[grid].finalPixelsSha256,grid+" settled canvas")
  }
}
console.log(JSON.stringify({node:process.version,architecture:process.arch,cpu:cpus()[0]?.model,
  samples:numberOfSamples,warmups,wasm_sha256:digest(wasm),fixedFirst,scalar,browser,previousFixed},null,2))
