import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const scratch=mkdtempSync(resolve("target/gauges-"))
const wasm=readFileSync(process.env.VIZ_WASM??"target/viz/viz.wasm")
const runtime=await createRuntime(wasm,{compute:"wasm"})
const request=JSON.parse(readFileSync("viz/examples/gauges.json"))
const source=readFileSync("viz/examples/gauges.viz","utf8")
const data=readFileSync("target/viz/gallery-data/tide_window.json")
const binary=process.env.VIZ_BIN&&resolve(process.env.VIZ_BIN)
const url=pathToFileURL(resolve("target/viz/viz-lang-Gauges.html")).href
const issues=[]
let browser

function equivalent(program,packet){
  const report=runtime.alignTime(program,packet)
  if(binary){
    writeFileSync(scratch+"/gauges.viz",program)
    writeFileSync(scratch+"/gauges.json",JSON.stringify(packet))
    const receipt=JSON.parse(execFileSync(binary,["align-time","gauges.viz","gauges.json"],{cwd:scratch}))
    assert.deepEqual(report,receipt)
  }
  return report
}

// Independent integral-minute oracle. A minute is covered if one adjacent,
// non-missing pair straddles the full minute. Empty intervals contribute zero.
function mask(rows){
  const supported=new Set()
  for(let i=1;i<rows.length;i++){
    const [from,a]=rows[i-1],[to,b]=rows[i]
    if(a!==null&&b!==null)for(let minute=from;minute<to;minute++)supported.add(minute)
  }
  return supported
}
function compare(packet){
  const {interval:[a,b]}=packet
  const report=equivalent(source,packet)
  const sets=["left","right"].map(side=>{
    const {budget,rows}=packet[side],data=report[side]
    const selected=rows.filter(([time])=>time>=a&&time<=b)
    assert.equal(data.observed_samples,selected.filter(([,y])=>y!==null).length)
    assert.equal(data.gap_slots,selected.filter(([,y])=>y===null).length)
    assert.equal(data.display_budget,budget)
    assert.ok(data.display.length<=budget)
    for(const entry of data.display){
      assert.deepEqual(rows[entry.ordinal],[entry.time,entry.value])
      assert.ok(entry.time>=a&&entry.time<=b)
    }
    const support=[...mask(rows)].filter(t=>a<=t&&t<b)
    assert.equal(data.observed_duration,support.length)
    return support
  })
  const shared=sets[0].filter(t=>sets[1].includes(t))
  assert.equal(report.shared_observed_duration,shared.length)
  const runs=[]
  for(const t of shared){
    if(runs.at(-1)?.[1]===t)runs.at(-1)[1]++
    else runs.push([t,t+1])
  }
  assert.deepEqual(report.shared_runs,runs)
  assert.equal(report.shared_elapsed_duration,b-a)
  return report
}

