// Exercise the checked compiler, Wasm layout and reusable WebGPU view together.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath} from "node:url"
import {launchChrome} from "./chrome.mjs"

const browser=await launchChrome()
const origin="https://interaction.viz.test/"
const wasm=process.env.VIZ_INTERACTION_WASM?resolve(process.env.VIZ_INTERACTION_WASM):
  fileURLToPath(new URL("../../target/viz/viz.wasm",import.meta.url))
const modules=["engine.js","view.js","interaction.js","dot-motion.js","palettes.js"]
const files=Object.fromEntries(modules.map(file=>[file,readFileSync(new URL("../web/"+file,import.meta.url))]))
const html='<!doctype html><meta name="viewport" content="width=device-width, initial-scale=1">'+
  '<style>body{margin:0;min-height:170vh}main{width:340px;max-width:100%;height:320px;margin:12px auto}</style><main></main>'
const source=`pub chart observed(x:f64, a:f64, b:f64) {
  title "Checked motion";
  axes "Time", "Signal";
  missing gap;
  interact select;
  callout "Second channel low" at mark(1, 2);
  callout "Pinned sample" at selection;
  animate selection 1500 ms smoothstep;
  line(x,a) as "First channel";
  line(x,b) as "Second channel";
}`
const rows=[[0,1,20],[1,null,null],[2,18,5],[3,8,13]]
const first={series:0,index:0,value:[0,1,0]}
const second={series:1,index:2,value:[2,5,0]}
const third={series:1,index:3,value:[3,13,0]}

async function open(options={}){
  const page=await browser.newPage({viewport:{width:660,height:530},...options})
  const errors=[]
  page.setDefaultTimeout(45_000)
  page.on("pageerror",error=>errors.push(error.message))
  await page.route(origin+"**",route=>{
    const file=new URL(route.request().url()).pathname.slice(1)
    if(!file)return route.fulfill({contentType:"text/html",body:html})
    if(file==="viz.wasm")return route.fulfill({contentType:"application/wasm",path:wasm})
    if(!Object.hasOwn(files,file))return route.abort()
    return route.fulfill({contentType:"text/javascript",body:files[file]})
  })
  await page.goto(origin)
  await page.evaluate(async({source,rows})=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const runtime=await createRuntime(undefined,{compute:"wasm"})
    const root=document.querySelector("main")
    const counts={draws:0,layouts:0,easings:0,overlayPaints:0}
    const selections=[],inspections=[],errors=[],easings=[],graphics=[]
    let failEase=false,view,model
    try{
      model=await runtime.prepare(source,"observed",rows)
      const measured={...runtime,
        layout(...args){counts.layouts++;return runtime.layout(...args)},
        retainLayout(...args){
          counts.layouts++
          const held=runtime.retainLayout(...args)
          return {get scene(){return held.scene},
            layout(...size){counts.layouts++;return held.layout(...size)},
            report:held.report,destroy:held.destroy}
        },
        selectionEase(easing,t){
          counts.easings++
          easings.push({easing,t})
          if(failEase){failEase=false;throw Error("Injected checked easing failure")}
          return runtime.selectionEase(easing,t)
        },
      }
      view=await createView(root,measured,{
        onChange(){counts.draws++},onPick(hit){inspections.push(hit&&[hit.series,hit.index])},
        onSelect(mark){selections.push(mark)},onError(error){errors.push(error.message)},
      })
      const overlay=root.querySelector("canvas[tabindex]")
      const context=overlay.getContext("2d")
      for(const op of ["clearRect","fillText","lineTo","arc"]){
        const original=context[op].bind(context)
        context[op]=(...args)=>{
          if(op==="clearRect")counts.overlayPaints++
          else graphics.push([op,...args])
          return original(...args)
        }
      }
      view.update(model)
      await view.ready()
      const ticks=()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))
      await ticks()
      window.interactionTest={view,model,runtime,counts,selections,inspections,errors,easings,graphics,overlay,root,ticks,
        failNextEase(){failEase=true},
        point(series,index){
          const hit=view.scene.hits.find(hit=>hit.series===series&&hit.index===index)
          const box=overlay.getBoundingClientRect(),[w,h]=view.layoutSize
          return [box.left+hit.pos[0]*box.width/w,box.top+hit.pos[1]*box.height/h]
        }}
    }catch(error){
      view?.destroy()
      runtime.destroy()
      throw error
    }
  },{source,rows})
  return {page,errors,canvas:page.locator("main canvas[tabindex]")}
}

