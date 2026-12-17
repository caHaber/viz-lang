import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const origin="https://guide-brush.viz.test/"
const wasm=resolve(process.env.VIZ_WASM??"target/viz/viz.wasm")
const markup=`<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
<style>body{margin:0}main{width:min(100%,720px);height:340px}</style><main></main>`
const source=`pub chart trace(x:f64,y:f64) {
  title "Checked interval";
  axes "Time", "Measurement";
  units "min", "m";
  missing gap;
  interact select;
  callout "Reading" at selection;
  region "Interval" at x(20.0,60.0);
  region "Survey" at x(70.0,80.0);
  interact brush "Interval" step 5.0;
  line(x,y);
}`
const rows=[[0,0],[20,1],[40,null],[60,3],[100,5]]
const pin={series:0,index:1,value:[20,1,0]}
const browser=await launchChrome()

async function open(width,gpu=true){
  const mobile=width===320
  const page=await browser.newPage({
    viewport:{width,height:660},isMobile:mobile,hasTouch:mobile,reducedMotion:"reduce",
  })
  const errors=[]
  page.setDefaultTimeout(35_000)
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(enabled=>{
    if(!enabled){
      Object.defineProperty(navigator,"gpu",{value:undefined})
      return
    }
    const map=GPUBuffer.prototype.mapAsync
    window.guideBrushMaps=0
    GPUBuffer.prototype.mapAsync=function(...args){
      guideBrushMaps++
      return map.apply(this,args)
    }
  },gpu)
  await page.route(origin+"**",route=>{
    const file=new URL(route.request().url()).pathname.slice(1)
    if(!file)return route.fulfill({contentType:"text/html",body:markup})
    if(file==="viz.wasm")return route.fulfill({contentType:"application/wasm",path:wasm})
    if(!/^[a-z-]+\.js$/.test(file))return route.abort()
    const asset=new URL("../web/"+file,import.meta.url)
    return route.fulfill({contentType:"text/javascript",body:readFileSync(asset)})
  })
  await page.goto(origin)
  return {page,errors}
}

async function mount(page,controlled=false){
  await page.evaluate(async({source,rows,controlled})=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const runtime=await createRuntime(undefined,{compute:"wasm"})
    const root=document.querySelector("main")
    const changes=[],failures=[]
    const options={onError:error=>failures.push(error.code??error.message)}
    if(controlled)options.onGuideBrush=proposal=>{changes.push(structuredClone(proposal))}
    const view=await createView(root,runtime,options)
    function load(code){
      view.update(runtime.bind(code,"trace",rows),true)
      return view.ready()
    }
    await load(source)
    const brush=runtime.layout(runtime.bind(source,"trace",rows),720,340).brush
    const promote=(field,value)=>{
      const descriptor=runtime.compiler.fields(source,"trace").find(d=>d.id===field)
      const proposal=runtime.compiler.preview(source,"trace",[{id:field,hash:descriptor.hash,value}])
      return load(proposal.source)
    }
    view.selectMark(1,0)
    window.brushTest={runtime,view,root,load,promote,changes,failures,brush}
  },{source,rows,controlled})
}
const endpoint=(page,key)=>page.locator('[data-guide-brush="'+key+'"]')
const state=page=>page.evaluate(()=>brushTest.view.guideBrush.range)
async function expectRange(page,start,end){
  for(const [key,value] of [["start",start],["end",end]])
    assert.equal(await endpoint(page,key).getAttribute("aria-valuenow"),String(value))
  assert.deepEqual(await state(page),[start,end])
}
async function position(page,key,target){
  const box=await endpoint(page,key).boundingBox()
  assert.ok(box&&box.width>=44&&box.height>=44,"Brush handles must be touch-sized")
  const delta=await page.evaluate(({key,target})=>{
    const {bounds,domain,range}=brushTest.view.guideBrush
    return (target-range[key==="start"?0:1])*(bounds[2]-bounds[0])/(domain[1]-domain[0])
  },{key,target})
  const x=box.x+box.width/2,y=box.y+box.height/2
  return {x,y,targetX:x+delta}
}