async function exercise(width){
  const phone=width<500
  const page=await browser.newPage({viewport:{width,height:875},hasTouch:phone,isMobile:phone,acceptDownloads:true})
  const control=suffix=>page.locator("#gauges"+suffix)
  const press=async locator=>phone?locator.tap():locator.press("Enter")
  const ready=()=>page.locator('#gaugesStudy[data-ready="true"]').waitFor()
  const read=async suffix=>(await control(suffix).textContent()).trim()
  const noScroll=()=>page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth)
  const slider=(chart,endpoint)=>page.locator("#"+chart+'Plot [data-guide-brush="'+endpoint+'"]')
  const bothMasks=Object.values({left:request.left,right:request.right}).map(({rows})=>mask(rows))
  const checkBrush=async(from,to)=>{
    await ready()
    for(const chart of ["jetty","lagoon"]){
      for(const [endpoint,value] of [["start",from],["end",to]]){
        const control=slider(chart,endpoint)
        assert.equal(await control.getAttribute("role"),"slider")
        assert.equal(await control.getAttribute("aria-valuenow"),String(value))
      }
    }
    const href=new URL(await control("Replay").evaluate(link=>link.href))
    assert.deepEqual([href.searchParams.get("from"),href.searchParams.get("to")],[String(from),String(to)])
    const observed=[...bothMasks[0]].filter(minute=>minute>=from&&minute<to&&bothMasks[1].has(minute)).length
    assert.equal(await read("Shared"),String(observed))
    assert.match(await read("Elapsed"),new RegExp((to-from)+" min"))
  }
  async function dragEnd(minutes){
    const a=slider("jetty","start"),b=slider("jetty","end")
    await b.scrollIntoViewIfNeeded()
    const left=await a.boundingBox(),right=await b.boundingBox()
    assert.ok(left&&right&&right.x>left.x)
    const x=right.x+right.width/2,y=right.y+right.height/2
    const dx=(x-left.x-left.width/2)*minutes/
      (Number(await b.getAttribute("aria-valuenow"))-Number(await a.getAttribute("aria-valuenow")))
    if(phone){
      const touch=await page.context().newCDPSession(page)
      try{
        await touch.send("Input.dispatchTouchEvent",{type:"touchStart",touchPoints:[{x,y}]})
        await touch.send("Input.dispatchTouchEvent",{type:"touchMove",touchPoints:[{x:x+dx,y}]})
        await touch.send("Input.dispatchTouchEvent",{type:"touchEnd",touchPoints:[]})
      }finally{await touch.detach()}
    }else{
      await page.mouse.move(x,y)
      await page.mouse.down()
      await page.mouse.move(x+dx,y,{steps:4})
      await page.mouse.up()
    }
  }
  page.on("pageerror",error=>issues.push(error.message))
  page.on("request",r=>{if(/^https?:/.test(r.url()))issues.push(r.url())})
  page.setDefaultTimeout(60_000)
  await page.addInitScript(()=>{
    window.gaugeDevices=[]
    window.gaugeMaps=0
    const request=GPUAdapter.prototype.requestDevice
    GPUAdapter.prototype.requestDevice=async function(...args){
      const device=await request.apply(this,args)
      window.gaugeDevices.push(device)
      return device
    }
    const map=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(...args){window.gaugeMaps++;return map.apply(this,args)}
  })
  try{
    await page.goto(url)
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    await ready()
    assert.equal(await read("Shared"),"17")
    assert.match(await read("Elapsed"),/40 min/)
    assert.ok(await noScroll())
    for(const name of ["jetty","lagoon"]){
      const plot=page.locator("#"+name+"Plot")
      assert.ok(await plot.locator("canvas:first-child").evaluate(el=>!!el.getContext("webgpu")))
      await plot.locator("canvas[role=img]").waitFor()
    }
    if(process.env.VIZ_GAUGE_CAPTURE)await page.screenshot({path:"target/gauges-"+width+".png",fullPage:true})
    await checkBrush(20,60)
    const initialReadings=await page.locator("#gaugesReadings").textContent()
    const startHandle=slider("lagoon","start")
    await startHandle.press("ArrowRight")
    await checkBrush(21,60)
    assert.equal(await startHandle.evaluate(el=>el===document.activeElement),true)
    await dragEnd(5)
    await checkBrush(21,65)
    assert.equal(await slider("jetty","end").evaluate(el=>el===document.activeElement),true)
    assert.equal(await page.locator("#gaugesReadings").textContent(),initialReadings)
    await slider("lagoon","start").press("Home")
    await checkBrush(0,65)
    await slider("jetty","end").press("End")
    await checkBrush(0,90)
    assert.equal(await page.inputValue("#gaugesStart"),"06:30")
    assert.equal(await page.inputValue("#gaugesEnd"),"08:00")
    assert.ok(await noScroll())
    const jumps=page.locator("#gaugesIntervals button")
    assert.equal(await jumps.count(),2)
    await press(jumps.first())
    await ready()
    assert.equal(await read("Shared"),"29")
    assert.equal(await jumps.first().getAttribute("aria-pressed"),"true")
    assert.equal(await read("Clock"),"06:30")
    await press(page.locator('[data-window="40,44"]'))
    await ready()
    assert.equal(await read("Shared"),"0")
    assert.match(await read("Explanation"),/No stretch/)
    await control("At").press("Home")
    await press(control("Next"))
    assert.equal(await read("Clock"),"06:31")
    await press(control("Next"))
    assert.match(await page.textContent("#lagoonReading"),/No scheduled sample/)
    const go=async n=>control("At").evaluate((el,value)=>{
      el.value=value
      el.dispatchEvent(new Event("input",{bubbles:true}))
    },n)
    await go(40)
    assert.equal(await read("Clock"),"07:10")
    for(const label of ["jetty","lagoon"])assert.match(await page.textContent("#"+label+"Reading"),/Gauge offline/)
    await press(page.locator('[data-window="0,90"]'))
    await ready()
    assert.equal(await read("Shared"),"67")
    await page.locator("#jettyBudget").selectOption("12")
    await ready()
    await page.locator("#lagoonBudget").selectOption("47")
    await ready()
    assert.equal(await read("Shared"),"67")
    assert.equal(await read("Clock"),"07:10")
    await go(50)
    assert.match(await page.textContent("#lagoonReading"),/offline/)
    await go(90)
    assert.ok(await control("Next").isDisabled())
    for(const side of ["jetty","lagoon"])assert.match(await page.textContent("#"+side+"Reading"),/on plot/)
    const replay=await control("Replay").evaluate(link=>link.href)
    await page.goto(replay)
    await ready()
    assert.equal(await read("Clock"),"08:00")
    assert.equal(await read("Shared"),"67")
    assert.equal(await page.inputValue("#jettyBudget"),"12")
    const firstCanvas=page.locator("#jettyPlot canvas[role=img]")
    await firstCanvas.press("ArrowRight")
    await firstCanvas.press("Enter")
    assert.equal(await read("Clock"),"06:30")
    await firstCanvas.press("Escape")
    assert.equal(await read("Clock"),"—")
    await control("Start").fill("07:50")
    await control("End").fill("07:20")
    await control("End").dispatchEvent("change")
    await control("Error").waitFor()
    await checkBrush(0,90)
    await slider("jetty","start").press("ArrowRight")
    await checkBrush(1,90)
    assert.ok(await control("Error").isHidden())
    assert.equal(await page.inputValue("#gaugesStart"),"06:31")
    assert.ok(await control("Apply").isDisabled())
    // A typed time stays pending, even across a plot limit redraw, until
    // Enter or Apply submits the pair.
    await control("Start").fill("06:40")
    assert.ok(await control("Apply").isEnabled())
    await page.locator("#jettyBudget").selectOption("48")
    await checkBrush(1,90)
    assert.equal(await page.inputValue("#gaugesStart"),"06:40")
    await (phone?control("Apply").tap():control("Start").press("Enter"))
    await checkBrush(10,90)
    assert.ok(await control("Apply").isDisabled())
    assert.ok(await noScroll())
    await press(page.locator('[data-window="40,44"]'))
    await ready()
    assert.equal(await read("Shared"),"0")
    assert.ok(await control("Error").isHidden())
    if(!phone){
      await press(page.locator("details").filter({hasText:"Inspect or replay"}).locator("summary"))
      const download=async (button,name)=>{
        const pending=page.waitForEvent("download")
        await press(control(button))
        const file=await pending
        assert.equal(file.suggestedFilename(),name)
        const value=readFileSync(await file.path(),"utf8")
        await file.delete()
        return value
      }
      const code=await download("Source","gauges.viz")
      const input=JSON.parse(await download("Data","gauges.json"))
      const result=JSON.parse(await download("Report","coverage.json"))
      assert.deepEqual(result,equivalent(code,input))
      assert.deepEqual(input.interval,[40,44])
      for(const item of [input.left,input.right]){
        const spec=runtime.compiler.fields(code,item.chart)
        for(const [i,property] of ["start","end"].entries())
          assert.equal(spec.find(f=>f.id==="interaction/guide/0/"+property).value,input.interval[i])
      }
      assert.equal([...code.matchAll(/interact brush "Interval" step 1(?:\.0)?;/g)].length,2)
      await slider("lagoon","end").press("ArrowRight")
      await checkBrush(40,45)
      const brushedSource=await download("Source","gauges.viz")
      const brushedInput=JSON.parse(await download("Data","gauges.json"))
      assert.deepEqual(brushedInput.interval,[40,45])
      for(const item of [brushedInput.left,brushedInput.right]){
        const fields=runtime.compiler.fields(brushedSource,item.chart)
        assert.equal(fields.find(field=>field.id==="interaction/guide/0/end").value,45)
      }
      assert.deepEqual(equivalent(brushedSource,brushedInput).interval,[40,45])
      const brushedLink=await control("Replay").evaluate(link=>link.href)
      await page.goto(brushedLink)
      await checkBrush(40,45)
      await page.goto(url+"?from=20&from=40&to=90&minute=99")
      await ready()
      await control("Error").waitFor()
      assert.equal(await read("Shared"),"17")
    }
    assert.equal(await page.evaluate(()=>window.gaugeMaps),0)
    await page.evaluate(()=>window.gaugeDevices[0].destroy())
    for(const name of ["jetty","lagoon"]){
      await page.locator("#"+name+"Plot [data-webgpu-error]").waitFor()
      assert.equal(await page.locator("#"+name+"Plot canvas").count(),0)
    }
    assert.ok(await control("At").isDisabled())
    assert.equal(await control("Study").getAttribute("aria-busy"),"false")
  }finally{await page.close()}
}
try{
  for(const [minute,value] of JSON.parse(data))assert.deepEqual(request.left.rows[minute],[minute,value])
  function tide(minute){
    const i=23400+minute*60,hour=i/3600
    return Math.fround(1.6+.94*Math.sin((hour-2)*Math.PI*2/12.42)+.19*Math.sin((hour+1)*Math.PI/12)+.028*Math.sin(.031*i))
  }
  for(const [t,y] of request.left.rows)
    assert.equal(y,t>=30&&t<45?null:tide(t))
  for(const [t,y] of request.right.rows)
    assert.equal(y,t>=40&&t<52?null:Math.fround(1.6+.86*(tide(t-7)-1.6)+.04*Math.sin(t/4)))
  assert.equal(compare(request).shared_observed_duration,17)
  for(const interval of [[0,90],[40,44],[23,42],[21,59],[0,0]]){
    const full=compare({...request,interval})
    const reduced=compare({...request,interval,left:{...request.left,budget:12},right:{...request.right,budget:12}})
    assert.equal(full.shared_observed_duration,reduced.shared_observed_duration)
  }
  assert.throws(()=>runtime.alignTime(source,{...request,right:{...request.right,clock:"independent"}}),
    {code:"E_TIME_ALIGNMENT"})
  assert.throws(()=>runtime.alignTime(source,{...request,interval:[0,91]}),{code:"E_TIME_ALIGNMENT"})
  browser=await launchChrome()
  for(const width of [1320,320])await exercise(width)
  assert.deepEqual(issues,[])
  console.log("Gauges passed independent interval oracle, gap and budget checks, source replay, keyboard, mouse and touch brush, and device loss")
}finally{
  await browser?.close()
  runtime.destroy()
  rmSync(scratch,{force:true,recursive:true})
}
