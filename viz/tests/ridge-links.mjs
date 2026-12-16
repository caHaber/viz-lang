// Verify ordinal identity from the stream into both checked cross-sections.
// The GPU source lookup copies the inverse word, then only a retained point.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
import {createRuntime} from "../web/engine.js"

const root=resolve(process.env.VIZ_RIDGE_DIR??"target/viz")
const origin="https://ridge.test"
const arrow=readFileSync("arrow/fixtures/normalized.arrows")
const digest=createHash("sha256").update(arrow).digest("hex")
const stream=resolve(root,"viz-lang-Stream.html"),studio=resolve(root,"viz-lang-Studio.html")
const runtime=await createRuntime(readFileSync(resolve(root,"viz.wasm")),{compute:"wasm"})
const adapterRequired=process.env.VIZ_RIDGE_GPU!=="0"
const browser=await launchChrome()
const errors=[]
const link=async(page,id)=>new URL(await page.locator("#"+id).evaluate(a=>a.href))
const state=url=>JSON.parse(url.searchParams.get("ridge"))
const ready=async(page,mode)=>page.locator('#stream-status[data-mode="'+mode+'"][data-ready="true"]').waitFor()
const loaded=(page,axis)=>page.waitForFunction(axis=>document.getElementById("statusText")?.textContent.startsWith(
  "Checked ridge_"+(axis?"north":"east")+" ·")&&!document.getElementById("ridgeLinks").hidden,axis)
