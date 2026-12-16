import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const dir=resolve(process.env.VIZ_SIGNAL_DIR??"target/viz")
const bin=process.env.VIZ_SIGNAL_BIN??process.env.VIZ_BIN??"target/debug/viz"
const inputFile="viz/examples/signal/delayed.json"
const requestFile="viz/examples/signal/request.json"
const input=JSON.parse(readFileSync(inputFile,"utf8"))
const request=JSON.parse(readFileSync(requestFile,"utf8"))
const url=pathToFileURL(resolve(dir,"viz-lang-Signal.html"))
const runtime=await createRuntime(readFileSync(resolve(dir,"viz.wasm")),{compute:"wasm"})
const first=runtime.signalLag(input,request)
const native=(path,spec)=>JSON.parse(execFileSync(bin,["signal-lag",path,spec]))
assert.deepEqual(native(inputFile,requestFile),first)
assert.equal(first.best_lag,8)
assert.equal(first.delay_s,.8)
assert.equal(first.overlap.length,211)
assert.ok(first.correlation.r>.99)

const zero=runtime.signalLag(input,{...request,lag:0})
const mirrored=runtime.signalLag({...input,rows:input.rows.map(([a,b])=>[b,a])},request)
assert.equal(mirrored.best_lag,-8)
assert.equal(mirrored.correlation.n,first.correlation.n)
assert.ok(Math.abs(mirrored.correlation.r-first.correlation.r)<1e-14)
assert.ok(zero.correlation.r<first.correlation.r)
const missing=runtime.signalLag({...input,rows:input.rows.map(()=>[null,null])},request)
assert.equal(missing.best_lag,null)
assert.ok(missing.correlations.every(row=>row.r===null&&row.reason==="insufficient_overlap"))
assert.deepEqual(missing.overlap,[])
assert.throws(()=>runtime.signalLag(input,{...first.request,pair:91}),{code:"E_SIGNAL"})
assert.throws(()=>runtime.signalLag(input,{...first.request,expected_input:"changed"}),{code:"E_STALE"})

