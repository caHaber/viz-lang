import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"
import {launchChrome} from "./chrome.mjs"
import {atlasPlacementWorld,atlasSphereMetres,atlasSphereVisible,atlasPlacementFaces,checkAtlasPlacement,
  atlasPortablePlacement,atlasEmbeddedGlb,decodeAtlasGlb} from "../web/atlas-placement.js"

const manifest=fileURLToPath(new URL("../examples/atlas/data/placement.json",import.meta.url))
const asset=fileURLToPath(new URL("../examples/aircraft/research_aircraft.glb",import.meta.url))
const aircraft=readFileSync(asset)
const sample=JSON.parse(readFileSync(manifest,"utf8"))
const checked=checkAtlasPlacement(sample)
const portable=atlasPortablePlacement(checked,aircraft)
assert.deepEqual(checkAtlasPlacement(portable),checked)
assert.deepEqual(Buffer.from(atlasEmbeddedGlb(portable.glb_base64)),aircraft)
const close=(actual,expected)=>assert.ok(actual.every((n,i)=>Math.abs(n-expected[i])<1e-10),
  JSON.stringify({actual,expected}))
const reference={...checked,heading_deg:0,display_exaggeration:1,metres_per_model_unit:2,
  origin:{...checked.origin,lat_deg:0,lon_deg:0,height_m:100}}
const anchor=1+100/atlasSphereMetres,u=2/atlasSphereMetres
const axes=[[1,0,0],[0,1,0],[0,0,1]]
const standard=atlasPlacementWorld({...reference,model_axes:"gltf-y-up-z-forward"},axes)
close(standard.anchor,[anchor,0,0])
close(standard.points[0],[anchor,-u,0])
close(standard.points[1],[anchor+u,0,0])
close(standard.points[2],[anchor,0,u])
const authored=atlasPlacementWorld(reference,axes)
close(authored.points[0],[anchor,0,u])
close(authored.points[1],[anchor,-u,0])
close(authored.points[2],[anchor+u,0,0])
const rotated=atlasPlacementWorld({...reference,heading_deg:90,display_exaggeration:100},axes)
close(rotated.anchor,authored.anchor)
close(rotated.points[0],[anchor,u*100,0])

assert.equal(atlasSphereVisible([0,0,1+u]),true)
assert.equal(atlasSphereVisible([0,0,1-u]),false,"below-surface terrain must occlude a near-side point")
assert.equal(atlasSphereVisible([0,0,-1-u]),false,"a far-side point behind the sphere must be hidden")
assert.equal(atlasSphereVisible([1+u,0,-1]),true,"an extended point beyond the limb has no sphere in front")
const cameraAxes=[[1,0,0],[0,1,0],[0,0,1]]
const geometry={triangles:[[0,1,2],[0,1,3],[0,1,4]],colors:[1,2,3]}
const points=[[0,0,1+u],[u,0,1+u],[0,u,1+u],[0,u,1-u],[0,u,-1-u]]
assert.deepEqual(atlasPlacementFaces(geometry,points,cameraAxes,100,200,200).map(face=>face.color),[1])
for(const [value,message] of [
  [{...sample,frame:"OGC:CRS84"},/Earth display-sphere/],
  [{...sample,origin:{...sample.origin,height_policy:"above-terrain"}},/Terrain and ellipsoid datums/],
  [{...sample,origin:{...sample.origin,height_policy:"ellipsoidal"}},/Terrain and ellipsoid datums/],
  [{...sample,origin:{...sample.origin,lat_deg:90}},/strictly between the poles/],
  [{...sample,metres_per_model_unit:0},/positive metres/],
  [{...sample,model_axes:"unknown"},/right-handed model basis/],
])assert.throws(()=>checkAtlasPlacement(value),message)

