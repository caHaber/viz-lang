import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const origin="https://guides.viz.test/"
const wasm=resolve(process.env.VIZ_GUIDE_WASM??"target/viz/viz.wasm")
const modules=["engine.js","view.js","interaction.js","dot-motion.js","palettes.js"]
const files=Object.fromEntries(modules.map(file=>[file,readFileSync(new URL("../web/"+file,import.meta.url))]))
const markup='<!doctype html><meta name="viewport" content="width=device-width, initial-scale=1">'+
  '<style>body{margin:0}main{height:315px;width:min(100%,720px)}</style><main></main>'
const guideSource=`  rule "Target" at y(6.0);
  region "Survey" at x(2.0, 5.0);
  region "Clipped band" at y(-100.0, 4.0);
  rule "Far outside" at y(10000.0);`
const source=`pub chart survey(x: f64, y: f64) {
  title "Coastal survey";
  axes "Distance", "Depth";
  units "km", "m";
  missing gap;
  interact select;
  callout "Fixed note" at mark(0, 1);
  callout "Pinned value" at selection;
  animate selection 200 ms smoothstep;
  ${guideSource}
  scatter(x,y) as "Sounding";
}`
const edgeSource=source.replace(guideSource,`  rule "Top edge" at y(8.0);
  rule "Start edge" at x(0.0);
  region "Subpixel strip" at x(-10.0, 0.000000000001);
  region "Touching only" at x(-10.0, 0.0);`)
const rows=[[0,2],[2,5],[3,8],[5,1],[7,7],[8,4]]
const browser=await launchChrome()

