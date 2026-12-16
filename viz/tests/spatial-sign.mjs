// Signed spatial bars and checked display titles in both browser backends.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {join} from "node:path"
import {pathToFileURL} from "node:url"
import {camera,createRuntime} from "../web/engine.js"
import {palettes} from "../web/palettes.js"
import {samples,standardExamples} from "../web/samples.js"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const dir=new URL("../../target/viz/",import.meta.url)
const wasm=process.env.VIZ_SPATIAL_WASM||new URL("viz.wasm",dir)
const url=process.env.VIZ_SPATIAL_STUDIO?pathToFileURL(process.env.VIZ_SPATIAL_STUDIO):new URL("viz-lang-Studio.html",dir)
const runtime=await createRuntime(readFileSync(wasm),{compute:"wasm"})
const products=samples.find(sample=>sample.name==="multiplication")
const radial=standardExamples(runtime.compiler.library()).find(sample=>sample.name==="std_columns")
const plots=[products,radial].map(sample=>{
  const chart=runtime.bind(sample.source,sample.definition?.name??sample.name,sample.rows)
  const scene=runtime.layout(chart,360,405)
  assert.deepEqual(scene.sign_bars,{negative:0,positive:3,zero:7})
  assert.ok(scene.labels.some(label=>label.text==="0"&&label.strong))
  assert.deepEqual(scene.hits.map(h=>[h.series,h.index,h.value]),
    chart.series[0].points.map((value,index)=>[0,index,value.map(x=>x===0?0:x)]))
  return {sample,scene}
})
for(const [file,name,title] of [
  ["normalize.viz","terrain","Normalized terrain"],
  ["atlas/orbits.viz","orbit_path","Lunar orbit path"],
]){
  const source=readFileSync(new URL("../examples/"+file,import.meta.url),"utf8")
  const exact=runtime.compiler.check(source)
  const old=runtime.compiler.check(source.replace('    title "'+title+'";\n',""))
  for(const [symbol,definition] of Object.entries(exact.definitions)){
    if(symbol===name)assert.notEqual(definition.id,old.definitions[symbol].id)
    else assert.equal(definition.id,old.definitions[symbol].id)
  }
  const fields=runtime.compiler.fields(source,name)
  assert.equal(fields.find(field=>field.id==="presentation/title").value,title)
}
runtime.destroy()

async function checkImage(page,name){
  const download=page.waitForEvent("download")
  await page.locator("#png").click()
  const file=await download
  assert.equal(file.suggestedFilename(),name+".png")
  const bytes=readFileSync(await file.path()).toString("base64")
  await file.delete()
  const {marks,legend}=await page.evaluate(async({bytes,pigments})=>{
    const image=await createImageBitmap(new Blob([Uint8Array.from(atob(bytes),c=>c.charCodeAt(0))]))
    const canvas=new OffscreenCanvas(image.width,image.height)
    const ctx=canvas.getContext("2d",{willReadFrequently:true})
    ctx.drawImage(image,0,0)
    image.close()
    const dpr=canvas.width/document.querySelector("#plot canvas").clientWidth
    function count(x,y,w,h,color){
      const pix=ctx.getImageData(x,y,w,h).data
      const rgb=[1,3,5].map(i=>Number.parseInt(color.slice(i,i+2),16))
      let count=0
      for(let i=0;i<pix.length;i+=4)
        if(rgb.every((expected,j)=>Math.abs(expected-pix[i+j])<=3))count++
      return count
    }
    return {
      legend:pigments.map(color=>count(0,Math.round(40*dpr),canvas.width,Math.round(10*dpr),color)),
      marks:pigments.map(color=>count(0,Math.ceil(64*dpr),canvas.width,canvas.height-Math.ceil(64*dpr),color)),
    }
  },{bytes,pigments:[palettes.coast[0],palettes.coast[7],palettes.coast[3]]})
  assert.ok(legend.every(n=>n>=80),name+" PNG legend pigments: "+legend)
  assert.ok(marks[0]>100&&marks[2]>100,name+" PNG sign pigments: "+marks)
}