const external=Buffer.from(JSON.stringify({asset:{version:"2.0"},images:[{uri:"https://example.invalid/texture.png"}]}))
const invalid=Buffer.alloc(20+external.length)
invalid.write("glTF")
invalid.writeUInt32LE(2,4)
invalid.writeUInt32LE(invalid.length,8)
invalid.writeUInt32LE(external.length,12)
invalid.writeUInt32LE(0x4e4f534a,16)
external.copy(invalid,20)
await assert.rejects(decodeAtlasGlb({decodeGltf:()=>assert.fail("external GLB reached the decoder")},invalid),/static, untextured/)

const url=process.env.VIZ_ATLAS_URL||new URL("../../target/viz/viz-lang-Atlas.html",import.meta.url).href
const browser=await launchChrome()
const problems=[]
async function open(cpu=false){
  const page=await browser.newPage({viewport:cpu?{width:390,height:844}:{width:1280,height:900},
    deviceScaleFactor:1,isMobile:cpu,hasTouch:cpu,acceptDownloads:true})
  page.on("pageerror",error=>problems.push(error.message))
  page.on("console",message=>{if(message.type()==="error")problems.push(message.text())})
  page.on("request",request=>{if(/^https?:/.test(request.url())&&url.startsWith("file:"))problems.push(request.url())})
  const where=new URL(url)
  where.hash="placement"
  if(cpu)await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(where.href)
  try{await page.waitForFunction(()=>window.vizAtlas?.runtime&&document.getElementById("loading").hidden,null,{timeout:60_000})}
  catch(error){if(problems.length)throw Error(problems.join("\n"),{cause:error});throw error}
  assert.equal(await page.evaluate(()=>vizAtlas.renderer.backend),cpu?"CPU":"WebGPU")
  assert.equal(await page.locator("#placement-controls").getAttribute("open"),"")
  return page
}
async function waitGeometry(page){
  try{await page.waitForFunction(()=>vizAtlas.placement?.drawn>0)}
  catch(error){
    const detail=[await page.textContent("#placement-status"),await page.textContent("#placement-visibility")].join(" ")
    throw Error("Placement did not draw. "+detail,{cause:error})
  }
}
const model=page=>page.evaluate(()=>vizAtlas.placement)
const painted=page=>page.evaluate(()=>{
  const canvas=document.getElementById("globe"),ctx=canvas.getContext("2d")
  const pixels=ctx.getImageData(0,0,canvas.width,canvas.height).data
  let color=0
  const pigments=["240,196,114","57,109,113","229,203,176","213,129,104","89,138,157","217,169,79"]
  const rgb=new Set(pigments.map(p=>p.split(",").map(Number).reduce((n,value)=>n*256+value,0)))
  for(let i=0;i<pixels.length;i+=4)if(pixels[i+3]===255&&rgb.has(pixels[i]*65536+pixels[i+1]*256+pixels[i+2]))color++
  return color
})

