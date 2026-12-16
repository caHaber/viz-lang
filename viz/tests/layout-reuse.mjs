// Compare the public layout operation and a retained snapshot. Both return
// owned copies, and explicit edits must never reuse an earlier input silently.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const module=await WebAssembly.compile(readFileSync(process.env.VIZ_TABLE_LAYOUT_WASM||new URL("target/viz/viz.wasm",root)))
const first=await createRuntime(module,{compute:"wasm"})
const second=await createRuntime(module,{compute:"wasm",layoutFormat:"json"})
const source="pub chart samples(x:f64,y:f64){missing gap;line(x,y);}"
const chart=first.bind(source,"samples",Array.from({length:300},(_,i)=>[i,i===154?null:Math.sin(i/80)]))
const held=first.retainLayout(chart,620,455)
const parallel=second.retainLayout(chart,480,335)
const bytes=scene=>scene.triangles.byteLength+scene.lines.byteLength+scene.dots.byteLength
const control=first.layout(chart,620,455)
assert.deepEqual(held.scene,control)
assert.equal(held.report().setup_request_bytes,new TextEncoder().encode(JSON.stringify({
  op:"layout",chart,width:620,height:455,domains:chart.domains,retain:true,
})).length)
assert.equal(held.report().resizes,0)
assert.equal(held.report().geometry_copy_bytes,bytes(control))
assert.equal(held.report().hit_copy_bytes,48*control.hits.length)
assert.equal(parallel.report().hit_copy_bytes,0)
assert.ok(held.report().reply_json_bytes<parallel.report().reply_json_bytes)
const histogram=first.bind("pub chart distribution(v:f64){missing reject;bins 8;histogram(v);}","distribution",
  [[0],[1],[1],[1.25],[4],[8],[9]])
const binning=first.retainLayout(histogram,580,350)
assert.deepEqual(binning.scene,second.layout(histogram,580,350))
assert.equal(binning.report().hit_copy_bytes,binning.scene.hits.length*64)
assert.deepEqual(binning.layout(435,288),second.layout(histogram,435,288))
binning.destroy()
const spatial=first.bind("pub chart path(x:f64,y:f64,z:f64){missing reject;line3d(x,y,z);}","path",
  [[0,.7,2],[1,1.0000000000000002,4],[2,.9999999999999999,3]])
const path=first.layout(spatial,745,544)
assert.deepEqual(path,second.layout(spatial,745,544))
assert.equal(path.hits[1].value[1],1.0000000000000002)
const changed=first.layout(chart,480,335)
held.scene.hits[0].index=123456
held.scene.triangles.fill(123)
chart.series[0].points[0][1]=1e6
const small=held.layout(480,335)
assert.deepEqual(small,changed)
assert.deepEqual(small,parallel.scene)
assert.notDeepEqual(small,first.layout(chart,480,335))
const totals=held.report()
assert.equal(totals.resizes,1)
assert.ok(totals.resize_request_bytes>0&&totals.resize_request_bytes<100)
assert.ok(totals.reply_json_bytes>0)
assert.equal(totals.geometry_copy_bytes,bytes(control)+bytes(changed))
totals.resizes=42
assert.equal(held.report().resizes,1)
assert.throws(()=>held.layout(40,100),{code:"E_LAYOUT"})
assert.deepEqual(held.scene,changed)
assert.equal(held.report().resizes,1)
assert.deepEqual(held.layout(620,455),control)
assert.deepEqual(small,changed)
assert.throws(()=>first.retainLayout({...chart,resident:{}},500,500),{code:"E_LAYOUT"})
// Opening invalid charts and failed resizes cannot consume a slot.
for(let i=0;i<17;i++)assert.throws(()=>first.retainLayout(chart,50,50),{code:"E_LAYOUT"})
const copies=Array.from({length:15},()=>first.retainLayout(chart,480,335))
assert.throws(()=>first.retainLayout(chart,480,335),{code:"E_LAYOUT_LIMIT"})
held.destroy();held.destroy()
assert.equal(held.report().closed,true)
assert.equal(held.scene,null)
assert.throws(()=>held.layout(620,455),{code:"E_LAYOUT_HANDLE"})
const latest=first.retainLayout(chart,480,335)
first.destroy()
assert.ok([...copies,latest].every(c=>c.report().closed))
assert.throws(()=>latest.layout(620,455),{code:"E_LAYOUT_HANDLE"})
assert.throws(()=>first.retainLayout(chart,480,335),{code:"E_LAYOUT_HANDLE"})
assert.deepEqual(parallel.layout(620,455),control)
second.destroy()

const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:1280,height:880}})
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  const bundle=new URL(process.env.VIZ_TABLE_LAYOUT_URL||"target/viz/viz-lang-Studio.html",root)
  bundle.hash="envelope"
  await page.goto(bundle.href)
  await page.waitForFunction(()=>document.querySelector("#statusText")?.textContent.startsWith("Checked envelope"))
  const frame=()=>page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))))
  const receipt=async()=>{
    await frame()
    await page.click("#compute")
    const info=JSON.parse(await page.locator("#inspectBody section").filter({hasText:"Reference layout"}).locator("pre").innerText())
    await page.click("#closeInspector")
    return info
  }
  const initial=await receipt()
  await page.setViewportSize({width:1100,height:810})
  const resized=await receipt()
  assert.equal(initial.table_input_bytes,800_000)
  assert.ok(initial.setup_request_bytes<1_000)
  assert.equal(resized.setup_request_bytes,initial.setup_request_bytes)
  assert.equal(resized.table_input_bytes,initial.table_input_bytes)
  assert.ok(resized.resizes>initial.resizes)
  assert.ok(resized.resize_request_bytes<=100*resized.resizes)
  await page.fill("#editor",(await page.inputValue("#editor")).replace("2048","128"))
  await page.click("#run")
  await page.waitForFunction(()=>/Checked envelope.*128 retained/.test(document.getElementById("statusText").textContent))
  assert.ok((await receipt()).setup_request_bytes<initial.setup_request_bytes)
  assert.deepEqual(errors,[])
  console.log("Retained layout lifetime, exact geometry, viewport changes and transfer counters passed")
}finally{await browser.close()}