const browser=await launchChrome()
try{
  const lanes=process.env.VIZ_SPATIAL_CPU_ONLY==="1"?[true]:[true,false]
  for(const mobile of lanes){
    const context=await browser.newContext({viewport:mobile?{width:390,height:844}:{width:1440,height:950},
      isMobile:mobile,hasTouch:mobile,deviceScaleFactor:1,acceptDownloads:true})
    try{
      const page=await context.newPage()
      const errors=[]
      page.on("pageerror",error=>errors.push(error.message))
      if(mobile)await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
      const open=async(name,definition=name)=>{
        const route=new URL(url);route.hash=name
        await page.goto(route.href)
        await page.waitForFunction(symbol=>{
          const status=document.getElementById("statusText")
          return document.getElementById("runStatus")?.classList.contains("error")||
            status?.textContent.startsWith("Checked "+symbol+" · ")
        },definition).catch(error=>{
          throw Error("Cannot open "+name+": "+errors.join(", "),{cause:error})
        })
        const status=await page.locator("#statusText").textContent()
        assert.ok(status.startsWith("Checked "+definition+" · "),name+": "+status)
        assert.equal(await page.locator("#plot").getAttribute("data-renderer"),mobile?"Canvas 2D":"WebGPU")
      }
      for(const {sample,scene} of plots){
        const definition=sample.definition?.name??sample.name
        await open(sample.name,definition)
        if(!mobile){
          const adapter=await webGpuAdapter(page)
          assert.ok(adapter,"A desktop WebGPU adapter is required")
          assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1","Software WebGPU must be explicitly enabled")
        }
        assert.deepEqual(await page.locator("#legend .single").allTextContents(),["Negative","Zero baseline","Positive"])
        assert.deepEqual(await page.locator("#legend .single i").evaluateAll(nodes=>
          nodes.map(el=>el.style.backgroundColor.replace(/\d+/g,v=>Number(v).toString(16).padStart(2,"0"))
            .replace(/^rgb\(|\)|, /g,"").toUpperCase())),[0,7,3].map(i=>palettes.coast[i].slice(1)))
        assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
        await checkImage(page,definition)
        const plot=page.locator("#plot canvas[tabindex]")
        const status=page.locator("#plot [role=status]")
        if(mobile){
          const [width,height]=await plot.evaluate(el=>[el.clientWidth,el.clientHeight])
          const lens=camera(width,height,true,{yaw:.72,pitch:.53,zoom:1})
          const hit=scene.hits.reduce((lowest,h)=>h.value[2]<lowest.value[2]?h:lowest)
          const [x,y]=lens.project(hit.pos)
          await plot.tap({position:{x,y}})
          assert.equal(await page.locator("#selection").innerText(),"Mark "+(hit.index+1))
        }else{
          await plot.press("Shift+ArrowRight")
          assert.equal(await page.locator("#selection").innerText(),"Mark 1")
        }
        assert.match(await status.textContent(),sample===products?/Product\s+-?[0-9]/:/Height\s+-?[0-9]/)
        if(process.env.VIZ_STUDY_FIX_SHOTS)await page.locator("#display").screenshot({
          path:join(process.env.VIZ_STUDY_FIX_SHOTS,sample.name+"-"+(mobile?"phone":"desktop")+".png")})
      }
      await open("normalize","terrain")
      assert.equal(await page.locator("#chartTitle").innerText(),"Normalized terrain")
      assert.equal(await page.locator("#legend .ramp").count(),1)
      await open("orbit_path")
      assert.equal(await page.locator("#chartTitle").innerText(),"Lunar orbit path")
      await page.locator("#plot canvas[tabindex]").press("Shift+ArrowRight")
      assert.equal(await page.locator("#selection").innerText(),"Mark 1")
      assert.match(await page.locator("#plot [role=status]").textContent(),/Z · km/)
      assert.deepEqual(errors,[])
    }finally{await context.close()}
  }
}finally{await browser.close()}
console.log("Spatial legend, exported sign pigments, stable hit indices and checked titles passed")
