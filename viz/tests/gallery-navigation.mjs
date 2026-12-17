import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {decorateGallery} from "../gallery-index.mjs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const web=new URL("../web/",import.meta.url)
const build=process.env.VIZ_GALLERY_NAV_DIR?pathToFileURL(resolve(process.env.VIZ_GALLERY_NAV_DIR)+"/"):
  new URL("../../target/viz/",import.meta.url)
const source=readFileSync(new URL("examples.html",web),"utf8")
const manifest=JSON.parse(readFileSync(new URL("gallery.json",build),"utf8"))
const pagesHTML=source.replaceAll('href="/studio','href="./viz-lang-Studio.html')
  .replaceAll('href="/stream','href="./viz-lang-Stream.html')
  .replaceAll('href="/volume','href="./viz-lang-Volume.html')
  .replaceAll('href="/gauges','href="./viz-lang-Gauges.html')
  .replaceAll('href="/signal','href="./viz-lang-Signal.html')
  .replaceAll('href="/architecture','href="./viz-lang-Architecture.html')
  .replaceAll('src="/preview/','src="./preview/')
const publicOrigin="https://gallery.test"
const browser=await launchChrome()
const preview=new URL("../../docs/preview/",import.meta.url)
const surfacePreviews=process.env.VIZ_GALLERY_SURFACE_PREVIEWS?
  pathToFileURL(resolve(process.env.VIZ_GALLERY_SURFACE_PREVIEWS)+"/"):preview
const chartPreviews=process.env.VIZ_GALLERY_CHART_PREVIEWS?
  pathToFileURL(resolve(process.env.VIZ_GALLERY_CHART_PREVIEWS)+"/"):preview
const requestType=/\.(?:js|json|wasm|viz)$/
const caption=page=>page.locator("#matches")
const search=page=>page.getByRole("searchbox",{name:"Find an example"})
const topic=page=>page.getByRole("combobox",{name:"Filter by topic"})
const action=page=>page.getByRole("combobox",{name:"What can I do?"})
const cards=page=>page.locator("a[data-example]:visible")
const card=(page,id)=>page.locator(`a[data-example="${id}"]`)
const params=page=>new URL(page.url()).searchParams
const activeElement=page=>page.evaluate(()=>document.activeElement.id)

async function open(mobile=false){
  const page=await browser.newPage({viewport:mobile?{width:375,height:812}:{width:1366,height:900},
    hasTouch:mobile,isMobile:mobile,deviceScaleFactor:1})
  const requests=[],errors=[]
  if(process.env.VIZ_GALLERY_TRACE==="1")page.on("framenavigated",frame=>{
    if(frame===page.mainFrame())console.log(new Date().toISOString(),frame.url())
  })
  page.on("request",request=>requests.push(new URL(request.url()).pathname))
  page.on("pageerror",error=>errors.push(error.message))
  page.setDefaultTimeout(60_000)
  await page.route(publicOrigin+"/**",async handler=>{
    const url=new URL(handler.request().url())
    const path=url.pathname.replace(/^\/project(?=\/)/,"")
    if(path==="/examples"||path==="/examples.html"){
      await handler.fulfill({contentType:"text/html",body:decorateGallery(path==="/examples.html"?pagesHTML:source,manifest)})
    }else if(path==="/studio"||path==="/viz-lang-Studio.html"){
      await handler.fulfill({contentType:"text/html",body:readFileSync(new URL("viz-lang-Studio.html",build))})
    }else if(path==="/viz-lang-Stream.html"){
      await handler.fulfill({contentType:"text/html",body:readFileSync(new URL("viz-lang-Stream.html",build))})
    }else if(path==="/viz-lang-Gauges.html"){
      await handler.fulfill({contentType:"text/html",body:readFileSync(new URL("viz-lang-Gauges.html",build))})
    }else if(path==="/viz-lang-Volume.html"){
      await handler.fulfill({contentType:"text/html",body:readFileSync(new URL("viz-lang-Volume.html",build))})
    }else if(path==="/data/normalized.arrows"){
      await handler.fulfill({contentType:"application/vnd.apache.arrow.stream",
        body:readFileSync(new URL("../../docs/data/normalized.arrows",import.meta.url))})
    }else if(path==="/gallery-inspect.js"){
      await handler.fulfill({contentType:"text/javascript",body:readFileSync(new URL("gallery-inspect.js",web))})
    }else if(path==="/gallery.json"){
      await handler.fulfill({contentType:"application/json",json:manifest})
    }else if(/^\/preview\/[\w-]+\.webp$/.test(path)){
      const filename=path.split("/").at(-1)
      const directory=/^(plume|strata)-surface\.webp$/.test(filename)?surfacePreviews:
        filename==="chart-std_brush_fraction.webp"?chartPreviews:preview
      await handler.fulfill({contentType:"image/webp",body:readFileSync(new URL(filename,directory))})
    }else await handler.fulfill({status:404,body:"Unavailable in gallery navigation test"})
  })
  return {page,requests,errors}
}

