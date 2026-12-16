import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath,pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {atlasGreatCircle,atlasMatchCircle,atlasMatchRadius} from "../web/atlas-match.js"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const base=process.env.VIZ_ATLAS_MATCH_DIR?pathToFileURL(resolve(process.env.VIZ_ATLAS_MATCH_DIR)+"/"):
  new URL("../../target/viz/",import.meta.url)
const fixturePath=new URL("../examples/atlas/data/dateline-match.json",import.meta.url)
const fixture=JSON.parse(readFileSync(fixturePath,"utf8"))
const wasm=readFileSync(new URL("viz.wasm",base))
const native=process.env.VIZ_BIN
function testGlobe({longitude,latitude}){
  const radians=Math.PI/180
  const azimuth=longitude*radians,inclination=(90-latitude)*radians
  return [Math.sin(inclination)*Math.cos(azimuth),Math.sin(inclination)*Math.sin(azimuth),Math.cos(inclination)]
}
const dot=(a,b)=>a.reduce((sum,value,i)=>sum+value*b[i],0)
const sphericalDistance=(a,b)=>atlasMatchRadius*Math.acos(Math.max(-1,Math.min(1,dot(a,b))))
const observations=fixture.left.map(testGlobe)
const references=fixture.right.map(testGlobe)
assert.ok(Math.abs(fixture.left[0].longitude-fixture.right[0].longitude)>350)
assert.ok(sphericalDistance(observations[0],references[0])<160_000)

const angular=160_000/atlasMatchRadius
const circle=atlasMatchCircle(observations[0],angular)
assert.deepEqual(circle[0].map(value=>+value.toFixed(14)),circle.at(-1).map(value=>+value.toFixed(14)))
for(const point of circle){
  assert.ok(Math.abs(Math.hypot(...point)-1)<1e-14)
  assert.ok(Math.abs(dot(point,observations[0])-Math.cos(angular))<1e-14)
}
const arc=atlasGreatCircle(observations[0],references[0])
assert.deepEqual(arc[0],observations[0])
for(const [i,point] of arc.entries()){
  const expected=sphericalDistance(observations[0],references[0])*i/(arc.length-1)
  assert.ok(Math.abs(sphericalDistance(observations[0],point)-expected)<.2)
}

function canonical(result){
  return {
    matched:result.matched,ambiguous:result.ambiguous,unmatched:result.unmatched,unused_right:result.unused_right,
    rows:result.rows.map(row=>({left:row.left.id,right:row.right?.id??null,
      candidates:(row.right_candidates??[]).slice().sort((a,b)=>a-b)})),
  }
}

function oracle(radius){
  const used=new Set(),ambiguous=[],unmatched=[]
  const rows=observations.map((point,i)=>{
    const nearby=references.map((other,j)=>({j,distance:sphericalDistance(point,other)}))
      .filter(({distance})=>distance<=radius).sort((a,b)=>a.distance-b.distance)
    const candidates=nearby.filter(other=>Math.abs(other.distance-nearby[0].distance)<1e-6).map(({j})=>j)
    if(!candidates.length)unmatched.push(i)
    if(candidates.length>1)ambiguous.push(i)
    if(candidates.length===1)used.add(candidates[0])
    return {left:fixture.left[i].id,right:candidates.length===1?fixture.right[candidates[0]].id:null,
      candidates:candidates.length>1?candidates.sort((a,b)=>a-b):[]}
  })
  return {matched:rows.length-unmatched.length-ambiguous.length,ambiguous,unmatched,
    unused_right:references.map((_,i)=>i).filter(i=>!used.has(i)),rows}
}

