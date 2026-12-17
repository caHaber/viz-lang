import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath, pathToFileURL} from "node:url"
import {launchChrome} from "./chrome.mjs"
import {createRuntime} from "../web/engine.js"

const gallery=new URL("../web/examples.html",import.meta.url)
const inspector=new URL("../web/gallery-inspect.js",import.meta.url)
const published=process.env.VIZ_GALLERY_PAGES?pathToFileURL(resolve(process.env.VIZ_GALLERY_PAGES)+"/"):new URL("../../docs/",import.meta.url)
const synthetic=process.env.VIZ_GALLERY_INSPECT_STUB==="1"
const digest=text=>createHash("sha256").update(text).digest("hex")
const data='[{"station":"bay","temperature":14}]\n'
const stubAsset={label:"Station input JSON",href:"./gallery-data/stations.json",bytes:Buffer.byteLength(data),sha256:digest(data)}
const definitions=["morning","afternoon"].map(name=>{
  const source=`pub chart ${name}(temperature: f64) { missing reject; line(temperature, temperature); }\n`
  return {name,source,id:digest(source),kind:"chart",mark:"line",units:["s","C"],missing:"reject",
    parameters:[{name:"temperature",ty:"f64"}],fields:[{id:"presentation/title",hash:digest("title"),label:"Chart title",control:"text"}]}
})
const denseId="studio-braid"
const denseBytes=[65,82,82,79,87,49]
const stub={format:"viz-lang:gallery@1",checker:digest("checker"),examples:[
  {id:"studio-station_shift",route:"/studio#station_shift",title:"Across the coast",description:"Inspect paired temperatures.",
    category:"Linked plots",context:"Synthetic station temperatures in degrees Celsius.",related:["atlas"],library:["charts::scatter"],
    command:"viz compare-db station_shift",programs:definitions,assets:[stubAsset]},
  {id:denseId,route:"/studio#braid",title:"Braided field",description:"A synthetic braid.",category:"Linked views",
    context:"Synthetic Float32 inputs.",related:["atlas"],library:[],programs:[definitions[0]],
    input:{kind:"dense",generator:"braid",rows:1048576,precision:"f32",columns:["t","strand","offset"],sizes:[65536,262144,1048576]}},
  {id:"atlas",route:"/atlas",title:"Earth atlas",description:"Inspect continents.",category:"Coordinates",
    context:"Earth geometry from Natural Earth.",related:["studio-station_shift"],library:[],programs:[]},
]}
const packet=synthetic?stub:JSON.parse(readFileSync(new URL("gallery.json",published),"utf8"))
const entry=packet.examples.find(example=>example.id==="studio-station_shift")
assert.ok(entry?.programs.length>=2,"expected the paired station comparison")
const hostOnly=packet.examples.find(example=>example.id==="atlas")
assert.ok(hostOnly?.programs.length===0,"Earth atlas uses a host scene")
const sourceHTML=readFileSync(gallery,"utf8")
const hosted="https://viz.test/examples",pages="https://viz.test/project/examples.html"
const pagesHTML=synthetic?sourceHTML.replaceAll('href="/studio','href="./viz-lang-Studio.html')
  .replaceAll('href="/atlas','href="./viz-lang-Atlas.html'):readFileSync(new URL("examples.html",published),"utf8")
const browser=await launchChrome()
const workerFiles=new Set(["gallery-dense.js","gallery-dense-worker.js","dense.js","engine.js","viz.wasm"])
const relevant=pathname=>workerFiles.has(pathname.split("/").at(-1))||/\/(gallery-inspect\.js|gallery\.json|catalogue\.js|normalize\.viz)$/.test(pathname)