async function waitForPeer(page){
  try{
    await page.locator("#fraction-peer-read:enabled").waitFor()
    if(process.env.VIZ_GALLERY_TRACE==="1")console.log(new Date().toISOString(),"linked charts ready")
  }catch(error){
    const detail=await page.locator("#statusText,#stream-status,#fraction-note,#fraction-peer-error,[data-webgpu-error]")
      .evaluateAll(elements=>elements.map(el=>el.textContent.trim()).filter(Boolean))
    throw Error("Linked views failed on "+page.url()+" · "+detail.join(" · "),{cause:error})
  }
}

async function checkFit(page){
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  const heights=await page.locator("#gallery-find :is(input,select)").evaluateAll(nodes=>nodes.map(node=>node.clientHeight))
  assert.ok(heights.every(height=>height>=42),"Filter controls must be easy to tap")
}

try{
  const desktop=await open()
  const {page,requests,errors}=desktop
  await page.goto(publicOrigin+"/examples")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  const total=await page.locator("a[data-example]").count()
  assert.equal(total,manifest.examples.length)
  assert.equal(await caption(page).textContent(),total+" of "+total)
  const declared=await page.locator("a[data-example]").evaluateAll(anchors=>anchors.map(a=>[
    a.dataset.example,a.dataset.actions?.split(" ")??[]
  ]))
  const indexed=new Map(manifest.examples.map(({id,actions})=>[id,actions]))
  for(const [id,actions] of declared)assert.deepEqual(actions,indexed.get(id),id+" interaction metadata")
  for(const [value,id] of Object.entries({interval:"studio-tide_watch",swap:"stream","arrow-review":"studio-envelope",density:"studio-braid",fraction:"studio-braid",follow:"studio-shelf_profile",review:"studio-fixture_station",match:"atlas-match",trace:"stream",brush:"studio-compare",orbit:"studio-flowers",time:"flow",surface:"volume-plume-surface",slice:"volume",local:"atlas-local"})){
    await action(page).selectOption(value)
    const result=await cards(page).evaluateAll(anchors=>anchors.map(a=>a.dataset.example))
    assert.ok(result.includes(id),value+" examples include "+id)
    if(value==="interval")assert.ok(result.includes("gauges"),"interval examples include Gauges")
    assert.deepEqual(result,declared.filter(([,actions])=>actions.includes(value)).map(([id])=>id))
    assert.equal(params(page).get("action"),value)
  }
  await page.goBack()
  assert.equal(await action(page).inputValue(),"slice")
  await page.goForward()
  assert.equal(await action(page).inputValue(),"local")

  await page.keyboard.press("/")
  assert.equal(await activeElement(page),"find")
  await page.keyboard.press("Escape")
  assert.equal(await action(page).inputValue(),"")
  await topic(page).selectOption("linked")
  await action(page).selectOption("brush")
  await search(page).fill("iris")
  assert.deepEqual(await cards(page).evaluateAll(anchors=>anchors.map(a=>a.dataset.example)),["studio-compare"])
  const filtered=page.url()
  assert.equal(params(page).get("q"),"iris")
  await search(page).press("Enter")
  assert.equal(await card(page,"studio-compare").evaluate(link=>link===document.activeElement),true)
  const projects=page.getByRole("navigation",{name:"Gallery"}).getByRole("link",{name:"Projects",exact:true})
  await projects.press("Enter")
  assert.equal(new URL(page.url()).hash,"#projects")
  assert.equal(await caption(page).textContent(),total+" of "+total)
  assert.equal(await activeElement(page),"projects-heading")
  await page.goBack()
  assert.equal(page.url(),filtered)
  assert.equal(await search(page).inputValue(),"iris")
  assert.equal(await topic(page).inputValue(),"linked")
  assert.equal(await action(page).inputValue(),"brush")
  assert.equal(await activeElement(page),"find")
  await checkFit(page)
  assert.deepEqual(requests.filter(path=>requestType.test(path)),[],"First browse and interactive filters must make no data or module requests")

  await search(page).press("Enter")
  await page.keyboard.press("Enter")
  await page.locator('#compareDialog[open][aria-busy="false"] #compareLeftPlot canvas[role=img]').waitFor()
  await page.goBack()
  assert.equal(page.url(),filtered)
  assert.equal(await cards(page).count(),1)
  await page.getByRole("button",{name:"Details for One flower, two measurements"}).press("Enter")
  await page.locator("#inspect-body").waitFor()
  await page.keyboard.press("Escape")
  await page.locator("#example-inspector").waitFor({state:"hidden"})
  await page.waitForURL(filtered)
  assert.equal(page.url(),filtered)
  assert.equal(await action(page).inputValue(),"brush")
  assert.deepEqual(errors,[])
  await page.close()

  const mobile=await open(true)
  const phone=mobile.page
  const direct=publicOrigin+"/project/examples.html?q=plume&topic=spatial&action=slice"
  await phone.goto(direct)
  await checkFit(phone)
  assert.equal(await action(phone).inputValue(),"slice")
  assert.equal(await cards(phone).count(),2)
  await phone.reload()
  assert.equal(await cards(phone).count(),2)
  assert.equal(new URL(await card(phone,"volume").evaluate(link=>link.href)).pathname,"/project/viz-lang-Volume.html")
  const replay=manifest.examples.find(e=>e.id==="volume").contour
  await phone.getByRole("button",{name:"Details for "+manifest.examples.find(e=>e.id==="volume").title}).tap()
  await phone.locator("#inspect-contour").waitFor()
  assert.equal(await phone.locator("#inspect-contour-command").textContent(),replay.command)
  const view=phone.getByRole("link",{name:"Open this contour"})
  const link=new URL(await view.evaluate(a=>a.href))
  assert.equal(link.pathname,"/project/viz-lang-Volume.html")
  assert.deepEqual(JSON.parse(link.searchParams.get("view")),replay.view)
  await view.tap()
  await phone.locator('#volumeContourStatus[data-state="ready"]').waitFor()
  await phone.locator('#volumeStage[data-backend="webgpu"][data-ready="true"]').waitFor()
  const replayed=await phone.evaluate(()=>vizVolume.receipt().contour)
  assert.deepEqual(replayed.request,replay.request)
  assert.equal(replayed.plane_identity,replay.plane_identity)
  assert.equal(replayed.segments,replay.segments)
  assert.equal(params(phone).get("gallery"),new URL(direct).searchParams.toString())
  await phone.goto(direct)
  await card(phone,"volume").tap()
  await phone.locator("#volumeStage[data-ready=true][data-backend=webgpu]").waitFor()
  await phone.goBack()
  assert.equal(phone.url(),direct)
  assert.equal(await cards(phone).count(),2)
  await phone.getByRole("button",{name:"Clear",exact:true}).tap()
  assert.equal(await cards(phone).count(),total)
  await phone.goBack()
  assert.equal(await action(phone).inputValue(),"slice")
  await checkFit(phone)
  const densityUrl=publicOrigin+"/project/examples.html?action=density"
  await phone.goto(densityUrl)
  assert.deepEqual(await cards(phone).evaluateAll(anchors=>anchors.map(a=>a.dataset.example)),
    ["studio-braid","studio-spiral","stream"])
  for(const study of manifest.examples.filter(entry=>entry.projection_density)){
    await phone.getByRole("button",{name:"Details for "+study.title}).tap()
    const details=phone.locator("#inspect-density")
    await details.waitFor()
    const map=study.projection_density
    const link=new URL(await phone.locator("#inspect-density-open").evaluate(a=>a.href))
    assert.equal(link.searchParams.get("density"),map.cell.join(","))
    assert.equal(link.pathname,"/project/viz-lang-"+(study.id==="stream"?"Stream":"Studio")+".html")
    assert.equal(link.hash,study.id==="stream"?"":"#"+study.input.generator)
    assert.match(await details.textContent(),/Inspect cell reads 12 bytes/)
    assert.equal(await phone.locator("#inspect-density-command").textContent(),map.command)
    const line=new URL(await phone.locator("#inspect-line-open").evaluate(a=>a.href))
    assert.equal(line.searchParams.get("density"),map.cell.join(","))
    assert.equal(line.searchParams.get("line"),study.density_line.direction)
    assert.equal(await phone.locator("#inspect-line-command").textContent(),study.density_line.command)
    const pair=new URL(await phone.locator("#inspect-pair-open").evaluate(a=>a.href))
    const comparison=study.density_line.comparison
    assert.equal(pair.searchParams.get("compareLine"),comparison.direction+","+comparison.index)
    assert.equal(await phone.locator("#inspect-pair-command").textContent(),comparison.command)
    const mixed=new URL(await phone.locator("#inspect-mixed-open").evaluate(a=>a.href))
    assert.equal(mixed.searchParams.get("line"),"histogram")
    assert.equal(mixed.searchParams.get("compareLine"),comparison.direction+","+comparison.index)
    assert.equal(mixed.searchParams.get("density"),map.cell.join(","))
    assert.equal(await phone.locator("#inspect-mixed-command").textContent(),study.density_line.mixed.command)
    await phone.locator("#inspect-close").tap()
    await phone.locator("#example-inspector").waitFor({state:"hidden"})
  }
  await card(phone,"studio-spiral").tap()
  await phone.locator('#plot[data-renderer="WebGPU"]').waitFor()
  assert.equal(params(phone).get("density"),"16,16")
  assert.equal(params(phone).get("gallery"),"action=density")
  await phone.locator('#projection-density[aria-pressed="true"]').waitFor()
  await phone.goto(publicOrigin+"/project/examples.html?action=density-line")
  assert.deepEqual(await cards(phone).evaluateAll(anchors=>anchors.map(a=>a.dataset.example)),
    ["studio-braid","studio-spiral","stream"])
  await card(phone,"studio-spiral").tap()
  await phone.locator('#plot[data-renderer="WebGPU"]').waitFor()
  assert.equal(params(phone).get("density"),"16,16")
  assert.equal(params(phone).get("line"),"column")
  assert.equal(params(phone).get("gallery"),"action=density-line")
  await phone.locator("#fraction-line-controls").waitFor()
  await phone.locator("#fraction-inspect:enabled").waitFor()
  assert.equal(await phone.inputValue("#fraction-direction"),"column")
  await phone.goto(publicOrigin+"/project/examples.html?action=compare-lines")
  await card(phone,"studio-spiral").tap()
  await phone.locator('#plot[data-renderer="WebGPU"]').waitFor()
  assert.equal(params(phone).get("line"),"column")
  assert.equal(params(phone).get("compareLine"),"row,16")
  assert.equal(params(phone).get("gallery"),"action=compare-lines")
  await waitForPeer(phone)
  assert.equal(await phone.inputValue("#fraction-peer-direction"),"row")
  assert.equal(await phone.inputValue("#fraction-peer-line"),"16")
  await phone.goto(publicOrigin+"/project/examples.html?action=compare-histogram")
  assert.deepEqual(await cards(phone).evaluateAll(anchors=>anchors.map(a=>a.dataset.example)),
    ["studio-braid","studio-spiral","stream"])
  await card(phone,"studio-braid").tap()
  await phone.locator('#plot[data-renderer="WebGPU"]').waitFor()
  assert.equal(params(phone).get("density"),"16,24")
  assert.equal(params(phone).get("line"),"histogram")
  assert.equal(params(phone).get("compareLine"),"column,16")
  assert.equal(params(phone).get("gallery"),"action=compare-histogram")
  await waitForPeer(phone)
  assert.ok(await phone.locator("#fraction-line-controls").isHidden())
  assert.equal(await phone.inputValue("#fraction-bin"),"24")
  assert.equal(await phone.inputValue("#fraction-peer-bin"),"24")
  const fractionUrl=publicOrigin+"/project/examples.html?action=fraction"
  await phone.goto(fractionUrl)
  assert.deepEqual(await cards(phone).evaluateAll(anchors=>anchors.map(a=>a.dataset.example)),
    ["studio-braid","studio-spiral","stream"])
  for(const study of manifest.examples.filter(entry=>entry.histogram_chart)){
    await phone.getByRole("button",{name:"Details for "+study.title}).tap()
    const details=phone.locator("#inspect-fraction")
    await details.waitFor()
    const replay=study.histogram_chart
    const link=new URL(await phone.locator("#inspect-fraction-open").evaluate(a=>a.href))
    assert.deepEqual([...link.searchParams],[["fraction",String(replay.bin)]])
    assert.equal(link.pathname,"/project/viz-lang-"+(study.id==="stream"?"Stream":"Studio")+".html")
    assert.equal(link.hash,study.id==="stream"?"":"#"+study.input.generator)
    assert.match(await details.textContent(),/zero automatic readback/)
    assert.equal(await phone.locator("#inspect-fraction-command").textContent(),replay.command)
    await phone.locator("#inspect-close").tap()
    await phone.locator("#example-inspector").waitFor({state:"hidden"})
  }
  await card(phone,"studio-spiral").tap()
  await phone.locator('#plot[data-renderer="WebGPU"]').waitFor()
  await phone.locator("#fraction-inspect:enabled").waitFor()
  assert.equal(await phone.inputValue("#fraction-bin"),"32")
  assert.equal(params(phone).get("fraction"),"32")
  assert.equal(params(phone).get("gallery"),"action=fraction")
  assert.equal(params(phone).has("density"),false)
  assert.equal(params(phone).has("study"),false)
  const surfaceUrl=publicOrigin+"/project/examples.html?action=surface"
  await phone.goto(surfaceUrl)
  assert.deepEqual(await cards(phone).evaluateAll(anchors=>anchors.map(a=>a.dataset.example)),
    ["volume-plume-surface","volume-strata-surface"])
  for(const scene of ["plume","strata"]){
    const entry=manifest.examples.find(e=>e.id==="volume-"+scene+"-surface")
    await phone.getByRole("button",{name:"Details for "+entry.title}).tap()
    const details=phone.locator("#inspect-surface")
    await details.waitFor()
    assert.match(await details.textContent(),/surface mesh uses WebGPU/i)
    assert.equal(await phone.locator("#inspect-contour").isVisible(),false)
    assert.equal(await phone.locator("#inspect-command").textContent(),entry.command)
    const target=await phone.locator('#inspect-assets a[download="'+scene+'-surface.json"]').getAttribute("href")
    assert.ok(target.endsWith("/gallery-data/"+scene+"-surface.json"))
    await phone.locator("#inspect-open").tap()
    await phone.locator('#volumeStage[data-style="surface"][data-ready="true"][data-backend="webgpu"]').waitFor()
    assert.equal(await phone.inputValue("#volumeDataset"),scene)
    assert.equal(new URL(phone.url()).hash,"#"+scene+"-surface")
    const frame=await phone.evaluate(()=>vizVolume.receipt())
    assert.equal(frame.request.style,"surface")
    assert.equal(frame.request.view.threshold,entry.surface.request.view.threshold)
    assert.equal(frame.grid_id,entry.surface.grid)
    await phone.goto(surfaceUrl)
  }
  for(const [route,id] of [["swap","stream"],["interval","studio-tide_watch"],["interval","gauges"],["arrow-review","studio-envelope"]]){
    await phone.goto(publicOrigin+"/project/examples.html?action="+route)
    assert.equal(await cards(phone).count(),route==="interval"?2:1)
    if(id==="gauges"){
      await phone.getByRole("button",{name:"Details for Two gauges, one clock",exact:true}).tap()
      const inspector=phone.locator("#example-inspector")
      await inspector.waitFor()
      for(const name of ["gauges.viz","gauges.json"]){
        const asset=inspector.locator('#inspect-assets a[download="'+name+'"]')
        assert.equal(await asset.getAttribute("href"),publicOrigin+"/project/gallery-data/"+name)
      }
      const options=await phone.locator("#inspect-program option").allTextContents()
      assert.ok(options.some(text=>text.includes("jetty")))
      assert.ok(options.some(text=>text.includes("lagoon")))
      await phone.keyboard.press("Escape")
      await inspector.waitFor({state:"hidden"})
    }
    await card(phone,id).tap()
    if(route==="swap"){
      await phone.locator('#stream-status[data-mode="gpu"][data-ready="true"]').waitFor()
      await waitForPeer(phone)
      assert.ok(mobile.requests.includes("/project/data/normalized.arrows"))
      assert.equal(params(phone).get("line"),"histogram")
      assert.equal(params(phone).get("compareLine"),"column,14")
      assert.ok(await phone.locator("#fraction-swap summary").isVisible())
    }else if(id==="gauges"){
      await phone.locator('#gaugesStudy[data-ready="true"]').waitFor()
      await phone.locator("#jettyPlot canvas[role=img]").waitFor()
      await phone.locator("#lagoonPlot canvas[role=img]").waitFor()
      assert.equal(params(phone).has("interval"),false)
    }else if(route==="interval"){
      await phone.locator("#tideInterval").waitFor()
      const tide=manifest.examples.find(e=>e.id===id).tide_interval
      assert.deepEqual(JSON.parse(params(phone).get("interval")),tide)
      assert.match(await phone.textContent("#tideReport"),/900 missing samples/)
    }else{
      await phone.locator("#arrowReviewResult dd").first().waitFor()
      assert.equal(params(phone).has("reviewArrow"),false)
      assert.equal(await phone.locator("#arrowReviewResult dd").nth(7).textContent(),"8")
    }
    assert.equal(params(phone).get("gallery"),"action="+route)
  }
  await phone.goto(publicOrigin+"/project/examples.html?action=slice&action=local&topic=invalid")
  assert.equal(params(phone).has("action"),false)
  assert.equal(params(phone).has("topic"),false)
  assert.equal(await cards(phone).count(),total)
  assert.deepEqual(mobile.errors,[])
  await phone.close()
  console.log("Gallery filters passed on desktop keyboard and phone touch, including Back, published subpath links and lazy loading")
}finally{
  await browser.close()
}
