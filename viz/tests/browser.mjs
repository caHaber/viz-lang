// Run with npm --prefix viz test. This suite requires Chrome with a working
// WebGPU adapter. A missing adapter shows an error in the chart region.
import {buildStandalone} from "./build.mjs"
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {launchChrome} from "./chrome.mjs"
import {camera, createRuntime} from "../web/engine.js"
import {palettes} from "../web/palettes.js"

const root = new URL("../../", import.meta.url)
const wasm = new URL("target/viz/viz.wasm", root)
const build = new URL("target/viz/viz-lang-Plan.html", root)
const plan = build
// Test a fresh build from the current checkout.
buildStandalone()

// Exercise the public library independently of the example page.
const runtime = await createRuntime(readFileSync(wasm))
const profile = `pub chart profile(x: f64, z: f64) {
    missing gap;
    axes "East", "cm";
    rows |> mutate(cm = z * 100.0) |> line(x, cm) as "Height";
}`
const values = [{x:1,z:0.25},{x:2,z:null},{x:3,z:-0.5}]
const chart = runtime.bind(profile, "profile", values)
assert.deepEqual(chart.series[0].points, [[1,25,0],null,[3,-50,0]])
const gap = runtime.layout(chart, 500, 400)
assert.deepEqual(gap.hits.map(h => h.index), [0,2])
assert.equal(gap.triangles.length, 0, "missing sample must interrupt the stroke")
const complete = runtime.bind(profile, "profile", [[1,0.25],[2,0.125],[3,-0.5]])
assert.ok(runtime.layout(complete, 500, 400).triangles.length > 0)
assert.throws(() => runtime.bind(profile,"profile",[{x:1}]),
              e => e.code === "E_ROW" && e.details.row === 0 && e.message.includes("z"))
assert.throws(() => runtime.bind(profile,"profile",[[1,Infinity]]), {code:"E_ROW"})
const surface = runtime.bind("pub chart field(x:f64,y:f64){ missing gap;  surface(x,y,x-y) as \"Slope\"; }",
                             "field", [[1,1],[1,0],[0,1],[0,0]])
const mesh = runtime.layout(surface, 800, 480)
assert.equal(mesh.spatial, true)
assert.deepEqual(mesh.ranges, [[0,1],[0,1],[-1,1]])
assert.deepEqual(mesh.hits[1].value, [1,0,1])
assert.ok(mesh.triangles.length >= 24 && mesh.triangles.length % 12 === 0)
assert.ok(mesh.triangles.every(Number.isFinite))
const cam = camera(800,480,true,{yaw:0, pitch:0, zoom:1})
assert.deepEqual(cam.project([0,0,0]), [400,240,0])
assert.ok(cam.project([0,0,1])[1]<240 && cam.project([0,1,0])[2]>0)
console.log("Wasm runtime, typed rows, explicit gaps, mesh and camera passed")

// Take compositor output because Chrome may discard a presented WebGPU texture.
// Locate plotted pigments, excluding paper and axis text. Do not use pixel goldens.
async function pixels(page, theme, spatial=true) {
  const png = await page.locator("#graph").screenshot({animations:"disabled"})
  const result = await page.evaluate(async ({png,colors}) => {
    const bytes = Uint8Array.from(atob(png), c=>c.charCodeAt(0))
    const image = await createImageBitmap(new Blob([bytes], {type:"image/png"}))
    const {width,height}=image
    const pen = new OffscreenCanvas(width,height).getContext("2d")
    pen.drawImage(image,0,0)
    image.close()
    const pixels = pen.getImageData(0,0,width,height).data
    const bins = colors.map(hex => [1,3,5].map(i=>parseInt(hex.slice(i,i+2),16)))
    const counts = bins.map(()=>0)
    let sumX=0, sumY=0
    for(let i=0;i<pixels.length;i+=4) {
      const color=bins.findIndex(([r,g,b])=>Math.abs(r-pixels[i])<=3 &&
        Math.abs(g-pixels[i+1])<=3 && Math.abs(b-pixels[i+2])<=3)
      if (color<0) continue
      counts[color]++
      if (color===3) {sumX+=(i/4)%width;sumY+=Math.floor((i/4)/width)}
    }
    return {counts,width,height,x:sumX/counts[3],y:sumY/counts[3]}
  }, {png:png.toString("base64"), colors:palettes[theme]})
  const {width,height,counts}=result
  assert.ok(counts[6]>width*height*0.15, `${theme} paper missing: ${counts}`)
  if (spatial) {
    assert.ok(counts.slice(0,4).every(n=>n>40), `${theme} surface missing a band: ${counts}`)
  } else {
    assert.ok(counts[0]>width/4, `${theme} line is blank: ${counts}`)
  }
  return result
}