async function open({mobile=false,fail=false,denseGate,realWorker=false}={}){
  const page=await browser.newPage({
    viewport:mobile?{width:390,height:844}:{width:1280,height:900},hasTouch:mobile,isMobile:mobile,acceptDownloads:true,
  })
  page.setDefaultTimeout(12_000)
  const requests=[],errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  const network=realWorker?page.context():page
  network.on("request",req=>{
    const {pathname}=new URL(req.url())
    if(relevant(pathname))requests.push(pathname.split("/").at(-1))
  })
  let failModule=fail,failMetadata=fail
  await network.route("https://viz.test/**",async route=>{
    const url=new URL(route.request().url())
    const file=url.pathname.split("/").at(-1)
    if(url.pathname==="/examples"||url.pathname==="/project/examples.html")
      return route.fulfill({contentType:"text/html",body:url.pathname==="/examples"?sourceHTML:pagesHTML})
    if(file==="gallery-inspect.js"){
      if(failModule){failModule=false;return route.fulfill({status:503,body:"Try again"})}
      return route.fulfill({contentType:"text/javascript",path:fileURLToPath(!synthetic&&url.pathname.startsWith("/project/")?new URL("gallery-inspect.js",published):inspector)})
    }
    if(realWorker&&url.pathname.startsWith("/project/")&&workerFiles.has(file))
      return route.fulfill({contentType:file==="viz.wasm"?"application/wasm":"text/javascript",
        path:fileURLToPath(new URL(file,published))})
    if(file==="gallery-dense.js"){
      if(denseGate)await denseGate()
      return route.fulfill({contentType:"text/javascript",body:
        'export async function exportDenseExample(example,rows,{signal}={}){window.denseCalls=[example.id,rows];if(window.denseWait){window.denseRunning=true;await new Promise((ok,fail)=>signal.addEventListener("abort",()=>{window.denseAborted=true;fail(signal.reason)},{once:true}))}if(window.denseFail){window.denseFail=false;throw Error("Synthetic export failure.")}return new Uint8Array('+JSON.stringify(denseBytes)+')}'})
    }
    if(file==="gallery.json"){
      if(failMetadata){failMetadata=false;return route.fulfill({status:503,body:"Try again"})}
      return route.fulfill({json:packet})
    }
    if(url.pathname.includes("/gallery-data/")){
      const input=synthetic?data:readFileSync(new URL("gallery-data/"+file,published))
      return route.fulfill({contentType:"application/json",headers:{"Content-Disposition":`attachment; filename="${file}"`},body:input})
    }
    if(url.pathname.includes("/preview/"))
      return route.fulfill({status:204})
    return route.fulfill({status:200,body:"Opened "+url.pathname})
  })
  return {page,requests,errors}
}
const details=(page,id)=>page.locator(`button[data-inspect="${id}"]`)
const visible=page=>page.locator("#example-inspector[open] #inspect-body").waitFor()
const press=el=>el.press("Enter")
async function save(page,trigger,name){
  const [file]=await Promise.all([page.waitForEvent("download"),press(trigger)])
  const content=readFileSync(await file.path())
  assert.equal(file.suggestedFilename(),name)
  await file.delete()
  return content
}

