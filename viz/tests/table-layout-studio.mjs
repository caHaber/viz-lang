import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {samples} from "../web/samples.js"
import {launchChrome} from "./chrome.mjs"

const wasm=process.env.VIZ_TABLE_LAYOUT_WASM||new URL("../../target/viz/viz.wasm",import.meta.url)
const bundle=process.env.VIZ_TABLE_LAYOUT_URL||new URL("../../target/viz/viz-lang-Studio.html",import.meta.url).href
const sizes=[[640,440],[444,331]]
const spikes=[19647,38243,62571]
const bytes=readFileSync(wasm)

// Observe lengths where the real public runtime crosses the Wasm boundary.
// Keep only counters and retained-handle identities, never rows or geometry.
function monitorLayoutAbi(){
  const original=WebAssembly.instantiate
  const decoder=new TextDecoder()
  const requests=[],held=new Set()
  globalThis.layoutAbi={requests,held}
  WebAssembly.instantiate=async function(...args){
    const loaded=await original.apply(this,args)
    const api=(loaded.instance??loaded).exports
    if(!api.reserve||!api.execute_packed||!api.layout_close)return loaded
    let position,length
    const exports={...api}
    exports.reserve=size=>{
      length=size
      position=api.reserve(size)
      return position
    }
    for(const name of ["execute","execute_packed"])exports[name]=()=>{
      const prefix=decoder.decode(new Uint8Array(api.memory.buffer,position,Math.min(length,64)))
      const operation=/^\{"op":"([^"]+)"/.exec(prefix)?.[1]
      const pointer=api[name]()
      if(operation){
        const reply=api.response_len()
        requests.push({operation,request:length,reply})
        if(operation==="layout_table"){
          const handle=JSON.parse(decoder.decode(new Uint8Array(api.memory.buffer,pointer,reply))).ok?.handle
          if(handle!==undefined)held.add(handle)
        }
      }
      return pointer
    }
    exports.layout_close=id=>{held.delete(id);return api.layout_close(id)}
    return {module:loaded.module,instance:{exports}}
  }
  return ()=>{WebAssembly.instantiate=original}
}

const metrics={}
const restore=monitorLayoutAbi()
let runtime
try{
  runtime=await createRuntime(bytes,{compute:"wasm"})
  for(const name of ["envelope","tide_watch"]){
    const source=readFileSync(new URL("../examples/"+name+".viz",import.meta.url),"utf8")
    const {columns,values}=samples.find(sample=>sample.name===name).typed()
    const table=runtime.table(columns,values)
    const start=globalThis.layoutAbi.requests.length
    const chart=await runtime.prepareTable(source,name,table)
    const regular=runtime.retainLayout(chart,...sizes[0])
    const before=globalThis.layoutAbi.requests.slice(start)
    const retained=runtime.retainTableLayout(source,name,table,...sizes[0])
    const direct=globalThis.layoutAbi.requests.at(-1)
    assert.deepEqual(before.map(r=>r.operation),["prepare","layout"])
    assert.equal(direct.operation,"layout_table")
    assert.equal(retained.report().setup_request_bytes,direct.request)
    assert.equal(retained.report().reply_json_bytes,direct.reply)
    assert.deepEqual(retained.scene,regular.scene)
    assert.deepEqual(retained.execution.sampling,chart.execution.sampling)
    assert.deepEqual(retained.execution.units,chart.execution.units)
    assert.deepEqual(retained.descriptor.uncertainty,chart.uncertainty??undefined)
    const regularTraffic=regular.report(),directTraffic=retained.report()
    assert.equal(directTraffic.table_input_bytes,values.byteLength)
    assert.equal(directTraffic.geometry_copy_bytes,regularTraffic.geometry_copy_bytes)
    assert.equal(directTraffic.hit_copy_bytes,regularTraffic.hit_copy_bytes)
    const regularRequests=before.reduce((sum,row)=>sum+row.request,0)
    const regularReplies=before.reduce((sum,row)=>sum+row.reply,0)
    assert.ok(direct.request<regularRequests*.1)
    assert.ok(direct.reply+directTraffic.band_copy_bytes<regularReplies*.6)
    if(name==="tide_watch"){
      assert.equal(directTraffic.band_copy_bytes,16*retained.execution.sampling.retained_slots)
      assert.equal(retained.execution.sampling.preserves_uncertainty,true)
      assert.ok(spikes.every(index=>retained.execution.sampling.source_rows.includes(index)))
    }
    table.destroy()
    assert.deepEqual(retained.layout(...sizes[1]),regular.layout(...sizes[1]))
    const resized=retained.report()
    assert.ok(resized.resize_request_bytes<100)
    assert.equal(resized.band_copy_bytes,directTraffic.band_copy_bytes)
    metrics[name]={typed_input:values.byteLength,
      regular:{json_in:regularRequests,json_out:regularReplies,geometry:regularTraffic.geometry_copy_bytes,hits:regularTraffic.hit_copy_bytes},
      retained:{json_in:direct.request,json_out:direct.reply,geometry:directTraffic.geometry_copy_bytes,hits:directTraffic.hit_copy_bytes,band:directTraffic.band_copy_bytes},
      resize:resized.resize_request_bytes}
    regular.destroy()
    retained.destroy()
    assert.equal(globalThis.layoutAbi.held.size,0)
  }
}finally{
  runtime?.destroy()
  restore()
  delete globalThis.layoutAbi
}