try{
  const page=await open()
  await waitGeometry(page)
  const start=await model(page)
  assert.match(await page.locator("#flight-instruments").getAttribute("href"),/instruments|viz-lang-Instruments\.html/)
  assert.equal(start.vertices,198)
  assert.equal(start.triangles,66)
  assert.ok(start.drawn>0)
  assert.equal(start.metadata.model_axes,"aircraft-z-up-x-forward")
  assert.ok(Math.abs(Math.hypot(...start.anchor)-(1+3200/atlasSphereMetres))<1e-12)
  assert.match(await page.textContent("#placement-info"),/Synthetic data.*3,200 m above sphere.*10,000×/s)
  assert.ok(await painted(page)>8,"placed triangle colors should be painted on the map overlay")
  await page.selectOption("#placement-scale","1")
  await page.waitForFunction(()=>/smaller than a pixel/.test(document.getElementById("placement-visibility").textContent))
  const physical=await model(page)
  assert.deepEqual(physical.anchor,start.anchor)
  assert.equal(physical.drawn,0)
  await page.selectOption("#placement-scale","10000")
  await waitGeometry(page)
  await page.uncheck("#placement-visible")
  await page.waitForFunction(()=>vizAtlas.placement.drawn===0)
  assert.match(await page.textContent("#placement-visibility"),/Geometry hidden/)
  assert.equal(await painted(page),0)
  await page.check("#placement-visible")
  await waitGeometry(page)
  await page.click("#projection")
  await page.waitForFunction(()=>vizAtlas.placement.drawn===0)
  assert.match(await page.textContent("#placement-visibility"),/Flat map shows the placement anchor/)
  await page.click("#placement-locate")
  await waitGeometry(page)
  await page.evaluate(()=>{
    const {lon_deg,lat_deg}=vizAtlas.placement.metadata.origin
    vizAtlas.map.center(lon_deg+180,-lat_deg,20)
    document.getElementById("grid").click()
  })
  await page.waitForFunction(()=>vizAtlas.placement.drawn===0)
  assert.match(await page.textContent("#placement-visibility"),/behind the sphere/)
  await page.click("#placement-locate")
  await waitGeometry(page)
  const pending=page.waitForEvent("download")
  await page.click("#placement-save")
  const download=await pending
  assert.equal(download.suggestedFilename(),"atlas-placement.json")
  const savedBytes=readFileSync(await download.path())
  const saved=JSON.parse(savedBytes.toString("utf8"))
  assert.deepEqual(saved,portable)
  await page.click("#placement-clear")
  assert.equal(await model(page),null)
  await page.locator("#placement-file").setInputFiles({name:download.suggestedFilename(),mimeType:"application/json",buffer:savedBytes})
  await waitGeometry(page)
  await download.delete()
  await page.locator("#placement-file").setInputFiles([manifest,asset])
  await page.waitForFunction(()=>/Local file/.test(document.getElementById("placement-info").textContent)&&
    document.getElementById("placement-status").textContent==="Checked placed model loaded.")
  const accepted=await model(page)
  assert.equal(new URL(page.url()).hash,"#local-file")
  await page.evaluate(()=>location.hash="#placement")
  await page.waitForFunction(()=>document.getElementById("placement-info").textContent.includes("Bundled example"))
  await page.evaluate(()=>location.hash="#local-file")
  await page.waitForFunction(()=>document.getElementById("placement-info").textContent.includes("Local file"))
  assert.deepEqual((await model(page)).metadata,accepted.metadata)
  await page.locator("#placement-file").setInputFiles({name:"terrain.json",mimeType:"application/json",
    buffer:Buffer.from(JSON.stringify({...portable,origin:{...sample.origin,height_policy:"above-terrain"}}))})
  await page.waitForFunction(()=>document.getElementById("placement-status").dataset.error==="true")
  assert.match(await page.textContent("#placement-status"),/Terrain and ellipsoid datums/)
  assert.deepEqual((await model(page)).metadata,accepted.metadata)
  await page.close()

  const mobile=await open(true)
  await waitGeometry(mobile)
  assert.equal(await mobile.locator("#placement-controls").getAttribute("open"),"")
  assert.ok(await painted(mobile)>0,"CPU basemap fallback must retain the placed model")
  assert.equal(await mobile.evaluate(()=>vizAtlas.renderer.photoSampling),"bilinear")
  assert.equal(await mobile.evaluate(()=>vizAtlas.renderer.materials().earth.logicalBytes),8*1024*1024)
  if(process.env.VIZ_STUDY_FIX_SHOTS)await mobile.locator(".canvas-wrap").screenshot({
    path:resolve(process.env.VIZ_STUDY_FIX_SHOTS,"atlas-placement-phone.png"),
  })
  await mobile.locator('[data-body="earth"]').tap()
  await mobile.waitForFunction(()=>vizAtlas.renderer.photoSampling==="nearest")
  assert.ok(await mobile.evaluate(()=>document.body.scrollWidth<=innerWidth))
  await mobile.close()
  assert.deepEqual(problems,[])
  console.log("Atlas GLB reference frame, height, visibility, offline round-trip and CPU fallback passed")
}finally{await browser.close()}