const pick=(page,series,index)=>page.evaluate(([s,i])=>interactionTest.point(s,i),[series,index])
const selected=page=>page.evaluate(()=>interactionTest.view.selectedMark)
const measures=page=>page.evaluate(()=>({...interactionTest.counts,animating:interactionTest.view.selectionAnimating}))
const settle=page=>page.waitForFunction(()=>!interactionTest.view.selectionAnimating)
const teardown=async page=>{
  await page.evaluate(()=>{
    interactionTest.view.destroy()
    interactionTest.runtime.destroy()
  })
  await page.close()
}
try{
  const {page,errors,canvas}=await open()
  const checked=await page.evaluate(async()=>{
    const {runtime,view,graphics}=interactionTest
    const evaluate=(e,t)=>runtime.selectionEase(e,t)
    const codes=[]
    for(const run of [
      ()=>runtime.compiler.check(`chart probe(x:f64,y:f64) {missing drop;interact select;line(x,y);}`),
      ()=>evaluate("linear",-.1),
    ]){
      try{run();codes.push(null)}catch(error){codes.push(error.code??error.message)}
    }
    return {smooth:[0,.25,.5,.75,1].map(t=>evaluate("smoothstep",t)),
      linear:[0,.25,.5,.75,1].map(t=>evaluate("linear",t)),codes,
      callouts:view.scene.callouts,hits:view.scene.hits.length,graphics}
  })
  assert.deepEqual(checked.smooth,[0,.15625,.5,.84375,1])
  assert.deepEqual(checked.linear,[0,.25,.5,.75,1])
  assert.equal(checked.codes[0],"E_INTERACTION")
  assert.equal(checked.codes[1],"E_INTERACTION")
  assert.equal(checked.hits,6)
  assert.equal(checked.callouts.length,1)
  const note=checked.callouts[0]
  assert.deepEqual([note.series,note.index,note.label],[1,2,"Second channel low"])
  assert.ok(checked.graphics.some(([op,text])=>op==="fillText"&&text===note.text))
  assert.ok(checked.graphics.some(([op,x,y])=>op==="lineTo"&&x===note.leader[0]&&y===note.leader[1]))
  assert.equal(await canvas.getAttribute("aria-keyshortcuts"),"Enter Space Escape")

  const point=await pick(page,1,2)
  await page.mouse.click(...point)
  assert.deepEqual(await selected(page),second)
  const pinned=page.locator("main [role=status]").last()
  assert.match(await pinned.textContent(),/Pinned observation.*Pinned sample.*Second channel low/s)
  await page.mouse.move(...await pick(page,0,0))
  assert.deepEqual(await selected(page),second,"hover leaves the pinned observation alone")
  assert.deepEqual(await page.evaluate(()=>interactionTest.inspections.at(-1)),[0,0])
  assert.deepEqual(await page.evaluate(()=>{
    const {view}=interactionTest
    const copy=view.selectedMark
    copy.value[0]=999
    return view.selectedMark
  }),second)
  assert.equal(await page.evaluate(()=>interactionTest.view.selectMark(1,1)),false,"a gap cannot be pinned")

  const before=await measures(page)
  await canvas.press("Space")
  assert.deepEqual(await selected(page),first)
  await page.waitForFunction(()=>{
    const {graphics,view}=interactionTest
    const xs=view.scene.hits.filter(hit=>hit.series===0&&hit.index===0||hit.series===1&&hit.index===2)
      .map(hit=>hit.pos[0]).sort((a,b)=>a-b)
    return graphics.some(([op,x,y,r])=>op==="arc"&&r===9&&x>xs[0]&&x<xs[1])
  })
  const moving=await measures(page)
  assert.equal(moving.animating,true)
  assert.equal(moving.draws,before.draws)
  assert.equal(moving.layouts,before.layouts)
  assert.ok(moving.overlayPaints>before.overlayPaints)
  assert.ok(moving.easings>before.easings)
  await page.emulateMedia({reducedMotion:"reduce"})
  await settle(page)
  const stopped=await measures(page)
  await page.evaluate(()=>interactionTest.ticks())
  assert.deepEqual(await measures(page),stopped)
  await canvas.press("ArrowRight")
  assert.deepEqual(await selected(page),first)
  await canvas.press("Enter")
  assert.deepEqual(await selected(page),{series:0,index:2,value:[2,18,0]})
  assert.equal((await measures(page)).easings,stopped.easings,"reduced motion skips animation")
  await canvas.press("Escape")
  assert.equal(await selected(page),null)

  await page.emulateMedia({reducedMotion:"no-preference"})
  const resize=await page.evaluate(()=>{
    const {view,root,counts}=interactionTest
    view.selectMark(0)
    view.selectMark(3,1)
    const active=view.selectionAnimating
    root.style.width="440px"
    return {active,layouts:counts.layouts,scene:view.scene.callouts[0].point}
  })
  assert.equal(resize.active,true)
  await page.waitForFunction(count=>interactionTest.counts.layouts>count,resize.layouts)
  assert.deepEqual(await selected(page),third)
  assert.equal((await measures(page)).animating,false)
  assert.notDeepEqual(await page.evaluate(()=>interactionTest.view.scene.callouts[0].point),resize.scene)

  const invalid=await page.evaluate(()=>{
    const {view,model}=interactionTest
    const bad={...model,interaction:{...model.interaction,
      callouts:[{label:"Never draw this",anchor:{kind:"mark",series:1,index:1}}]}}
    try{view.update(bad);return null}catch(error){return error.code}
  })
  assert.equal(invalid,"E_INTERACTION")
  assert.deepEqual(await selected(page),third,"an invalid update leaves the current scene and pin alone")
  await page.evaluate(()=>{
    interactionTest.failNextEase()
    interactionTest.view.selectMark(0)
  })
  await page.waitForFunction(()=>interactionTest.errors.includes("Injected checked easing failure"))
  assert.deepEqual(await selected(page),first)
  assert.equal((await measures(page)).animating,false)

  const linear=await page.evaluate(async({source,rows})=>{
    const {view,runtime,counts}=interactionTest
    const model=await runtime.prepare(source.replace("1500 ms smoothstep","400 ms linear"),"observed",rows)
    view.update(model)
    const reset=view.selectedMark
    view.selectMark(0)
    view.selectMark(3,1)
    return {reset,...counts}
  },{source,rows})
  assert.equal(linear.reset,null,"loading a new checked chart clears the previous pin")
  await settle(page)
  const completed=await measures(page)
  assert.deepEqual(await selected(page),third)
  assert.ok(completed.easings>linear.easings)
  assert.equal(completed.layouts,linear.layouts)
  assert.equal(completed.draws,linear.draws)
  const final=await page.evaluate(()=>{
    const {view,graphics,easings}=interactionTest
    const endpoint=view.scene.hits.find(hit=>hit.index===3&&hit.series===1).pos.slice(0,2)
    const halo=graphics.findLast(([op,x,y,r])=>op==="arc"&&r===9).slice(1,3)
    return {endpoint,halo,easing:easings.at(-1).easing}
  })
  assert.deepEqual(final.halo,final.endpoint)
  assert.equal(final.easing,"linear")

  const rekeyed=await page.evaluate(async source=>{
    const {view,runtime,selections,counts}=interactionTest
    const code=source.replace("observed(x:f64","observed(specimen:i64, x:f64")
      .replace("interact select;","interact select by specimen;")
      .replace('callout "Second channel low" at mark(1, 2);',"")
    const make=rows=>runtime.prepare(code,"observed",rows)
    const initial=await make([[10,0,1,20],[20,1,null,null],[30,2,18,5],[40,3,8,13]])
    const rows=[[40,3,8,13],[10,.5,12,12.5],[20,1,null,null],[30,2,18,5]]
    const changed=await make(rows)
    const key={column:"specimen",kind:"i64",value:"10"}
    view.update(initial)
    const keys=initial.selection_keys
    const gap=view.selectKey({...key,value:"20"},1)
    const wrongType=view.selectKey({...key,kind:"string"},1)
    const picked=view.selectKey(key,1)
    const previous=view.selectedMark
    const before=selections.length
    view.update(changed)
    interactionTest.keyed={make,rows,key}
    return {keys,gap,wrongType,picked,previous,next:view.selectedMark,notice:selections.at(-1),
      changes:selections.length-before,animating:view.selectionAnimating,...counts}
  },source)
  assert.deepEqual(rekeyed.keys,{column:"specimen",kind:"i64",values:["10","20","30","40"]})
  assert.equal(rekeyed.gap,false)
  assert.equal(rekeyed.wrongType,false)
  assert.equal(rekeyed.picked,true)
  const key={column:"specimen",kind:"i64",value:"10"}
  assert.deepEqual(rekeyed.previous,{index:0,series:1,value:[0,20,0],key})
  assert.deepEqual(rekeyed.next,{index:1,series:1,value:[.5,12.5,0],key})
  assert.deepEqual(rekeyed.notice,rekeyed.next)
  assert.equal(rekeyed.changes,1)
  assert.equal(rekeyed.animating,true)
  await page.waitForFunction(before=>interactionTest.counts.easings>before,rekeyed.easings)
  await page.emulateMedia({reducedMotion:"reduce"})
  await settle(page)
  const rekeyedFinal=await measures(page)
  assert.equal(rekeyedFinal.layouts,rekeyed.layouts)
  assert.equal(rekeyedFinal.draws,rekeyed.draws)
  const {endpoint,halo}=await page.evaluate(()=>{
    const {view,graphics}=interactionTest
    return {
      endpoint:view.scene.hits.find(hit=>hit.index===1&&hit.series===1).pos.slice(0,2),
      halo:graphics.findLast(([op,x,y,r])=>op==="arc"&&r===9).slice(1,3),
    }
  })
  assert.deepEqual(halo,endpoint)
  const repeat=await page.evaluate(async()=>{
    const {view,selections,keyed:{make,rows}}=interactionTest
    const unchanged=await make(rows)
    const filtered=await make(rows.filter(row=>row[0]!==10))
    const before=selections.length
    view.update(unchanged)
    const retained=view.selectedMark,notifications=selections.length-before
    view.update(filtered)
    return {retained,notifications,gone:view.selectedMark,last:selections.at(-1)}
  })
  assert.deepEqual(repeat.retained,rekeyed.next)
  assert.equal(repeat.notifications,0)
  assert.equal(repeat.gone,null)
  assert.equal(repeat.last,null)
  await page.emulateMedia({reducedMotion:"no-preference"})
  const movingDot=await page.evaluate(async()=>{
    const {view,runtime,overlay,selections,counts,graphics}=interactionTest
    const code=`pub chart positions(id:i64,x:f64,y:f64){
      missing gap;
      interact select by id;
      callout "Station" at selection;
      animate update 5000 ms linear;
      animate selection 1000 ms smoothstep;
      scatter(x,y);
    }`
    const make=rows=>runtime.prepare(code,"positions",rows)
    const start=await make([[1,0,0],[2,1,1],[3,2,2]])
    const end=await make([[3,2,2],[2,4,3],[1,0,0],[4,5,5]])
    interactionTest.scatter={start,end}
    view.update(start)
    const [x,y]=interactionTest.point(0,1)
    const old=view.scene.hits[1].pos.slice(0,2).map(Math.fround)
    view.update(end)
    // Clicking at the displayed location should still pin the observed key,
    // even though its destination is across the plot.
    for(const type of ["pointerdown","pointerup"])
      overlay.dispatchEvent(new PointerEvent(type,{pointerId:1,isPrimary:true,button:0,
        pointerType:"mouse",clientX:x,clientY:y}))
    const selected=view.selectedMark
    const pin=()=>graphics.findLast(([op,x,y,r])=>op==="arc"&&r===9)?.slice(1,3)
    const origin=pin(),target=view.scene.hits[1].pos.slice(0,2)
    const before={...counts,events:selections.length}
    const started=view.updateAnimating&&!view.selectionAnimating
    for(let i=0;i<20&&view.updateProgress===0;i++)await new Promise(resolve=>requestAnimationFrame(resolve))
    const weight=view.updateProgress,halo=pin()
    const expected=old.map((v,i)=>v+(target[i]-v)*weight)
    const after={...counts,events:selections.length}
    const interrupted={...end,selection_keys:{...end.selection_keys,values:["3","3","1","4"]}}
    let rejected
    try{view.update(interrupted)}catch(error){rejected=error.code}
    const preserved=view.updateAnimating&&view.model===end
    await view.png()
    return {selected,started,old,origin,target,before,after,weight,halo,expected,rejected,preserved,
      exported:pin(),finished:!view.updateAnimating&&view.updateProgress===1}
  })
  assert.equal(movingDot.started,true)
  assert.deepEqual(movingDot.selected,{key:{column:"id",kind:"i64",value:"2"},index:1,series:0,value:[4,3,0]})
  assert.deepEqual(movingDot.origin,movingDot.old)
  assert.notDeepEqual(movingDot.origin,movingDot.target)
  assert.ok(movingDot.weight>0&&movingDot.weight<1)
  assert.ok(movingDot.expected.every((v,i)=>Math.abs(v-movingDot.halo[i])<.001))
  for(const key of ["layouts","draws","events"])assert.equal(movingDot.after[key],movingDot.before[key])
  assert.equal(movingDot.rejected,"E_INTERACTION")
  assert.equal(movingDot.preserved,true)
  assert.equal(movingDot.finished,true)
  assert.deepEqual(movingDot.exported,movingDot.target)
  const cancelled=await page.evaluate(async()=>{
    const {view,counts,ticks,scatter}=interactionTest
    view.update(scatter.start)
    const started=view.updateAnimating
    view.clear()
    const before={...counts}
    await ticks()
    return {started,updating:view.updateAnimating,selection:view.selectedMark,before,after:counts}
  })
  assert.equal(cancelled.started,true)
  assert.equal(cancelled.updating,false)
  assert.equal(cancelled.selection,null)
  assert.deepEqual(cancelled.before,cancelled.after)
  await page.evaluate(()=>{
    const {view,model}=interactionTest
    view.update(model)
    view.selectMark(3,1)
  })

  const disposed=await page.evaluate(async()=>{
    const {view,root,counts,ticks}=interactionTest
    view.selectMark(0)
    const pending=view.selectionAnimating
    view.destroy()
    const before={...counts}
    await ticks()
    return {pending,after:counts,before,children:root.childElementCount,selected:view.selectedMark}
  })
  assert.equal(disposed.pending,true)
  assert.equal(disposed.children,0)
  assert.equal(disposed.selected,null)
  assert.deepEqual(disposed.after,disposed.before)
  assert.deepEqual(errors,[])
  await page.evaluate(()=>interactionTest.runtime.destroy())
  await page.close()

  const phone=await open({viewport:{width:390,height:620},isMobile:true,hasTouch:true})
  assert.equal(await phone.canvas.evaluate(el=>getComputedStyle(el).touchAction),"pan-y")
  await phone.page.touchscreen.tap(...await pick(phone.page,1,2))
  assert.deepEqual(await selected(phone.page),second)
  const other=await pick(phone.page,0,0)
  const touch=await phone.page.context().newCDPSession(phone.page)
  const dispatch=(type,x,y)=>touch.send("Input.dispatchTouchEvent",{type,touchPoints:x==null?[]:[{x,y}]})
  await dispatch("touchStart",...other)
  for(const delta of [12,32,62,100])await dispatch("touchMove",other[0],other[1]-delta)
  await dispatch("touchEnd")
  await phone.page.waitForFunction(()=>scrollY>0)
  assert.deepEqual(await selected(phone.page),second,"scrolling does not select the point under a finger")
  assert.deepEqual(phone.errors,[])
  await teardown(phone.page)
  console.log("Checked browser interactions passed across keyed updates, mouse, keyboard, touch, resize, motion preference and disposal")
}finally{await browser.close()}