console.log(JSON.stringify(metrics))
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:1280,height:900},hasTouch:true})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(monitorLayoutAbi)
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(bundle+"#tide_watch")
  const status=page.locator("#statusText")
  const checked=async(name,budget)=>{
    await page.waitForFunction(([name,budget])=>{
      const message=document.getElementById("statusText").textContent
      return (message.startsWith("Checked "+name+" · ")&&(!budget||message.includes(budget+" retained")))||
        document.getElementById("runStatus").classList.contains("error")
    },[name,budget])
    assert.ok((await status.textContent()).startsWith("Checked "+name+" · "),await status.textContent())
  }
  const life=()=>page.evaluate(()=>[...layoutAbi.held])
  async function receipt(){
    await page.locator("#compute").press("Enter")
    const section=name=>page.locator("#inspectBody section")
      .filter({has:page.getByRole("heading",{name,exact:true})}).locator("pre").textContent().then(JSON.parse)
    const execution=await section("Execution")
    const layout=await section("Reference layout · Wasm transfers")
    const sampling=await section("Sampling · original row indices start at 0")
    await page.locator("#closeInspector").press("Enter")
    return {execution,layout,sampling}
  }
  await checked("tide_watch")
  const base=await receipt()
  assert.equal(base.sampling.input_rows,86400)
  assert.equal(base.sampling.gap_slots,2)
  assert.equal(base.sampling.preserves_uncertainty,true)
  for(const index of spikes)assert.ok(base.sampling.source_rows.includes(index))
  assert.equal(base.layout.table_input_bytes,86400*16)
  assert.equal(base.layout.band_copy_bytes,base.sampling.retained_slots*16)
  assert.match(await page.textContent("#legend"),/Uncertainty/)
  assert.equal((await life()).length,1)
  const plot=page.locator("#plot canvas[role=img]")
  await plot.press("ArrowRight")
  assert.match(await page.locator("#plot [role=status]").textContent(),/Bounds.*Source row/s)

  await page.locator("#editTab").press("Enter")
  await page.locator(".field-group-head").filter({hasText:/^Data/}).press("Enter")
  await page.locator('[data-field="sampling/budget"]').fill("128")
  await page.getByRole("button",{name:"Preview changes",exact:true}).press("Enter")
  await page.waitForFunction(()=>document.querySelector("#statusText").textContent.startsWith("Preview"))
  assert.equal((await life()).length,2)
  const preview=await receipt()
  assert.equal(preview.sampling.budget,128)
  for(const index of spikes)assert.ok(preview.sampling.source_rows.includes(index))
  await page.getByRole("button",{name:"Discard",exact:true}).press("Enter")
  await checked("tide_watch")
  assert.equal((await life()).length,1)
  assert.deepEqual((await receipt()).sampling,base.sampling)

  await page.locator("#sourceTab").press("Enter")
  const original=await page.locator("#editor").inputValue()
  await page.locator("#editor").fill(original.replace("1024","1"))
  await page.locator("#run").press("Enter")
  await page.waitForFunction(()=>document.querySelector("#statusText").textContent.startsWith("E_SAMPLE"))
  assert.equal((await life()).length,1)
  assert.deepEqual((await receipt()).sampling,base.sampling)
  await page.locator("#reset").press("Enter")
  await checked("tide_watch")
  assert.equal((await life()).length,2,"Restore preserves exactly one undo snapshot")
  await page.locator("#undo").press("Enter")
  assert.equal((await life()).length,1)
  assert.deepEqual((await receipt()).sampling,base.sampling)
  await page.locator("#editor").fill(original)
  await page.locator("#run").press("Enter")
  await checked("tide_watch")

  await page.evaluate(()=>{
    for(const name of ["envelope","tide_watch","envelope","tide_watch","envelope"])
      document.querySelector(`[data-sample="${name}"]`).click()
  })
  await checked("envelope")
  const cached=await life()
  assert.equal(cached.length,2,"one accepted snapshot per typed study")
  await page.setViewportSize({width:390,height:844})
  await page.locator("#mobileMenu").selectOption("tide_watch")
  await checked("tide_watch")
  assert.deepEqual(await life(),cached)
  const mobile=await receipt()
  assert.deepEqual(mobile.sampling,base.sampling)
  assert.equal(mobile.layout.setup_request_bytes,base.layout.setup_request_bytes)
  assert.equal(mobile.layout.table_input_bytes,base.layout.table_input_bytes)
  assert.ok(mobile.layout.resizes>=1&&mobile.layout.resize_request_bytes>0)
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  const phone=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
  phone.on("pageerror",error=>errors.push(error.message))
  await phone.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await phone.goto(bundle+"#tide_watch")
  await phone.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("Checked tide_watch"))
  await phone.locator("#compute").tap()
  const phoneSampling=JSON.parse(await phone.locator("#inspectBody section")
    .filter({has:phone.getByRole("heading",{name:"Sampling · original row indices start at 0",exact:true})}).locator("pre").textContent())
  assert.deepEqual(phoneSampling,base.sampling)
  assert.ok(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  await phone.close()
  const start=await page.evaluate(()=>layoutAbi.requests.length)
  const unsampled=`pub chart tide_watch(hour:f64,level:f64,lower:f64,upper:f64) {
    missing drop;
    line(hour,level) when hour < 0.01;
  }`
  await page.locator("#editor").fill(unsampled)
  await page.locator("#run").press("Enter")
  await page.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("E_LIMIT"))
  const fallback=await page.evaluate(start=>layoutAbi.requests.slice(start).map(request=>request.operation),start)
  assert.ok(fallback.includes("prepare"))
  assert.ok(!fallback.includes("layout_table"))
  assert.deepEqual(await life(),cached,"an oversized unsampled draft leaves the accepted layouts active")
  assert.deepEqual((await receipt()).sampling,base.sampling)
  assert.deepEqual(errors,[])
  console.log("Studio retained typed input, exact bands, preview, invalid-budget rollback, Undo, navigation and mobile resize passed")
}finally{await browser.close()}
