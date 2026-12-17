// Opt-in full browser journey. Use current bundles and an explicitly selected
// WebGPU adapter. Keep just one page live at a time across the two viewports.
import assert from "node:assert/strict"
import {spawn} from "node:child_process"
import {readFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const server=spawn(process.execPath,[fileURLToPath(new URL("viz/serve.mjs",root))],{
  env:{...process.env,PORT:"0"},stdio:["ignore","pipe","inherit"],
})
let browser
const failures=[]
const selectedViewport=process.env.VIZ_GALLERY_VIEWPORT
const viewports={
  desktop:{viewport:{width:1366,height:900}},
  phone:{viewport:{width:390,height:844},hasTouch:true,isMobile:true},
}
const comparisons={compare:150,station_shift:24}
const studioAliases={normalize:"terrain",fixture_station:"station"}
const cardsSelector="a.hero, a.tile, a.chart-link"
const parse=url=>new URL(url)
const limits={timeout:Number(process.env.VIZ_GALLERY_TIMEOUT||60_000)}
const mounted=(page,selector)=>page.waitForSelector(selector,limits)

function listen(){
  return new Promise((resolve,reject)=>{
    const timeout=setTimeout(()=>reject(Error("Gallery server did not start")),10_000)
    server.once("error",error=>{clearTimeout(timeout);reject(error)})
    server.once("exit",code=>{clearTimeout(timeout);reject(Error("Gallery server exited "+code))})
    let output=""
    server.stdout.on("data",chunk=>{
      output+=chunk
      const match=output.match(/http:\/\/127\.0\.0\.1:\d+/)
      if(match){clearTimeout(timeout);resolve(match[0])}
    })
  })
}

async function verifyWidth(page,label){
  const size=await page.evaluate(()=>[innerWidth,document.documentElement.scrollWidth])
  assert.ok(size[1]<=size[0]+1,label+" overflows horizontally "+size.join(" → "))
}

const atlasBody={placement:"local"}

async function gpuCanvas(page,root){
  assert.ok(await page.locator(root+" canvas").first().evaluate(canvas=>!!canvas.getContext("webgpu")),
    root+" must use a WebGPU context")
}

async function verifyDestination(page,href){
  const {pathname,hash}=parse(href)
  const key=hash.slice(1)
  switch(pathname){
    case "/studio":
      if(comparisons[key]){
        await mounted(page,"#compareDialog[open] #compareLeftPlot canvas[role=img]")
        await mounted(page,"#compareDialog[open] #compareRightPlot canvas[role=img]")
        await page.waitForFunction(count=>document.querySelector("#compareCounts")?.textContent.includes(count+" matched keys"),comparisons[key],limits)
        assert.equal(await page.inputValue("#compareStudy"),key)
        const dialogFits=await page.locator("#compareDialog").evaluate(dialog=>dialog.scrollWidth<=dialog.clientWidth+1)
        assert.ok(dialogFits,"Comparison dialog overflows horizontally")
        return "Paired WebGPU"
      }
      await page.waitForFunction(name=>document.getElementById("statusText")?.textContent.startsWith("Checked "+name+" ·")&&
        document.getElementById("plot").dataset.renderer==="WebGPU"&&
        document.getElementById("counts").textContent.length>0,studioAliases[key]||key.replace(/^std_/,""),limits)
      await mounted(page,"#plot canvas[role=img]")
      assert.equal(parse(page.url()).hash,"#"+key)
      return "Studio WebGPU"
    case "/atlas":
      await page.waitForFunction(body=>window.vizAtlas?.state.body===body&&
        document.getElementById("loading").hidden&&window.vizAtlas.renderer.backend==="WebGPU",atlasBody[key]||key||"earth",limits)
      if(key==="match")await mounted(page,'#match-panel[data-ready="true"]')
      if(key==="placement")await page.waitForFunction(()=>vizAtlas.placement?.drawn>0,null,limits)
      if(key==="local")await page.waitForFunction(()=>vizAtlas.scene&&document.getElementById("feature-count").textContent==="08",null,limits)
      if(["orbit","launch"].includes(key)){
        assert.ok(await page.locator("#timeline").isVisible())
        assert.ok(await page.locator("#studio-study-links a:visible").count()>0)
      }
      return "Atlas WebGPU"
    case "/stream":
      await mounted(page,'#stream-status[data-mode="gpu"][data-ready="true"]')
      assert.match(await page.textContent("#stream-backend"),/WebGPU/)
      return "Stream WebGPU"
    case "/flow":
      await mounted(page,'#flowStage[data-backend="webgpu"][data-ready="true"]')
      assert.equal(await page.evaluate(()=>vizFlow.snapshot.field),key||"gyre")
      return "Flow WebGPU"
    case "/architecture":
      await mounted(page,'#architectureStudy[data-ready="true"][data-study="architecture'+(key?"-"+key:"")+'"]')
      await mounted(page,'#architecturePlot svg [role=button] .arch-box')
      await gpuCanvas(page,"#architecturePlot")
      return "Architecture WebGPU"
    case "/motion":
      await mounted(page,'#motionStudy[data-ready="true"]')
      await mounted(page,"#heightPlot canvas[role=img]")
      await mounted(page,"#airspeedPlot canvas[role=img]")
      await page.locator("#toHighest").click()
      assert.equal(await page.inputValue("#motionTime"),"9")
      await gpuCanvas(page,"#heightPlot")
      await gpuCanvas(page,"#airspeedPlot")
      return "Motion WebGPU"
    case "/buoys":
      await mounted(page,'#buoyStudy[data-ready="true"]')
      await gpuCanvas(page,"#buoyPlot")
      assert.equal(await page.getAttribute("#buoyStudy","data-station"),"N-04")
      await page.locator("#buoyNext").press("Enter")
      await mounted(page,'#buoyStudy[data-ready="true"]')
      assert.equal(await page.textContent("#buoyTime"),"09:00")
      assert.match(await page.textContent("#buoyTransition"),/row 2 to 5/)
      return "Buoy Watch WebGPU"
    case "/gauges":
      await mounted(page,'#gaugesStudy[data-ready="true"]')
      await gpuCanvas(page,"#jettyPlot")
      await gpuCanvas(page,"#lagoonPlot")
      return "Gauges WebGPU"
    case "/signal":
      await mounted(page,'#signalStudy[data-ready="true"]')
      await mounted(page,"#signalCurve canvas[role=img]")
      await mounted(page,"#signalAligned canvas[role=img]")
      assert.equal(await page.inputValue("#signalLag"),"8")
      await gpuCanvas(page,"#signalCurve")
      await gpuCanvas(page,"#signalAligned")
      return "Signal WebGPU"
    case "/volume":
      await mounted(page,'#volumeStage[data-backend="webgpu"][data-ready="true"]')
      assert.equal(await page.inputValue("#volumeDataset"),key.replace(/-surface$/,"")||"plume")
      if(key.endsWith("-surface")){
        await mounted(page,'#volumeStage[data-style="surface"][data-ready="true"]')
        assert.equal(await page.evaluate(()=>vizVolume.receipt()?.request.style),"surface")
        return "Volume WebGPU surface"
      }
      return "Volume WebGPU volume"
    case "/instruments":
      await mounted(page,'.workspace[data-ready="true"][data-scene="'+(key||"coastal")+'"]')
      assert.equal(await page.textContent("#backend"),"WebGPU")
      return "Instruments WebGPU"
    case "/proof":
      await mounted(page,'#renderer[data-renderer="WebGPU"]')
      await mounted(page,"#stage canvas[role=img]")
      assert.equal(await page.textContent("#title"),"Capped latency")
      assert.equal(await page.textContent("#summary"),"WebGPU · guarded i32")
      assert.match(await page.textContent("#evidence"),/Z3 proved the viz-lang contract for capped_ms/)
      await page.locator("#compare").press("Enter")
      await page.waitForFunction(()=>document.querySelector("#comparison").textContent.includes("match Wasm exactly"),null,limits)
      await gpuCanvas(page,"#stage")
      return "Proof WebGPU"
    default:
      throw Error("Unclassified gallery route "+pathname)
  }
}

function returnSelector(pathname){
  return {"/studio":"#galleryBack","/atlas":"#gallery","/stream":"#stream-gallery","/flow":"#flowGallery",
    "/volume":"#volumeGallery","/instruments":"#gallery","/motion":"#motionGallery","/buoys":"#buoyGallery","/gauges":"#gaugesGallery","/signal":"#signalGallery","/architecture":"#architectureGallery","/proof":"header a[href]"}[pathname]
}
async function verifiedReturn(page,href){
  const name=returnSelector(parse(href).pathname)
  const anchor=page.locator(name).first()
  assert.equal(await anchor.count(),1,"missing its Gallery return link")
  const path=await anchor.evaluate(link=>new URL(link.href).pathname)
  assert.ok(["/examples","/examples.html"].includes(path),"return link points to "+path)
  return anchor
}

async function traceCycle(page,origin,mobile){
  await page.goto(origin+"/examples",{waitUntil:"domcontentloaded"})
  await mounted(page,"#find")
  const entries=await page.locator(cardsSelector).evaluateAll(items=>items.map(a=>({
    title:a.querySelector("h2,h3")?.textContent,href:a.href,
  })))
  const catalogue=await page.request.get(origin+"/gallery.json")
  assert.ok(catalogue.ok())
  assert.equal(entries.length,(await catalogue.json()).examples.length)
  assert.ok(entries.length>=93)
  assert.equal(new Set(entries.map(item=>item.href)).size,entries.length)
  await verifyWidth(page,"Gallery")
  const targets={}
  // Keep Studio in one document while exercising its actual gallery hashes.
  const studyOrder=entries.slice().sort((a,b)=>parse(a.href).pathname.localeCompare(parse(b.href).pathname))
  for(const entry of studyOrder){
    if(process.env.VIZ_GALLERY_TRACE==="1")console.log((mobile?"phone ":"desktop ")+entry.title+" "+entry.href)
    try{
      await page.goto(entry.href,{waitUntil:"domcontentloaded"})
      const path=await verifyDestination(page,entry.href)
      targets[path]=(targets[path]||0)+1
      await verifiedReturn(page,entry.href)
      await verifyWidth(page,entry.title)
    }catch(error){
      const status=await page.locator("#statusText,#stream-status,#volumeStatus,#renderer,#flightStatus,#compareCounts")
        .evaluateAll(nodes=>nodes.map(node=>node.textContent.trim()).filter(Boolean).join(" / ")).catch(()=>"")
      failures.push(`${mobile?"phone":"desktop"} ${entry.title} ${parse(entry.href).pathname}${parse(entry.href).hash}: ${error.message.split("\n")[0]}${status?" ("+status+")":""}`)
      if(process.env.VIZ_GALLERY_TRACE==="1")console.error(failures.at(-1))
    }
  }
  const ready=Object.values(targets).reduce((n,count)=>n+count,0)
  console.log(JSON.stringify({viewport:mobile?"phone":"desktop",visited:entries.length,ready,loaded:targets}))
}

async function galleryHistory(page,origin){
  await page.goto(origin+"/examples")
  await mounted(page,"#find")
  await page.keyboard.press("/")
  assert.equal(await page.evaluate(()=>document.activeElement.id),"find")
  await page.fill("#find","iris")
  await page.selectOption("#topic","linked")
  assert.ok(await page.locator(cardsSelector).filter({visible:true}).count()>0)
  const snapshot=parse(page.url())
  assert.equal(snapshot.searchParams.get("q"),"iris")
  assert.equal(snapshot.searchParams.get("topic"),"linked")
  const link=page.locator('a[href="/studio#compare"]')
  await link.press("Enter")
  await verifyDestination(page,origin+"/studio#compare")
  const plotted=page.locator("#compareLeftPlot canvas[role=img]")
  await plotted.press("Home")
  await plotted.press("Enter")
  assert.equal(await page.textContent("#compareSelectionStatus"),"1 selected key · 1 paired")
  await page.goBack({waitUntil:"domcontentloaded"})
  await mounted(page,"#find")
  assert.equal(await page.inputValue("#find"),"iris")
  assert.equal(await page.inputValue("#topic"),"linked")
  assert.equal(page.url(),snapshot.href)
  await page.keyboard.press("Escape")
  const clear=page.getByRole("button",{name:"Clear",exact:true})
  if(await clear.isVisible())await clear.click()
  assert.equal(parse(page.url()).search,"")
}

async function draftAndBrush(page,origin,mobile){
  await page.goto(origin+"/studio#summary")
  await verifyDestination(page,origin+"/studio#summary")
  const editor=page.locator("#editor")
  const original=await editor.inputValue()
  const draft=original+"\n// gallery journey draft"
  await editor.fill(draft)
  async function navigate(name){
    if(mobile)await page.selectOption("#mobileMenu",name)
    else await page.locator('[data-sample="'+name+'"]').press("Enter")
    await verifyDestination(page,origin+"/studio#"+name)
  }
  await navigate("means")
  await navigate("summary")
  assert.equal(await editor.inputValue(),draft)
  await page.locator("#reset").press("Enter")
  assert.equal(await editor.inputValue(),original)
  await page.locator("#undo").press("Enter")
  assert.equal(await editor.inputValue(),draft)

  await navigate("braid")
  await page.locator("#fraction-toggle").press("Enter")
  await mounted(page,"#fraction-inspect:enabled")
  await page.locator("#fraction-half").press("Enter")
  await page.waitForFunction(()=>document.getElementById("selection").textContent==="Selection active",null,limits)
  const bin=page.locator("#fraction-bin")
  if(mobile){
    const rect=await bin.boundingBox()
    await bin.tap({position:{x:rect.width*.7,y:rect.height/2}})
  }else await bin.press("ArrowRight")
  assert.match(await page.textContent("#fraction-index"),/^Bin /)
  await page.locator("#fraction-close").press("Enter")
  assert.ok(await page.locator("#fraction-panel").isHidden())
  const gallery=await verifiedReturn(page,origin+"/studio#braid")
  await gallery.press("Enter")
  await page.waitForURL(origin+"/examples")
}

async function linkedAtlasJourney(page,origin,mobile){
  await page.goto(origin+"/atlas#orbit")
  await verifyDestination(page,origin+"/atlas#orbit")
  const atlasEvent=page.locator("#event")
  if(mobile)await atlasEvent.tap()
  else await atlasEvent.press("Enter")
  assert.equal(await page.evaluate(()=>vizAtlas.state.t),.5)
  const link=page.locator("#studio-lunar-range")
  assert.equal(parse(await link.evaluate(a=>a.href)).searchParams.get("t"),"0.5")
  await link.press("Enter")
  await verifyDestination(page,origin+"/studio#lunar_range")
  const back=page.locator("#toAtlas")
  await back.waitFor()
  assert.equal(parse(await back.evaluate(a=>a.href)).searchParams.get("t"),"0.5")
  await back.press("Enter")
  await verifyDestination(page,origin+"/atlas#orbit")
  assert.equal(await page.evaluate(()=>vizAtlas.state.t),.5)
  assert.equal(await page.evaluate(()=>vizAtlas.state.playing),false)

  await page.goto(origin+"/atlas#moon")
  await verifyDestination(page,origin+"/atlas#moon")
  await page.fill("#search","Aristarchus")
  await page.locator("#search").press("Enter")
  const study=page.locator("#lunar-study")
  assert.match(await study.textContent(),/Aristarchus/)
  const feature=parse(await study.evaluate(a=>a.href)).searchParams.get("feature")
  assert.ok(feature?.startsWith("usgs-"))
  await study.press("Enter")
  await verifyDestination(page,origin+"/studio#lunar_features")
  await page.waitForFunction(id=>document.querySelector("#lunarFeature")?.value===id,feature,limits)
  await page.locator("#lunarAtlas").press("Enter")
  await verifyDestination(page,origin+"/atlas#moon")
  assert.match(await page.textContent("#detail"),/Aristarchus/)
}

async function physicalJourney(page,origin,mobile){
  await page.goto(origin+"/flow#cell")
  await verifyDestination(page,origin+"/flow#cell")
  const overlay=page.locator("#flowOverlay")
  await overlay.scrollIntoViewIfNeeded()
  if(mobile){
    const rect=await overlay.boundingBox()
    await page.touchscreen.tap(rect.x+rect.width*.57,rect.y+rect.height*.54)
  }else{
    await overlay.press("ArrowLeft")
    await overlay.press("Enter")
  }
  await page.waitForFunction(()=>vizFlow.snapshot.tick===0&&vizFlow.snapshot.target,null,limits)
  const flowState=await page.evaluate(()=>vizFlow.snapshot)
  await page.locator("#flowStep").press("Enter")
  await page.waitForFunction(()=>vizFlow.snapshot.tick===1,null,limits)
  assert.notDeepEqual((await page.evaluate(()=>vizFlow.snapshot)).reference.point,flowState.reference.point)
  await (await verifiedReturn(page,origin+"/flow#cell")).press("Enter")
  await page.waitForURL(origin+"/examples")

  await page.goto(origin+"/instruments#basin")
  await verifyDestination(page,origin+"/instruments#basin")
  const position=await page.textContent("#trackPosition")
  if(mobile){
    const profile=page.locator("#profile")
    await profile.scrollIntoViewIfNeeded()
    const rect=await profile.boundingBox()
    await page.touchscreen.tap(rect.x+rect.width*.68,rect.y+rect.height*.55)
  }else await page.locator("#timeline").press("End")
  assert.notEqual(await page.textContent("#trackPosition"),position)
  await page.locator("#placedMesh").press("Enter")
  await verifyDestination(page,origin+"/atlas#placement")
  await page.locator("#flight-instruments").press("Enter")
  await verifyDestination(page,origin+"/instruments")
}

async function publishedAndOffline(page){
  await page.route("https://viz.test/project/**",route=>{
    const name=parse(route.request().url()).pathname.split("/").at(-1)
    if(!["examples.html","viz-lang-Flow.html","viz-lang-Instruments.html","viz-lang-Atlas.html","viz-lang-Proved-GPU.html"].includes(name))
      return route.abort()
    return route.fulfill({body:readFileSync(new URL("docs/"+name,root)),contentType:"text/html"})
  })
  const site="https://viz.test/project/"
  await page.goto(site+"examples.html")
  const link=page.locator('a[href="./viz-lang-Flow.html#cell"]')
  await link.press("Enter")
  await mounted(page,'#flowStage[data-backend="webgpu"][data-ready="true"]')
  assert.equal(page.url(),site+"viz-lang-Flow.html#cell")
  await page.locator("#flowGallery").press("Enter")
  await page.waitForURL(site+"examples.html")
  await page.locator('a[href="./viz-lang-Proved-GPU.html"]').press("Enter")
  await mounted(page,"#stage canvas[role=img]")
  const proofGallery=page.getByRole("link",{name:"Gallery",exact:true})
  assert.equal(await proofGallery.evaluate(a=>a.href),site+"examples.html")
  await proofGallery.press("Enter")
  await page.waitForURL(site+"examples.html")
  // Finish the networked visit before listening for any file: page traffic.
  // Otherwise lazy local preview requests from the previous gallery can race
  // the first standalone navigation.
  await page.goto("about:blank")
  const requests=[]
  const network=request=>{if(/^https?:/.test(request.url()))requests.push(request.url())}
  page.on("request",network)
  const offline=new URL("docs/viz-lang-Instruments.html#basin",root).href
  await page.goto(offline)
  await mounted(page,'.workspace[data-scene="basin"][data-ready="true"]')
  await page.locator("#placedMesh").press("Enter")
  await page.waitForFunction(()=>window.vizAtlas?.placement?.drawn>0,null,limits)
  assert.equal(page.url(),new URL("docs/viz-lang-Atlas.html#placement",root).href)
  await page.locator("#flight-instruments").press("Enter")
  await page.waitForURL(new URL("docs/viz-lang-Instruments.html",root).href)
  page.off("request",network)
  assert.deepEqual(requests,[],"adjacent standalone pages must stay offline ("+requests.join(", ")+")")
}

async function noGPU(origin){
  const page=await browser.newPage(viewports.phone)
  try{
    await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
    for(const [path,visual] of [
      ["/studio#summary","#plot"],["/studio#braid","#plot"],["/studio#compare","#compareLeftPlot, #compareRightPlot"],
      ["/atlas",".canvas-wrap"],["/flow","#flowStage"],["/volume","#volumeApp"],
      ["/instruments","#flightHost"],["/stream","#stream-chart-host"],["/architecture","#architecturePlot"],
      ["/motion","#motionPlots"],["/buoys","#buoyPlot"],["/gauges","#jettyPlot, #lagoonPlot"],["/signal","#signalCurve, #signalAligned"],["/proof","#stage"],
    ]){
      await page.goto(origin+path,{waitUntil:"domcontentloaded"})
      for(const target of visual.split(", ")){
        const root=page.locator(target)
        const warning=root.locator("[role=alert][data-webgpu-error]").first()
        await warning.waitFor(limits)
        assert.match(await warning.textContent(),/WebGPU required/)
        assert.equal(await root.locator("canvas,img,svg").count(),0,path+" displays a plot despite missing WebGPU")
      }
    }
  }finally{await page.close()}
}

try{
  const origin=await listen()
  browser=await launchChrome()
  assert.ok(!selectedViewport||selectedViewport in viewports,"VIZ_GALLERY_VIEWPORT must be phone or desktop")
  for(const [name,viewport] of Object.entries(viewports)){
    if(selectedViewport&&name!==selectedViewport)continue
    const page=await browser.newPage({...viewport,reducedMotion:"reduce"})
    page.setDefaultTimeout(limits.timeout)
    await page.goto(origin+"/examples",{waitUntil:"domcontentloaded"})
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"),
      "Gallery journey requires WebGPU. Set VIZ_ALLOW_SOFTWARE_GPU=1 for an intentional SwiftShader run.")
    page.on("pageerror",error=>failures.push(name+" browser error on "+page.url()+": "+error.message))
    const mobile=name==="phone"
    const actions={catalogue:()=>traceCycle(page,origin,mobile),
      galleryHistory:()=>galleryHistory(page,origin),draftAndBrush:()=>draftAndBrush(page,origin,mobile),
      linkedAtlasJourney:()=>linkedAtlasJourney(page,origin,mobile),physicalJourney:()=>physicalJourney(page,origin,mobile)}
    if(mobile)actions.publishedAndOffline=()=>publishedAndOffline(page)
    if(process.env.VIZ_GALLERY_REPRESENTATIVE==="1")delete actions.catalogue
    for(const [label,action] of Object.entries(actions)){
      if(process.env.VIZ_GALLERY_TRACE==="1")console.log(name+" "+label)
      try{await action()}
      catch(error){failures.push(`${name} ${label} @ ${page.url()}: ${error.message.split("\n")[0]}`)}
    }
    await page.close()
  }
  await noGPU(origin)
  assert.deepEqual(failures,[],"Gallery journey failures:\n"+failures.join("\n"))
  console.log("Gallery journeys passed with WebGPU plus a separate unavailable-renderer smoke test")
}finally{
  await browser?.close()
  server.kill()
}