const pick = (group,id) => `[data-group="${group}"][data-option="${id}"]`
async function checkPlan(browser, url, {mobile=false, unavailable=false}={}) {
  const page = await browser.newPage({
    viewport:mobile ? {width:375,height:812} : {width:1440,height:978},
    hasTouch:mobile, isMobile:mobile, deviceScaleFactor:1, acceptDownloads:true,
  })
  page.setDefaultTimeout(8000)
  const errors=[]
  page.on("pageerror", e => errors.push(e.message))
  page.on("console", m => {
    if (m.type()==="error" || /GPUValidationError|validation error|uncaptured error/i.test(m.text()))
      errors.push(m.text().slice(0,500))
  })
  page.on("request", r => {
    if (/^https?:/.test(r.url())) errors.push("Unexpected external resource "+r.url())
  })
  if (unavailable) await page.addInitScript(() => {
    Object.defineProperty(navigator, "gpu", {value:undefined})
  })
  const graph=page.locator("#graph")
  const overlay=graph.locator('canvas[role="img"]')
  const expected="WebGPU"
  async function ready(){
    await page.locator("#graph[data-renderer]").waitFor()
    assert.equal(await graph.getAttribute("data-renderer"), expected)
    assert.equal(await graph.locator("canvas").first().evaluate(c=>!!c.getContext("webgpu")),true)
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),
              "page layout has horizontal overflow")
  }
  async function choose(selector) {
    const button=page.locator(selector)
    if(mobile) await button.tap()
    else await button.click()
    assert.equal(await button.getAttribute("aria-pressed"),"true",selector)
  }
  try {
    await page.goto(url.href)
    if(unavailable){
      await graph.locator("[data-webgpu-error]").waitFor()
      assert.equal(await graph.locator("canvas").count(),0)
      assert.equal(await graph.getAttribute("data-renderer"),null)
      assert.deepEqual(errors,[])
      return
    }
    await ready()
    const adapter=await page.evaluate(async ()=>
      (await navigator.gpu?.requestAdapter())?.info?.architecture)
    console.log(url.pathname.split("/").slice(-2).join("/"), mobile ? "mobile" : "desktop",
                await page.textContent("#plotInfo"), adapter || "")
    assert.match(await page.textContent("#plotInfo"), /41 samples/)
    await pixels(page,"coast",false)
    assert.equal(await page.getAttribute('[data-index="1"]',"aria-pressed"),"true")
    for (const [group,option] of Object.entries({data:"schema",transform:"verbs",gaps:"policy",interop:"cargo",review:"proof",next:"stats"}))
      assert.equal(await page.getAttribute(pick(group,option),"aria-pressed"),"true")
    assert.equal(await page.getAttribute('[data-dim="2"]',"aria-pressed"),"true")
    await choose('[data-dim="3"]')
    const syntax=[/\|> mutate/,/surface\(x, y, z \* 100/,/\.map\(/,/aes\(/]
    for(const [i,pattern] of syntax.entries()){
      await choose(`[data-index="${i}"]`)
      assert.match(await page.textContent("#example"), pattern)
      assert.equal(await page.textContent("#support"),i<2?"Runs in viz-lang":"Proposed syntax")
      assert.equal(await page.locator("#syntax [aria-pressed=true]").count(),1)
    }
    await choose('[data-index="1"]')
    await choose('[data-dim="3"]')
    const home=await pixels(page,"coast")
    await overlay.scrollIntoViewIfNeeded()
    const box=await overlay.boundingBox()
    const cx=box.x+box.width*0.5, cy=box.y+box.height*0.5
    await page.mouse.move(cx,cy)
    await page.mouse.down()
    await page.mouse.move(cx+90,cy+25,{steps:6})
    await page.mouse.up()
    const rotated=await pixels(page,"coast")
    const shift=p=>Math.hypot(p.x-home.x,p.y-home.y)
    assert.ok(shift(rotated)>5, "drag did not rotate the surface")
    await page.locator("#resetCamera").click()
    assert.ok(shift(await pixels(page,"coast"))<3, "reset did not restore the view")
    await overlay.press("Shift+ArrowRight")
    assert.match(await graph.locator("div:visible").textContent(), /Height[\s\S]*East[\s\S]*North/)
    await overlay.press("Escape")
    assert.equal(await graph.locator("div:visible").count(),0)
    for(const key of ["kiln","grove"]) {
      await choose(pick("palette",key))
      assert.equal(await page.evaluate(()=>document.documentElement.style.getPropertyValue("--primary")),
                   palettes[key][0])
      await pixels(page,key)
    }
    await choose('[data-dim="2"]')
    assert.match(await page.textContent("#plotInfo"), /41 samples/)
    assert.equal(await page.locator("#resetCamera").isVisible(),false)
    assert.match(await page.textContent("#example"), /line\(x, z \* 100/)
    await pixels(page,"grove",false)
    await overlay.press("ArrowRight")
    assert.match(await graph.locator("div:visible").textContent(), /Height[\s\S]*East[\s\S]*cm/)
    await choose('[data-index="3"]')
    const selections={data:"frame",transform:"vector",gaps:"strict",interop:"both",review:"proof",next:"spatial"}
    for(const [key,value] of Object.entries(selections)) await choose(pick(key,value))
    const note="Keep x, y, z explicit.\nΔ in cm."
    await page.fill("#notes",note)
    await page.reload()
    await ready()
    assert.equal(await page.inputValue("#notes"),note)
    assert.equal(await page.getAttribute('[data-dim="2"]',"aria-pressed"),"true")
    const pending = page.waitForEvent("download")
    await page.click("#save")
    const download = await pending
    assert.equal(download.suggestedFilename(),"viz-lang-choices.md")
    const brief=readFileSync(await download.path(),"utf8")
    await download.delete()
    for (const choice of ["Graphic layers","Botanical","Named data frames","Vector expressions",
                           "Stop and explain","Paired releases","Proved transforms","Scientific 3D"])
      assert.ok(brief.includes("— "+choice),"Missing choice: "+choice)
    assert.ok(brief.includes("Representative syntax (proposal)"))
    assert.ok(brief.includes(await page.textContent("#example")))
    assert.ok(brief.includes(note))
    await page.click("#clear")
    assert.equal(await page.inputValue("#notes"),note)
    assert.equal(await page.getAttribute('[data-index="1"]',"aria-pressed"),"true")
    assert.equal(await page.getAttribute('[data-dim="2"]',"aria-pressed"),"true")
    await pixels(page,"coast",false)
    await ready()
    assert.deepEqual(errors,[])
  } finally {
    if (errors.length) console.error(errors)
    await page.close()
  }
}

const browser = await launchChrome()
try {
  await checkPlan(browser,plan)
  await checkPlan(browser,build,{mobile:true})
  await checkPlan(browser,build,{unavailable:true})
} finally {
  await browser.close()
}
console.log("Plan interaction, rendering and design brief tests passed")