const browser=await launchChrome()
const ready=page=>page.locator('#signalStudy[data-ready="true"]').waitFor()
const control=(page,id)=>page.locator("#signal"+id)
const waitLink=(page,lag)=>page.waitForFunction(lag=>{
  const recipe=new URL(location.href).searchParams.get("signal")
  return recipe&&JSON.parse(recipe).lag===lag
},lag)
const link=page=>JSON.parse(new URL(page.url()).searchParams.get("signal"))
const drawPixels=async(page,id)=>{
  const capture=await control(page,id).locator("canvas").first().screenshot()
  return page.evaluate(async png=>{
  const bitmap=await createImageBitmap(new Blob([new Uint8Array(png)],{type:"image/png"}))
  const {width,height}=bitmap
  const context=new OffscreenCanvas(width,height).getContext("2d")
  context.drawImage(bitmap,0,0)
  bitmap.close()
  const bytes=context.getImageData(0,0,width,height).data
  let blue=0,orange=0
  for(let i=0;i<bytes.length;i+=4){
    if(bytes[i]<65&&bytes[i+1]<85&&bytes[i+2]>100)blue++
    if(bytes[i]>175&&bytes[i+1]<105&&bytes[i+2]<70)orange++
  }
  return {blue,orange}
  },[...capture])
}
async function open(options={}){
  const page=await browser.newPage({acceptDownloads:true,...options})
  const errors=[],network=[]
  page.on("pageerror",error=>errors.push(error.message))
  page.on("request",request=>{if(/^https?:/.test(request.url()))network.push(request.url())})
  await page.goto(url.href)
  await ready(page)
  return {page,errors,network}
}
try{
  const {page,errors,network}=await open({viewport:{width:1360,height:960}})
  assert.equal(await control(page,"Lag").inputValue(),"8")
  assert.match(await control(page,"Correlation").innerText(),/Pearson r 0\.99\d+ · 211 observed pairs/)
  assert.ok((await drawPixels(page,"Curve")).blue>100)
  const ink=await drawPixels(page,"Aligned")
  assert.ok(ink.blue>100&&ink.orange>100,JSON.stringify(ink))
  if(process.env.VIZ_SIGNAL_SHOTS)await page.screenshot({path:"target/signal-desktop.png"})
  const canvas=control(page,"Curve").locator("canvas[tabindex]")
  const [w,h]=await canvas.evaluate(el=>[el.clientWidth,el.clientHeight])
  const edge=request.max_lag*input.step_ms/1000
  const scene=runtime.layout({...first.curve.model,domains:[[-edge,edge],[-1,1]]},w,h)
  assert.deepEqual(scene.ranges.slice(0,2),[[-edge,edge],[-1,1]])
  const clickedLag=-7
  const [x,y]=scene.hits.find(hit=>hit.index===clickedLag+request.max_lag).pos
  await canvas.click({position:{x,y}})
  await waitLink(page,clickedLag)
  await control(page,"Zero").press("Enter")
  await waitLink(page,0)
  assert.match(await control(page,"Correlation").innerText(),new RegExp(zero.correlation.n+" observed pairs"))
  await control(page,"Lag").press("ArrowLeft")
  await waitLink(page,-1)
  await control(page,"Peak").press("Enter")
  await waitLink(page,8)
  await control(page,"Pair").press("Home")
  assert.equal(link(page).pair,first.overlap[0].reference.ordinal)
  assert.match(await control(page,"Recorded").innerText(),/0\.8 s/)
  await control(page,"Pair").press("End")
  const last=first.overlap.at(-1)
  assert.equal(link(page).pair,last.reference.ordinal)
  assert.match(await control(page,"Recorded").innerText(),new RegExp("row "+last.recorded.ordinal+"$"))
  const selected=link(page)
  await page.reload()
  await ready(page)
  assert.deepEqual(link(page),selected)
  assert.equal(await control(page,"Pair").inputValue(),String(first.overlap.length-1))
  const downloading=page.waitForEvent("download")
  await control(page,"Download").click()
  const download=await downloading
  assert.equal(download.suggestedFilename(),"signal-request.json")
  const spec=JSON.parse(readFileSync(await download.path(),"utf8"))
  const result=native(inputFile,await download.path())
  assert.deepEqual(result,runtime.signalLag(input,spec))
  assert.equal(result.selected.reference.ordinal,selected.pair)
  await download.delete()
  const invalid=new URL(page.url())
  invalid.searchParams.append("signal",invalid.searchParams.get("signal"))
  await page.goto(invalid.href)
  await ready(page)
  assert.match(await control(page,"Notice").innerText(),/saved signal link is invalid/)
  assert.ok(!new URL(page.url()).searchParams.has("signal"))
  const stale=new URL(page.url())
  stale.searchParams.set("signal",JSON.stringify({...selected,input:"0".repeat(64)}))
  await page.goto(stale.href)
  await ready(page)
  assert.match(await control(page,"Notice").innerText(),/signal input changed/)
  assert.deepEqual(errors,[])
  assert.deepEqual(network,[])
  await page.close()

  const phone=await open({viewport:{width:373,height:823},isMobile:true,hasTouch:true})
  assert.ok(await phone.page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  await control(phone.page,"Zero").tap()
  await waitLink(phone.page,0)
  const slider=control(phone.page,"Pair"),box=await slider.boundingBox()
  await slider.tap({position:{x:box.width*.75,y:box.height/2}})
  const state=link(phone.page)
  assert.equal(state.lag,0)
  const pair=zero.overlap.find(p=>p.reference.ordinal===state.pair)
  assert.ok(pair&&pair.reference.ordinal===pair.recorded.ordinal)
  assert.match(await control(phone.page,"Reference").innerText(),new RegExp("row "+pair.reference.ordinal+"$"))
  assert.match(await control(phone.page,"Recorded").innerText(),new RegExp("row "+pair.recorded.ordinal+"$"))
  assert.deepEqual(phone.errors,[])
  assert.deepEqual(phone.network,[])
  if(process.env.VIZ_SIGNAL_SHOTS)await phone.page.screenshot({path:"target/signal-phone.png",fullPage:true})
  await phone.page.close()
}finally{await browser.close();runtime.destroy()}
console.log("Signal lag native/Wasm parity, observed pairs, offline keyboard and touch replay passed")