const position=async(page,axis,ordinal)=>{
  const profile=runtime.ridgeProfile({axis,ordinal})
  await page.waitForFunction(ordinal=>document.getElementById("ridgeDetails")?.textContent.startsWith("Ordinal "+ordinal+" ·"),ordinal)
  const value=await page.locator("#ridgeRecord").inputValue()
  assert.equal(Number(value),profile.selected_row)
  const target=await link(page,"toStream")
  assert.deepEqual(state(target),{format:"viz-lang:ridge-link@1",grid:profile.grid,definition:profile.definition,axis,ordinal})
  const label=await page.locator("#ridgeDetails").textContent()
  const {east_km,north_km,elevation_m}=profile.selected
  assert.ok(label.includes("E "+east_km+" km · N "+north_km+" km"),label)
  assert.ok(label.includes(elevation_m.toLocaleString("en-US",{maximumSignificantDigits:7})+" m"),label)
  return target
}
async function open({gpu=false,mobile=false,bytes=arrow}={}){
  const page=await browser.newPage({viewport:mobile?{width:373,height:823}:{width:1260,height:840},isMobile:mobile,hasTouch:mobile})
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(gpu=>{
    self.requests=[]
    if(!gpu)Object.defineProperty(navigator,"gpu",{value:undefined})
    if(globalThis.GPUBuffer){
      const map=GPUBuffer.prototype.mapAsync
      GPUBuffer.prototype.mapAsync=function(mode,offset=0,size){
        self.requests.push(size??this.size-offset)
        return map.apply(this,arguments)
      }
    }
  },gpu)
  await page.route(origin+"/**",route=>{
    const path=new URL(route.request().url()).pathname
    if(path==="/stream"||path==="/studio")
      return route.fulfill({path:path==="/stream"?stream:studio,contentType:"text/html"})
    if(path==="/data/normalized.arrows")return route.fulfill({body:bytes,contentType:"application/vnd.apache.arrow.stream"})
    return route.abort()
  })
  return page
}
const maps=page=>page.evaluate(()=>self.requests)
async function setStreamControl(page,id,value){
  await page.locator("#stream-"+id).evaluate((input,value)=>{
    input.value=String(value)
    input.dispatchEvent(new Event("input",{bubbles:true}))
  },value)
}
const readFootprint=async(page,footprint)=>{
  assert.equal(await page.inputValue("#stream-shape"),footprint.shape)
  for(const name of ["east","north","width","height"])assert.equal(Number(await page.inputValue("#stream-"+name)),footprint[name])
  assert.equal(Math.round(100*Number(await page.inputValue("#stream-min"))),footprint.min_cm)
  assert.equal(Math.round(100*Number(await page.inputValue("#stream-max"))),footprint.max_cm)
}
try{
  const info=await runtime.inspectArrow(arrow,{sha256:true})
  assert.equal(info.ipc_sha256,digest)
  assert.equal((await runtime.inspectArrow(arrow)).ipc_sha256,undefined)
  const desktop=await open({gpu:adapterRequired})
  const renderer=adapterRequired?"gpu":"cpu"
  await desktop.goto(origin+"/stream?study=source-row")
  await ready(desktop,renderer)
  if(adapterRequired){
    const adapter=await webGpuAdapter(desktop)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    await desktop.locator("#stream-residency-report").evaluate(el=>{el.open=true})
    await desktop.waitForFunction(()=>document.getElementById("stream-report-json").textContent.includes("ipcSha256"))
    const report=JSON.parse(await desktop.locator("#stream-report-json").textContent())
    assert.equal(report.activity.stream.ipcSha256,digest)
    assert.equal(report.activity.readback.explicitInspectionBytes,0)
  }
  const east=await link(desktop,"stream-ridge-east")
  assert.equal(east.pathname,"/studio")
  assert.equal(east.hash,"#ridge_east")
  assert.equal(state(east).ordinal,101)
  assert.equal(state(east).axis,0)
  assert.deepEqual(await maps(desktop),[])
  await desktop.locator("#stream-ridge-east").press("Enter")
  await loaded(desktop,0)
  await position(desktop,0,101)
  await desktop.locator("#ridgeRecord").press("ArrowRight")
  await position(desktop,0,102)
  await desktop.locator("#ridgeCrossing").press("Enter")
  await loaded(desktop,1)
  await position(desktop,1,102)
  await desktop.locator("#ridgeRecord").press("ArrowRight")
  const returned=await position(desktop,1,151)
  await desktop.locator("#toStream").press("Enter")
  await ready(desktop,renderer)
  assert.equal(await desktop.inputValue("#stream-source-ordinal"),"151")
  assert.equal((await link(desktop,"stream-ridge-north")).hash,"#ridge_north")
  assert.deepEqual(await maps(desktop),[])
  await desktop.locator("#stream-source-inspect").click()
  await desktop.waitForFunction(()=>document.getElementById("stream-source-status").textContent.startsWith("Ordinal 151 ·"))
  assert.deepEqual(await maps(desktop),adapterRequired?[4,16]:[])
  const footprint={shape:"ellipse",east:49,north:11,width:91,height:39,min_cm:35,max_cm:84}
  await desktop.selectOption("#stream-shape",footprint.shape)
  for(const name of ["east","north","width","height"])await setStreamControl(desktop,name,footprint[name])
  await setStreamControl(desktop,"max",footprint.max_cm/100)
  await ready(desktop,renderer)
  assert.equal(await desktop.textContent("#stream-east-value"),"-0.06 km")
  assert.equal(await desktop.getAttribute("#stream-width","aria-valuetext"),"5.46 km")
  const large=await link(desktop,"stream-ridge-east")
  assert.deepEqual(state(large).footprint,footprint)
  assert.equal(state(large).format,"viz-lang:ridge-link@2")
  assert.deepEqual(await maps(desktop),adapterRequired?[4,16]:[])
  const profile=runtime.ridgeProfile({axis:0,ordinal:151,footprint})
  const independent=profile.rows.map(([east,cm])=>{
    const f32=Math.fround
    const north=profile.selected.north_km
    const bound=(center,span,sign)=>f32(-3+6*(center+sign*span/2)/100)
    const x0=bound(footprint.east,footprint.width,-1),x1=bound(footprint.east,footprint.width,1)
    const y0=bound(footprint.north,footprint.height,-1),y1=bound(footprint.north,footprint.height,1)
    const z=f32(cm/100)
    if(east<x0||east>x1||north<y0||north>y1||z<f32(footprint.min_cm/100)||z>f32(footprint.max_cm/100))return false
    const q=x=>Math.trunc(x*1024)
    const tick=(p,lo,hi)=>Math.trunc((2*q(p)-q(lo)-q(hi))*1024/(q(hi)-q(lo)))
    return tick(east,x0,x1)**2+tick(north,y0,y1)**2<=1024**2
  })
  assert.deepEqual(profile.footprint.retained,independent)
  // Explicitly inspect one excluded and one retained source ordinal as a
  // cross-check of the rendering backend after the recipe was applied.
  for(const retained of [false,true]){
    const ordinal=profile.ordinals[profile.footprint.retained.indexOf(retained)]
    assert.ok(Number.isInteger(ordinal))
    await desktop.locator("#stream-source-ordinal").fill(String(ordinal))
    await desktop.locator("#stream-source-ordinal").press("Enter")
    await desktop.waitForFunction(ordinal=>document.getElementById("stream-source-status").textContent.startsWith("Ordinal "+ordinal+" ·"),ordinal)
    assert.match(await desktop.textContent("#stream-source-status"),retained?/retained|slot [0-9]/:/filtered out/)
  }
  await desktop.locator("#stream-source-ordinal").fill("151")
  await desktop.locator("#stream-source-ordinal").press("Enter")
  assert.equal(state(await link(desktop,"stream-ridge-east")).ordinal,151)
  await desktop.locator("#stream-ridge-east").press("Enter")
  await loaded(desktop,0)
  assert.ok(await desktop.locator("#ridgeMeasure").evaluate(el=>el.open))
  assert.ok(profile.footprint.retained.some(Boolean)&&profile.footprint.retained.includes(false))
  assert.deepEqual(runtime.ridgeProfile(profile.request),profile)
  assert.throws(()=>runtime.ridgeProfile({...profile.request,footprint:{...footprint,east:48}}),{code:"E_STALE"})
  const strip=desktop.locator("#ridgeSpanStrip span")
  assert.equal(await strip.count(),49)
  assert.deepEqual(await strip.evaluateAll(el=>el.map(t=>!t.hasAttribute("data-excluded"))),profile.footprint.retained)
  await desktop.locator("#ridgeMeasure summary").press("Tab")
  assert.equal(await desktop.evaluate(()=>document.activeElement.id),"ridgeFrom")
  await desktop.locator("#ridgeFrom").press("Home")
  await desktop.locator("#ridgeFrom").press("ArrowRight")
  await desktop.locator("#ridgeTo").press("End")
  await desktop.locator("#ridgeTo").press("ArrowLeft")
  const span=await link(desktop,"toStream")
  assert.deepEqual(state(span).interval,[1,47])
  assert.match(await desktop.textContent("#ridgeSpanReport"),/47 samples · 5.75 km long/)
  assert.match(await desktop.textContent("#ridgeSpanReport"),new RegExp(profile.footprint.retained.slice(1,48).filter(Boolean).length+" retained"))
  assert.match(await desktop.getAttribute("#ridgeRecord","aria-valuetext"),/retained|outside footprint/)
  if(process.env.VIZ_RIDGE_SCREENSHOTS)await desktop.screenshot({path:"target/ridge-profile-desktop.png"})
  await desktop.locator("#ridgeResetSpan").press("Tab")
  assert.equal(await desktop.evaluate(()=>document.activeElement.id),"toStream")
  await desktop.locator("#toStream").press("Enter")
  await ready(desktop,renderer)
  await readFootprint(desktop,footprint)
  assert.deepEqual(await maps(desktop),[])
  assert.match(await desktop.textContent("#stream-source-span-caption"),/E -2.875 to 2.875 km/)
  if(process.env.VIZ_RIDGE_SCREENSHOTS)await desktop.screenshot({path:"target/ridge-stream-interval.png"})
  await desktop.locator("#stream-ridge-east").press("Enter")
  await loaded(desktop,0)
  assert.deepEqual(state(await link(desktop,"toStream")).interval,[1,47])
  await desktop.reload()
  await loaded(desktop,0)
  assert.equal(await desktop.inputValue("#ridgeFrom"),"1")
  assert.equal(await desktop.inputValue("#ridgeTo"),"47")
  await desktop.locator("#ridgeResetSpan").press("Enter")
  assert.equal(state(await link(desktop,"toStream")).interval,undefined)
  assert.deepEqual(state(await link(desktop,"toStream")).footprint,footprint)
  await desktop.close()

  const phone=await open({mobile:true})
  const requests=[]
  phone.on("request",request=>{if(/^https?:/.test(request.url()))requests.push(request.url())})
  const local=pathToFileURL(stream)
  local.search=span.search
  await phone.goto(local.href)
  await ready(phone,"cpu")
  await readFootprint(phone,footprint)
  assert.equal(await phone.inputValue("#stream-source-ordinal"),"151")
  await phone.locator("#stream-ridge-east").tap()
  await loaded(phone,0)
  assert.equal(await phone.inputValue("#ridgeFrom"),"1")
  const startSlider=phone.locator("#ridgeFrom")
  const sliderBox=await startSlider.boundingBox()
  await startSlider.tap({position:{x:sliderBox.width*.4,y:sliderBox.height/2}})
  assert.notEqual(await phone.inputValue("#ridgeFrom"),"1")
  if(process.env.VIZ_RIDGE_SCREENSHOTS)await phone.screenshot({path:"target/ridge-profile-phone.png"})
  await phone.locator("#toStream").tap()
  await ready(phone,"cpu")
  assert.ok(await phone.locator("#stream-source-span-caption").isVisible())
  await phone.locator("#stream-ridge-north").tap()
  await loaded(phone,1)
  assert.equal(state(await link(phone,"toStream")).ordinal,151)
  assert.deepEqual(state(await link(phone,"toStream")).footprint,footprint)
  assert.equal(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1),true)
  await phone.locator("#ridgeCrossing").tap()
  await loaded(phone,0)
  assert.equal(state(await link(phone,"toStream")).ordinal,151)
  await phone.locator("#sourceTab").tap()
  await phone.locator("#editor").fill((await phone.inputValue("#editor"))+"\n// private")
  assert.ok(await phone.locator("#ridgeLinks").isHidden())
  assert.equal(new URL(phone.url()).searchParams.has("ridge"),false)
  assert.deepEqual(requests,[])
  await phone.close()

  const stale=await open()
  const bad=new URL(east)
  bad.searchParams.set("ridge",JSON.stringify({...state(bad),grid:"stale"}))
  await stale.goto(bad.href)
  await loaded(stale,0)
  assert.match(await stale.textContent("#routeNotice"),/invalid|different/)
  assert.ok(!new URL(stale.url()).searchParams.has("ridge"))
  const wrongAxis=new URL(east)
  wrongAxis.hash="ridge_north"
  await stale.goto(wrongAxis.href)
  await loaded(stale,1)
  assert.match(await stale.textContent("#routeNotice"),/other transect/)
  const duplicate=new URL(returned)
  duplicate.searchParams.append("ridge",duplicate.searchParams.get("ridge"))
  await stale.goto(duplicate.href)
  await ready(stale,"cpu")
  assert.match(await stale.textContent("#stream-ridge-notice"),/invalid/)
  const badFootprint=new URL(span)
  badFootprint.searchParams.set("ridge",JSON.stringify({...state(span),footprint:{...footprint,width:1}}))
  await stale.goto(badFootprint.href)
  await ready(stale,"cpu")
  assert.match(await stale.textContent("#stream-ridge-notice"),/invalid/)
  assert.equal(await stale.inputValue("#stream-width"),"100")
  await stale.close()

  // Change only the embedded source label, leaving every coordinate valid.
  const changed=Buffer.from(arrow)
  const i=changed.indexOf("synthetic folded ridge")
  assert.ok(i>0)
  changed[i]=83
  const mismatch=await open({bytes:changed})
  await mismatch.goto(span.href)
  await ready(mismatch,"cpu")
  assert.match(await mismatch.textContent("#stream-ridge-notice"),/differs from the published ridge/)
  assert.ok(await mismatch.locator("#stream-ridge-links").isHidden())
  assert.ok(await mismatch.locator("#stream-source-tools").isHidden())
  assert.equal(await mismatch.locator("#stream-ridge-east").getAttribute("href"),null)
  assert.equal(await mismatch.inputValue("#stream-shape"),"box")
  await mismatch.close()
  assert.deepEqual(errors,[])
  console.log("Ridge transects passed across",renderer,"and offline Canvas, with exact source identity, crossing, touch, private drafts and stale data checks")
}finally{runtime.destroy();await browser.close()}