async function open(width,gpu=true){
  const mobile=width===320
  const page=await browser.newPage({
    viewport:{width,height:650},isMobile:mobile,hasTouch:mobile,reducedMotion:"no-preference",
  })
  page.setDefaultTimeout(35_000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  if(!gpu)await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.route(origin+"**",route=>{
    const file=new URL(route.request().url()).pathname.slice(1)
    if(!file)return route.fulfill({contentType:"text/html",body:markup})
    if(file==="viz.wasm")return route.fulfill({contentType:"application/wasm",path:wasm})
    if(!Object.hasOwn(files,file))return route.abort()
    return route.fulfill({contentType:"text/javascript",body:files[file]})
  })
  await page.goto(origin)
  return {page,errors}
}

try{
  for(const width of [720,320]){
    const {page,errors}=await open(width)
    try{
      const adapter=await webGpuAdapter(page)
      assert.ok(adapter,"Checked guide rendering requires WebGPU")
      if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
      await page.evaluate(async({source,guideSource,edgeSource,rows})=>{
        const {createRuntime}=await import("/engine.js")
        const {createView}=await import("/view.js")
        const runtime=await createRuntime(undefined,{compute:"wasm"})
        const counters={layouts:0,draws:0}
        const measured={...runtime,
          retainLayout(...args){counters.layouts++;return runtime.retainLayout(...args)},
        }
        const root=document.querySelector("main")
        const view=await createView(root,measured,{onChange:()=>counters.draws++})
        const overlay=root.querySelector("canvas[role=img]")
        const pen=overlay.getContext("2d")
        let labels=[],axisLabels=[],copy=false
        const fills=pen.fillText,clear=pen.clearRect,drawImage=CanvasRenderingContext2D.prototype.drawImage
        pen.clearRect=function(...args){labels=[];return clear.apply(this,args)}
        pen.fillText=function(text,x,y,...args){
          labels.push({text,x,y,width:this.measureText(text).width})
          return fills.call(this,text,x,y,...args)
        }
        CanvasRenderingContext2D.prototype.drawImage=function(bitmap,...args){
          if(bitmap===overlay)copy=true
          return drawImage.call(this,bitmap,...args)
        }
        const original=CanvasRenderingContext2D.prototype.fillText
        CanvasRenderingContext2D.prototype.fillText=function(text,x,y,...args){
          if(this.canvas.getAttribute("aria-hidden")==="true"){
            const width=Math.min(this.measureText(text).width,args[0]??Infinity)
            axisLabels.push([x,y-8,x+width,y+8])
          }
          return original.call(this,text,x,y,...args)
        }
        const edge={...runtime.bind(edgeSource,"survey",rows),domains:[[0,8],[0,8]]}
        const guided=runtime.bind(source,"survey",rows)
        const plain=runtime.bind(source.replace(guideSource,""),"survey",rows)
        view.update(guided)
        await view.ready()
        window.guidesTest={view,root,runtime,counters,guided,plain,overlay,
          labels:()=>labels,copied:()=>copy,edge,axisLabels:()=>axisLabels,clearAxes:()=>{axisLabels=[]}}
      },{source,guideSource,edgeSource,rows})
      const overlay=page.locator("canvas[role=img]")
      const description=await overlay.getAttribute("aria-description")
      assert.match(description,/Fixed note at series 1, observation 2/)
      assert.match(description,/Target rule · Depth \(m\) · at 6/)
      assert.match(description,/Survey region · Distance \(km\) · from 2 to 5/)
      assert.match(description,/Clipped band region .* from -100 to 4, partly clipped/)
      assert.match(description,/Far outside rule .* at 10000, outside the visible plot/)
      const statusCount=await page.getByRole("status").count()
      const checked=await page.evaluate(async()=>{
        const {view,root,counters,labels,copied}=guidesTest
        const before={...counters}
        const metadata=view.scene.guides
        view.selectMark(1)
        view.selectMark(2)
        await new Promise(requestAnimationFrame)
        const warm={...counters}
        const png=await view.png()
        const image=await createImageBitmap(png)
        const result={before,warm,metadata,labels:labels(),copied:copied(),png:[image.width,image.height,png.type],
          size:[root.clientWidth,root.clientHeight],points:view.scene.hits.length}
        image.close()
        return result
      })
      assert.deepEqual(checked.before,checked.warm,"warm pin animation must not rerun layout or geometry")
      assert.equal(checked.metadata[3].bounds,null)
      assert.equal(checked.metadata[2].clipped,true)
      assert.equal(checked.points,rows.length)
      assert.ok(checked.copied,"PNG must composite the guide-label overlay")
      assert.equal(checked.png[2],"image/png")
      assert.ok(checked.png[0]>=checked.size[0]&&checked.png[1]>checked.size[1])
      for(const name of ["Target","Survey","Clipped band","Fixed note","Pinned value"])
        assert.ok(checked.labels.some(label=>label.text===name),name+" should remain visible at "+width+"px")
      assert.ok(!checked.labels.some(label=>label.text==="Far outside"))
      const guides=checked.labels.filter(label=>["Target","Survey","Clipped band"].includes(label.text))
      const fixed=checked.labels.filter(label=>["Fixed note","Pinned value"].includes(label.text))
      for(const label of guides){
        const {x,y,width:textWidth}=label
        assert.ok(x>=0&&y>=0&&x+textWidth<=checked.size[0])
        for(const note of fixed){
          const left=note.x-note.width/2,right=note.x+note.width/2
          assert.ok(Math.abs(note.y-y)>=10||x+textWidth<=left||x>=right)
        }
      }

      await page.evaluate(async()=>{
        const {view,plain}=guidesTest
        view.update(plain,true)
        await view.ready()
      })
      assert.match(await overlay.getAttribute("aria-description"),/^Fixed note/)
      assert.doesNotMatch(await overlay.getAttribute("aria-description"),/Target|Survey region/)
      assert.equal(await page.getByRole("status").count(),statusCount)
      assert.equal(await page.evaluate(()=>guidesTest.view.scene.guides?.length??0),0)
      await page.evaluate(async()=>{
        const {view,guided,root}=guidesTest
        root.style.width="280px"
        view.update(guided,true)
        await view.ready()
      })
      await page.waitForFunction(()=>guidesTest.overlay.clientWidth===280)
      assert.match(await overlay.getAttribute("aria-description"),/Survey region/)

      const edge=await page.evaluate(async()=>{
        const {view,edge,root,labels,axisLabels,clearAxes}=guidesTest
        clearAxes()
        view.update(edge)
        await view.ready()
        const guides=view.scene.guides
        const notes=labels().filter(({text})=>["Top edge","Start edge"].includes(text))
        const tooltip=root.querySelector("div")
        // Force all four clamped positions to overlap a guide chip.
        Object.assign(tooltip.style,{boxSizing:"border-box",width:"260px",height:"305px",maxWidth:"none"})
        view.inspectMark(1)
        return {guides,notes,axes:axisLabels(),visible:tooltip.style.display==="block"}
      })
      assert.ok(edge.visible,"inspection remains visible even when every label candidate is crowded")
      assert.equal(edge.notes.length,2)
      assert.ok(edge.axes.length)
      for(const {x,y,width} of edge.notes){
        const chip=[x-7,y-10,x+width+8,y+10]
        for(const [l,t,r,b] of edge.axes)
          assert.ok(chip[2]<=l||chip[0]>=r||chip[3]<=t||chip[1]>=b,"guide chip obscured an axis label")
      }
      assert.equal(edge.guides[2].visibility,"below_resolution")
      assert.equal(edge.guides[2].clipped,true)
      assert.equal(edge.guides[2].bounds,null)
      assert.equal(edge.guides[3].visibility,"outside")
      const edgeDescription=await overlay.getAttribute("aria-description")
      assert.match(edgeDescription,/Subpixel strip region .* partly clipped, below display resolution/)
      assert.match(edgeDescription,/Touching only region .* outside the visible plot/)
      await overlay.press("ArrowRight")
      assert.equal(await page.locator("main > div").evaluate(el=>el.style.display),"block")
      await page.evaluate(()=>guidesTest.view.clear())
      for(const name of ["aria-label","aria-description","aria-keyshortcuts"])
        assert.equal(await overlay.getAttribute(name),null)
      assert.deepEqual(errors,[])
      await page.evaluate(()=>{guidesTest.view.destroy();guidesTest.runtime.destroy()})
    }finally{await page.close()}
  }

  const {page,errors}=await open(320,false)
  try{
    const error=await page.evaluate(async({source,rows})=>{
      const {createRuntime}=await import("/engine.js")
      const {createView}=await import("/view.js")
      const runtime=await createRuntime(undefined,{compute:"wasm"})
      try{
        const model=runtime.bind(source,"survey",rows)
        const view=await createView(document.querySelector("main"),runtime)
        view.update(model)
      }catch(error){return error.code}
      finally{runtime.destroy()}
    },{source,rows})
    assert.equal(error,"E_WEBGPU")
    await page.locator("[data-webgpu-error]").waitFor()
    assert.equal(await page.locator("canvas").count(),0)
    assert.deepEqual(errors,[])
  }finally{await page.close()}
  console.log("Checked guide overlays passed WebGPU, warm pin, resize, PNG and no-device tests")
}finally{await browser.close()}