const runtime=await createRuntime(wasm,{compute:"wasm"})
try{
  for(const radius of [25_000,160_000,250_000,650_000]){
    const request={...fixture,nearest:{...fixture.nearest,max_m:radius}}
    const checked=runtime.match(request)
    const expected=oracle(radius)
    assert.deepEqual(canonical(checked),expected)
    for(const i of expected.ambiguous)assert.deepEqual(checked.rows[i].right_candidates,expected.rows[i].candidates)
    for(const [i,row] of checked.rows.entries()){
      if(!row.right)continue
      const j=fixture.right.findIndex(point=>point.id===row.right.id)
      assert.ok(Math.abs(row.distance_m-sphericalDistance(observations[i],references[j]))<1e-6)
    }
    if(native){
      const run=spawnSync(native,["match","-"],{input:JSON.stringify(request),encoding:"utf8"})
      assert.equal(run.status,0,run.stderr)
      const output=JSON.parse(run.stdout)
      assert.deepEqual(canonical(output),canonical(checked))
      for(const i of expected.ambiguous){
        assert.deepEqual(output.rows[i].right_candidates,expected.rows[i].candidates)
      }
      for(const [i,row] of output.rows.entries())if(row.right)
        assert.ok(Math.abs(row.distance_m-checked.rows[i].distance_m)<1e-6)
    }
  }
  assert.throws(()=>runtime.match({...fixture,right_frame:{...fixture.right_frame,frame:"ME"}}),{code:"E_MATCH"})
}finally{runtime.destroy()}

const browser=await launchChrome()
const app=new URL("viz-lang-Atlas.html",base)
const hosted="https://match.test/project/viz-lang-Atlas.html"
const gpu=process.env.VIZ_ATLAS_MATCH_GPU==="1"
const errors=[]
const snapshot=page=>page.evaluate(()=>vizAtlas.match)
const ready=page=>page.waitForFunction(()=>window.vizAtlas?.match&&document.getElementById("match-panel").dataset.ready==="true")
async function open(mobile=false){
  const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1300,height:900},
    isMobile:mobile,hasTouch:mobile,acceptDownloads:true})
  page.on("pageerror",error=>errors.push(error.message))
  if(mobile||!gpu)await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.route(hosted+"*",route=>route.fulfill({path:fileURLToPath(app),contentType:"text/html"}))
  return page
}