try{
  const desktop=await open({fail:true})
  const {page,requests,errors}=desktop
  await page.goto(hosted)
  const cards=await page.locator("a[data-example]").count()
  assert.ok(cards>=61)
  assert.equal(await page.locator("button[data-inspect]").count(),cards)
  if(!synthetic)assert.equal(packet.examples.length,cards)
  assert.deepEqual(requests,[])
  await page.locator("#compile").scrollIntoViewIfNeeded()
  assert.deepEqual(requests,[],"scrolling to the editor must not fetch it")
  await page.locator("#find").fill("across the coast")
  await page.locator("#topic").selectOption("linked")
  assert.equal(await details(page,"studio-compare").isVisible(),false)
  assert.equal(await details(page,"studio-station_shift").isVisible(),true)
  assert.deepEqual(requests,[],"search and topic filters must not load inspector or compiler files")
  await press(details(page,"studio-station_shift"))
  await page.getByRole("button",{name:"Retry",exact:true}).waitFor()
  await press(page.getByRole("button",{name:"Retry",exact:true}))
  await page.getByRole("alert").filter({hasText:"Example details could not be loaded"}).waitFor()
  await press(page.getByRole("button",{name:"Retry",exact:true}))
  await visible(page)
  assert.deepEqual(requests,["gallery-inspect.js","gallery-inspect.js","gallery.json","gallery.json"])
  assert.equal(await page.locator("#inspect-title").textContent(),entry.title)
  assert.equal(await page.locator("#inspect-context").textContent(),entry.context)
  assert.equal(await page.locator("#inspect-open").getAttribute("href"),"https://viz.test/studio#station_shift")
  await page.locator("#inspect-program").selectOption("1")
  const program=entry.programs[1]
  assert.equal(await page.locator("#inspect-source").textContent(),program.source)
  assert.match(await page.locator("#inspect-arguments").textContent(),new RegExp(program.id))
  if(program.parameters.length)assert.ok((await page.locator("#inspect-arguments").textContent()).includes(program.parameters[0].ty))
  assert.equal((await save(page,page.locator("#inspect-save"),program.name.replace(/[^A-Za-z0-9_-]/g,"_")+".viz")).toString(),program.source)
  const record=JSON.parse(await save(page,page.locator("#inspect-json"),entry.id+".json"))
  assert.deepEqual(record,{format:"viz-lang:gallery-example@1",checker:packet.checker,example:entry})
  if(entry.command)assert.equal(await page.locator("#inspect-command").textContent(),entry.command)
  if(entry.library.length){
    const dependency=new URL(await page.locator("#inspect-library a").first().getAttribute("href"))
    assert.equal(dependency.searchParams.get("def"),entry.library[0])
    assert.equal(dependency.searchParams.has("example"),false)
    assert.equal(dependency.hash,"#library")
  }
  if(entry.assets?.length){
    const [asset]=entry.assets
    const anchor=page.locator("#inspect-assets a").first()
    const filename=asset.href.split("/").at(-1)
    assert.equal(await anchor.getAttribute("download"),filename)
    const original=await anchor.evaluate(async link=>{
      const response=await fetch(link.href)
      return {url:new URL(link.href).pathname,bytes:Array.from(new Uint8Array(await response.arrayBuffer()))}
    })
    assert.equal(original.url,"/gallery-data/"+filename)
    assert.equal(original.bytes.length,asset.bytes)
    assert.equal(digest(Buffer.from(original.bytes)),asset.sha256)
  }
  if(program.fields.length){
    await press(page.locator("#inspect-fields summary"))
    assert.ok((await page.locator("#inspect-field-list").textContent()).includes(program.fields[0].hash))
  }
  await page.keyboard.press("Escape")
  await page.locator("#example-inspector").waitFor({state:"hidden"})
  assert.equal(await details(page,"studio-station_shift").evaluate(button=>button===document.activeElement),true)
  assert.equal(await page.locator("#find").inputValue(),"across the coast")
  assert.equal(new URL(page.url()).searchParams.has("example"),false)
  assert.deepEqual(errors,[])
  await page.close()

  const touch=await open({mobile:true})
  const phone=touch.page
  await phone.goto(pages+"?q=across+the+coast&topic=linked&example=atlas")
  await visible(phone)
  assert.equal(await phone.locator("#inspect-title").textContent(),hostOnly.title)
  assert.equal(await phone.locator("#inspect-open").getAttribute("href"),"https://viz.test/project/viz-lang-Atlas.html")
  assert.ok(await phone.locator("#inspect-save").isHidden())
  if(hostOnly.related.length){
    const related=phone.locator("#inspect-related button").first()
    const label=await related.textContent()
    await related.tap()
    await phone.waitForFunction(label=>document.getElementById("inspect-title").textContent===label,label)
    await visible(phone)
    assert.notEqual(new URL(phone.url()).searchParams.get("example"),"atlas")
  }
  assert.ok(await phone.locator("#example-inspector").evaluate(el=>el.scrollWidth<=el.clientWidth))
  assert.ok(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  await phone.locator("#inspect-close").tap()
  await phone.locator("#example-inspector").waitFor({state:"hidden"})
  assert.equal(await phone.locator("#topic").inputValue(),"linked")
  assert.equal(await phone.locator("#find").inputValue(),"across the coast")
  assert.deepEqual(touch.requests,["gallery-inspect.js","gallery.json"])
  assert.deepEqual(touch.errors,[])
  const unknown=await open()
  await unknown.page.goto(hosted+"?example=unknown")
  assert.equal(await unknown.page.locator("#example-inspector").isVisible(),false)
  assert.deepEqual(unknown.requests,[])
  await unknown.page.locator('a[data-example="studio-braid"]').click()
  await unknown.page.waitForURL("https://viz.test/studio#braid")
  assert.deepEqual(unknown.requests,[],"opening an example directly must skip the inspector")
  const start=Promise.withResolvers(),resume=Promise.withResolvers()
  const dense=await open({mobile:true,denseGate:()=>{start.resolve();return resume.promise}})
  const densePage=dense.page
  const denseInfo=packet.examples.find(example=>example.id===denseId)
  await densePage.goto(pages+"?example="+denseId)
  await visible(densePage)
  const generate=densePage.locator("#inspect-generate"),rows=densePage.locator("#inspect-row-count")
  assert.equal(await rows.inputValue(),String(denseInfo.input.rows))
  assert.match(await densePage.locator("#inspect-input-meta").textContent(),/Generated Arrow IPC · Float32 \(f32\)/)
  assert.match(await densePage.locator("#inspect-arguments").textContent(),/Checked signature.*f64/)
  assert.deepEqual(dense.requests,["gallery-inspect.js","gallery.json"])
  await generate.tap()
  await start.promise
  await densePage.locator("#inspect-close").tap()
  resume.resolve()
  await details(densePage,denseId).tap()
  await visible(densePage)
  assert.equal(await densePage.evaluate(()=>window.denseCalls),undefined,"unmounted inspector must not start generation")
  await rows.selectOption(String(denseInfo.input.sizes[0]))
  await densePage.evaluate(()=>{window.denseFail=true})
  await generate.tap()
  await densePage.locator('#inspect-generate-status[data-error="true"]').waitFor()
  assert.match(await densePage.locator("#inspect-generate-status").textContent(),/Synthetic export failure/)
  const [arrow]=await Promise.all([densePage.waitForEvent("download"),generate.tap()])
  assert.equal(arrow.suggestedFilename(),denseInfo.input.generator+".arrows")
  assert.deepEqual([...readFileSync(await arrow.path())],denseBytes)
  assert.deepEqual(await densePage.evaluate(()=>window.denseCalls),[denseId,denseInfo.input.sizes[0]])
  assert.equal(await densePage.locator("#inspect-generated-command").textContent(),"viz plan braid.viz braid braid.arrows")
  assert.match(await densePage.locator("#inspect-generate-status").textContent(),/rows prepared · 6 B/)
  await densePage.evaluate(()=>{window.denseWait=true})
  await generate.tap()
  await densePage.waitForFunction(()=>window.denseRunning)
  await densePage.locator("#inspect-close").tap()
  await densePage.waitForFunction(()=>window.denseAborted)
  assert.deepEqual(dense.requests,["gallery-inspect.js","gallery.json","gallery-dense.js"])
  assert.deepEqual(dense.errors,[])

  if(!synthetic){
    const real=await open({mobile:true,realWorker:true})
    const page=real.page
    for(const [id,count,units,budget,band] of [
      ["studio-tide_watch","86,400","hour h","1,024",true],
      ["studio-envelope","100,000","signal mV","2,048",false],
    ]){
      await page.goto(pages+"?example="+id)
      await visible(page)
      const text=await page.locator("#inspect-input-meta").textContent()
      assert.match(text,/Arrow IPC · Float32 \(f32\)/)
      assert.ok(text.includes(count)&&text.includes(units)&&text.includes(budget),text)
      assert.equal(text.includes("line and uncertainty band"),band)
      await page.locator("#inspect-input-recipe summary").tap()
      assert.match(await page.locator("#inspect-recipe-text").textContent(),/Synthetic/)
      assert.match(await page.locator("#inspect-arguments").textContent(),/Checked signature.*f64/)
      assert.ok(await page.locator("#inspect-dense").isHidden(),"published inputs need no generator")
      assert.ok(await page.locator("#example-inspector").evaluate(dialog=>dialog.scrollWidth<=dialog.clientWidth))
    }

    const surface=packet.examples.find(example=>example.id==="studio-surface")
    const program=surface.programs.find(program=>program.name===surface.input.generator)
    await page.goto(pages+"?example="+surface.id)
    await visible(page)
    assert.ok(!real.requests.some(file=>workerFiles.has(file)),"opening input details must not load the exporter")
    const rows=surface.input.sizes[0]
    await page.getByRole("combobox",{name:"Export rows"}).selectOption(String(rows))
    const [worker,download]=await Promise.all([
      page.waitForEvent("worker"),
      page.waitForEvent("download"),
      page.getByRole("button",{name:"Generate Arrow IPC"}).tap(),
    ])
    assert.equal(new URL(worker.url()).pathname,"/project/gallery-dense-worker.js")
    assert.equal(download.suggestedFilename(),"surface.arrows")
    const bytes=readFileSync(await download.path())
    await download.delete()
    const runtime=await createRuntime(readFileSync(new URL("viz.wasm",published)),{compute:"wasm"})
    try{
      const input=await runtime.inspectArrow(bytes)
      assert.equal(input.rows,rows)
      assert.deepEqual(input.columns.map(column=>[column.name,column.type,column.metadata.unit]),
        [["x","F32","km"],["y","F32","km"],["z","F32","m"]])
      assert.equal(input.metadata["viz.definition"],program.id)
      assert.equal(input.metadata["viz.generator"],"surface")
      assert.equal(JSON.parse(input.metadata["viz.recipe"]).side,Math.sqrt(rows))
    }finally{runtime.destroy()}
    assert.ok(real.requests.includes("gallery-dense-worker.js")&&real.requests.includes("viz.wasm"))
    assert.equal(await page.locator("#inspect-generated-command").textContent(),"viz plan surface.viz surface surface.arrows")
    assert.deepEqual(real.errors,[])
    await page.close()
  }
  console.log("Gallery details passed on desktop and touch, including lazy requests, retries, checked downloads and Pages links")
}finally{await browser.close()}