try{
  const {page:desktop,errors}=await open(1024)
  try{
    const adapter=await webGpuAdapter(desktop)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    await mount(desktop)
    const browserMath=await desktop.evaluate(()=>{
      const {runtime,brush}=brushTest
      const snap=(endpoint,value,receipt=brush)=>runtime.brushEndpoint(receipt,endpoint,value)
      const cases=[snap("start",37.5),snap("end",0),snap("start",100),snap("start",20)]
      const rejections=[]
      for(const [verb,value,receipt] of [
        ["start",-1,brush],["end",101,brush],["end",NaN,brush],["middle",30,brush],
        ["start",25,{...brush,limits:[[0,100],brush.limits[1]]}],
      ]){
        try{snap(verb,value,receipt);rejections.push(null)}catch(error){rejections.push(error.code??error.name)}
      }
      return {bounds:brush.bounds,limits:brush.limits,cases,rejections}
    })
    assert.deepEqual(browserMath.limits,[[0,55],[25,100]])
    // These values mirror the native BrushPlacement acceptance vectors.
    assert.deepEqual(browserMath.cases,[
      {range:[35,60],changed:true},{range:[20,25],changed:true},
      {range:[55,60],changed:true},{range:[20,60],changed:false},
    ])
    assert.ok(browserMath.rejections.every(Boolean))
    const signedZero=await desktop.evaluate(source=>{
      const {runtime}=brushTest
      const zero=source.replace("x(20.0,60.0)","x(-0.0,2.0)").replace("step 5.0","step 0.5")
      const model=runtime.bind(zero,"trace",[[-1,0],[0,1],[3,2]])
      const receipt=runtime.layout(model,320,340).brush
      const proposal=runtime.brushEndpoint(receipt,"start",0.125)
      return {authored:Object.is(receipt.range[0],-0),snapped:Object.is(proposal.range[0],-0),changed:proposal.changed}
    },source)
    assert.deepEqual(signedZero,{authored:true,snapped:true,changed:false})

    const start=endpoint(desktop,"start"),end=endpoint(desktop,"end")
    assert.equal(await start.getAttribute("role"),"slider")
    assert.equal(await end.getAttribute("role"),"slider")
    assert.equal(await start.getAttribute("aria-valuemin"),"0")
    assert.equal(await start.getAttribute("aria-valuemax"),"55")
    await expectRange(desktop,20,60)
    for(const [key,value] of [
      ["ArrowRight",25],["ArrowLeft",20],["ArrowUp",25],["ArrowDown",20],
      ["Home",0],["End",55],["PageDown",5],["PageUp",55],["Home",0],["Shift+ArrowRight",50],
    ]){
      await start.press(key)
      await expectRange(desktop,value,60)
      assert.ok(await start.evaluate(el=>document.activeElement===el),"focus must survive redraw")
    }
    await end.press("End")
    await expectRange(desktop,50,100)
    assert.deepEqual(await desktop.evaluate(()=>brushTest.view.selectedMark),pin)
    const beforeResize=await desktop.evaluate(()=>brushTest.view.guideBrush.bounds)
    await desktop.locator("main").evaluate(root=>{root.style.width="520px"})
    await desktop.waitForFunction(previous=>brushTest.view.guideBrush.bounds[2]!==previous[2],beforeResize)
    await expectRange(desktop,50,100)
    assert.ok(await end.evaluate(el=>document.activeElement===el),"focus must survive resize")

    // The display is a proposal until the caller explicitly edits source.
    const preserved=await desktop.evaluate(({source,rows})=>{
      const {view,runtime}=brushTest
      const declared=runtime.bind(source,"trace",rows)
      return {model:view.model.interaction.guides[0],declared:declared.interaction.guides[0],
        fresh:runtime.layout(declared,720,340).brush.range}
    },{source,rows})
    assert.deepEqual(preserved.model,preserved.declared)
    assert.deepEqual(preserved.fresh,[20,60])

    await desktop.evaluate(()=>brushTest.load(`pub chart trace(x:f64,y:f64) {
      missing gap; interact select; line(x,y);
    }`))
    assert.equal(await start.count(),0)
    assert.equal(await end.count(),0)
    await desktop.evaluate(source=>brushTest.load(source),source)
    assert.ok(await desktop.evaluate(()=>brushTest.view.selectMark(1,0)))
    await desktop.evaluate(()=>brushTest.promote("interaction/brush/label","Survey"))
    await expectRange(desktop,70,80)
    assert.equal(await desktop.evaluate(()=>brushTest.view.guideBrush.label),"Survey")
    assert.deepEqual(await desktop.evaluate(()=>brushTest.view.selectedMark),pin)
    // A kept view over changed observations is a new table, so the pin
    // clears even though the pinned row itself is unchanged.
    assert.equal(await desktop.evaluate(async({source,rows})=>{
      const {view,runtime}=brushTest
      view.update(runtime.bind(source,"trace",rows.map(([x,y],i)=>[x,i===3?4:y])),true)
      await view.ready()
      return view.selectedMark
    },{source,rows}),null)
    // A keyed pin survives the same promotion although the definition id changes.
    const keyed=await desktop.evaluate(async({source,rows})=>{
      const {view,runtime}=brushTest
      const code=source.replace("trace(x:f64,y:f64)","trace(id:i64,x:f64,y:f64)")
        .replace("interact select;","interact select by id;")
      const table=rows.map((row,i)=>[i+11,...row])
      const before=runtime.bind(code,"trace",table)
      view.update(before,true)
      await view.ready()
      view.selectMark(1,0)
      const field=runtime.compiler.fields(code,"trace").find(d=>d.id==="interaction/brush/label")
      const proposal=runtime.compiler.preview(code,"trace",[{id:field.id,hash:field.hash,value:"Survey"}])
      const after=runtime.bind(proposal.source,"trace",table)
      view.update(after,true)
      await view.ready()
      return {definitionChanged:before.execution.id!==after.execution.id,
        selected:view.selectedMark,range:view.guideBrush.range}
    },{source,rows})
    assert.deepEqual(keyed,{definitionChanged:true,range:[70,80],
      selected:{...pin,key:{column:"id",kind:"i64",value:"12"}}})
    // Arrow keys stalled beside a sibling region that holds the next tick.
    // Survey shares the fixed end 60, so start 25 is taken and is passed.
    await desktop.evaluate(source=>brushTest.load(source.replace("x(70.0,80.0)","x(25.0,60.0)")),source)
    await expectRange(desktop,20,60)
    await start.press("ArrowRight")
    await expectRange(desktop,30,60)
    await start.press("ArrowLeft")
    await expectRange(desktop,20,60)
    await desktop.evaluate(()=>brushTest.view.clear())
    assert.equal(await desktop.locator("[data-guide-brush]").count(),0)
    assert.ok(await desktop.evaluate(()=>brushTest.view.guideBrush==null))
    assert.equal(await desktop.evaluate(()=>guideBrushMaps),0)
    assert.deepEqual(errors,[])
  }finally{await desktop.close()}

  const {page:pointer,errors:pointerErrors}=await open(1024)
  try{
    await mount(pointer,true)
    const start=endpoint(pointer,"start")
    const p=await position(pointer,"start",36)
    await pointer.mouse.move(p.x,p.y)
    await pointer.mouse.down()
    await pointer.mouse.move(p.targetX,p.y,{steps:4})
    await pointer.keyboard.press("Escape")
    await pointer.mouse.up()
    await expectRange(pointer,20,60)
    assert.deepEqual(await pointer.evaluate(()=>brushTest.changes),[])
    assert.ok(await start.evaluate(el=>document.activeElement===el))

    await start.evaluate(el=>el.addEventListener("pointerdown",event=>{
      window.cancelGuidePointer=()=>el.dispatchEvent(new PointerEvent("pointercancel",{
        bubbles:true,pointerType:"mouse",pointerId:event.pointerId,isPrimary:true,
      }))
    },{once:true,capture:true}))
    await pointer.mouse.move(p.x,p.y)
    await pointer.mouse.down()
    await pointer.mouse.move(p.targetX,p.y,{steps:4})
    await pointer.evaluate(()=>window.cancelGuidePointer())
    await pointer.mouse.up()
    await expectRange(pointer,20,60)
    assert.deepEqual(await pointer.evaluate(()=>brushTest.changes),[])

    await pointer.mouse.move(p.x,p.y)
    await pointer.mouse.down()
    await pointer.mouse.move(p.targetX,p.y,{steps:4})
    await pointer.mouse.up()
    await pointer.waitForFunction(()=>brushTest.changes.length===1)
    assert.deepEqual(await pointer.evaluate(()=>brushTest.changes),[
      {range:[35,60],endpoint:"start",label:"Interval"},
    ])
    await expectRange(pointer,20,60)
    assert.deepEqual(await pointer.evaluate(()=>brushTest.view.selectedMark),pin)
    assert.equal(await pointer.evaluate(()=>guideBrushMaps),0)
    assert.deepEqual(pointerErrors,[])
  }finally{await pointer.close()}

  const {page:phone,errors:phoneErrors}=await open(320)
  try{
    await mount(phone)
    const touch=await phone.context().newCDPSession(phone)
    const p=await position(phone,"end",83)
    const point=(x,y)=>[{x,y,id:0}]
    await touch.send("Input.dispatchTouchEvent",{type:"touchStart",touchPoints:point(p.x,p.y)})
    await touch.send("Input.dispatchTouchEvent",{type:"touchMove",touchPoints:point(p.targetX,p.y)})
    await touch.send("Input.dispatchTouchEvent",{type:"touchEnd",touchPoints:[]})
    await expectRange(phone,20,85)
    assert.ok(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
    assert.deepEqual(await phone.evaluate(()=>brushTest.view.selectedMark),pin)
    assert.equal(await phone.evaluate(()=>guideBrushMaps),0)

    const p2=await position(phone,"start",35)
    await touch.send("Input.dispatchTouchEvent",{type:"touchStart",touchPoints:point(p2.x,p2.y)})
    await touch.send("Input.dispatchTouchEvent",{type:"touchMove",touchPoints:point(p2.targetX,p2.y)})
    await phone.evaluate(async()=>(await brushTest.runtime.device()).destroy())
    await phone.locator("main [data-webgpu-error]").waitFor()
    await touch.send("Input.dispatchTouchEvent",{type:"touchEnd",touchPoints:[]})
    assert.equal(await phone.locator("[data-guide-brush],main canvas").count(),0)
    assert.deepEqual(phoneErrors,[])
  }finally{await phone.close()}

  const {page:missing,errors:missingErrors}=await open(320,false)
  try{
    const error=await missing.evaluate(async()=>{
      const {createRuntime}=await import("/engine.js")
      const {createView}=await import("/view.js")
      const runtime=await createRuntime(undefined,{compute:"wasm"})
      try{await createView(document.querySelector("main"),runtime)}catch(error){return error.code}
      finally{runtime.destroy()}
    })
    assert.equal(error,"E_WEBGPU")
    await missing.locator("main [data-webgpu-error]").waitFor()
    assert.equal(await missing.locator("[data-guide-brush],main canvas").count(),0)
    assert.deepEqual(missingErrors,[])
  }finally{await missing.close()}
  console.log("Checked guide brush passed typed snap vectors, keyboard, pointer cancellation, touch, resize and WebGPU loss")
}finally{await browser.close()}