try{
  const desktop=await open()
  await desktop.goto(hosted+"#match")
  await ready(desktop)
  if(gpu){
    const adapter=await webGpuAdapter(desktop)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    assert.match(await desktop.locator("#backend").textContent(),/WebGPU/)
    console.log("Atlas matching renderer adapter",adapter)
  }
  const first=await snapshot(desktop)
  assert.deepEqual(first.request,fixture)
  assert.deepEqual(canonical(first.result),oracle(fixture.nearest.max_m))
  assert.equal(first.selected,0)
  assert.match(await desktop.locator("#match-detail").textContent(),/Crossing fix.*179\.15° E.*Dateline reference.*179\.55° W.*km/s)
  assert.equal(await desktop.locator('[data-body="match"]').getAttribute("aria-pressed"),"true")
  assert.equal(await desktop.locator("#lunar-layer-tools").isVisible(),false)
  const rows=desktop.locator("#match-records button")
  await rows.first().press("ArrowDown")
  assert.equal((await snapshot(desktop)).selected,1)
  assert.ok(await rows.nth(1).evaluate(row=>row===document.activeElement))
  assert.match(await desktop.locator("#match-detail").textContent(),/Tied nearest.*North twin.*South twin/s)
  await rows.nth(1).press("ArrowDown")
  assert.equal((await snapshot(desktop)).selected,2)
  assert.ok(await rows.nth(2).evaluate(row=>row===document.activeElement))
  assert.match(await desktop.locator("#match-detail").textContent(),/Outside radius.*No reference/)
  await desktop.locator("#match-radius").press("Home")
  assert.deepEqual(canonical((await snapshot(desktop)).result),oracle(25_000))
  await desktop.locator("#match-radius").press("End")
  assert.deepEqual(canonical((await snapshot(desktop)).result),oracle(650_000))
  const [download]=await Promise.all([
    desktop.waitForEvent("download"),desktop.locator("#match-download").press("Enter")
  ])
  assert.equal(download.suggestedFilename(),"dateline-match.json")
  assert.deepEqual(JSON.parse(readFileSync(await download.path(),"utf8")),(await snapshot(desktop)).request)
  await download.delete()
  await desktop.locator('[data-body="earth"]').press("Enter")
  assert.equal(await snapshot(desktop),null)
  assert.equal(await desktop.locator("#places").isVisible(),true)
  await desktop.locator("#projection").press("Enter")
  assert.equal(await desktop.evaluate(()=>vizAtlas.map.flat),true)
  await desktop.locator('[data-body="match"]').press("Enter")
  await ready(desktop)
  assert.equal(await desktop.evaluate(()=>vizAtlas.map.flat),false)
  assert.equal(await desktop.evaluate(()=>vizAtlas.state.outline),true)
  await desktop.locator('[data-body="earth"]').press("Enter")
  assert.equal(await desktop.evaluate(()=>vizAtlas.map.flat),true)
  assert.equal(await desktop.evaluate(()=>vizAtlas.state.outline),false)
  await desktop.close()

  const phone=await open(true)
  await phone.addInitScript(()=>{
    window.coastWorkerStarts=0
    const OriginalWorker=window.Worker
    window.Worker=class extends OriginalWorker {
      constructor(...args){
        super(...args)
        window.coastWorkerStarts++
      }
    }
  })
  await phone.goto(hosted+"#earth")
  await phone.waitForFunction(()=>window.vizAtlas)
  assert.deepEqual(await phone.evaluate(()=>[vizAtlas.renderer.coastDetail,coastWorkerStarts]),["idle",0])
  await phone.locator('[data-body="match"]').tap()
  await ready(phone)
  await phone.waitForFunction(()=>vizAtlas.renderer.coastDetail==="ready")
  assert.equal(await phone.evaluate(()=>coastWorkerStarts),1)
  assert.ok(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  const globe=phone.locator("#globe")
  await globe.scrollIntoViewIfNeeded()
  await phone.waitForFunction(()=>vizAtlas.markers.some(marker=>marker.matchOrdinal===2))
  const point=await globe.evaluate(canvas=>{
    const {left,top}=canvas.getBoundingClientRect()
    const mark=vizAtlas.markers.find(marker=>marker.matchOrdinal===2)
    return [left+mark.x,top+mark.y]
  })
  await phone.touchscreen.tap(...point)
  assert.equal((await snapshot(phone)).selected,2)
  assert.match(await phone.locator("#match-detail").textContent(),/Open-water fix/)
  const pigments=await globe.evaluate(canvas=>{
    const {data}=canvas.getContext("2d").getImageData(0,0,canvas.width,canvas.height)
    const seen=[false,false]
    for(let i=0;i<data.length;i+=4){
      if(data[i]===255&&data[i+1]===173&&data[i+2]===119&&data[i+3]===255)seen[0]=true
      if(data[i]===166&&data[i+1]===230&&data[i+2]===219&&data[i+3]===255)seen[1]=true
    }
    return seen
  })
  assert.deepEqual(pigments,[true,true],"overlay must paint both distinct observation and reference pigments")
  await phone.locator('[data-body="moon"]').tap()
  assert.equal(await snapshot(phone),null)
  assert.equal(await phone.locator("#lunar-layer-tools").isVisible(),true)
  await phone.locator('[data-body="match"]').tap()
  await ready(phone)
  assert.deepEqual(await phone.evaluate(()=>[vizAtlas.renderer.coastDetail,coastWorkerStarts]),["ready",1])
  assert.deepEqual(errors,[])
  console.log("Atlas dateline matching passed with spherical geometry, keyboard and touch"+
    (native?" and native viz match parity":""))
}finally{await browser.close()}
