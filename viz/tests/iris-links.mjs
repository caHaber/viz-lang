import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath,pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const bundle=process.env.VIZ_IRIS_DIR?pathToFileURL(resolve(process.env.VIZ_IRIS_DIR)+"/"):
  new URL("../../target/viz/",import.meta.url)
const studio=new URL("viz-lang-Studio.html",bundle)
const iris=JSON.parse(readFileSync(new URL("../examples/iris.json",import.meta.url),"utf8"))
const gallery=JSON.parse(readFileSync(new URL("gallery.json",bundle),"utf8"))
const runtime=await createRuntime(readFileSync(new URL("viz.wasm",bundle)),{compute:"wasm"})
const key=index=>"Iris-"+String(index+1).padStart(3,"0")
const specFrom=page=>new URL(page.url()).searchParams.get("specimen")
const axesStats=field=>{
  const mean=iris.reduce((sum,row)=>sum+row[field],0)/iris.length
  const sd=Math.sqrt(iris.reduce((sum,row)=>sum+(row[field]-mean)**2,0)/(iris.length-1))
  return {mean,sd}
}
const sepal=axesStats("sepal"),petal=axesStats("petal")
const studies={
  petals:row=>[row.petal,row.petal_width,0],
  flowers:row=>[row.sepal,row.petal,row.petal_width],
  iris_scores:row=>[(row.sepal-sepal.mean)/sepal.sd,(row.petal-petal.mean)/petal.sd,0],
  iris_row:row=>[row.sepal,row.petal,0],
}
const sources={}
for(const [name,project] of Object.entries(studies)){
  const definition=gallery.examples.find(example=>example.id==="studio-"+name)?.programs.find(program=>program.name===name)
  assert.ok(definition,"Missing published chart "+name)
  sources[name]=definition.source
  const rows=name==="iris_row"?iris.map(row=>[row.sepal,row.petal]):iris
  const model=await runtime.prepare(definition.source,definition.name,rows)
  const scene=runtime.layout(model,820,430)
  assert.equal(model.execution.target,"Wasm")
  assert.equal(scene.hits.length,iris.length)
  assert.equal(new Set(scene.hits.map(hit=>hit.index)).size,iris.length)
  for(const hit of scene.hits){
    const row=iris[hit.index]
    assert.deepEqual(hit.value,model.series[hit.series].points[hit.index],name+" "+key(hit.index))
    if(name!=="iris_row")assert.equal(model.series[hit.series].name.toLowerCase(),row.species)
    for(const [i,value] of project(row).entries())
      assert.ok(Math.abs(hit.value[i]-value)<1e-11,name+" "+key(hit.index)+" coordinate "+i)
  }
}

const rangeStudy=gallery.examples.find(example=>example.id==="studio-extrema")
assert.ok(rangeStudy.context.includes("CC BY"))
const rangeProgram=rangeStudy.programs.find(p=>p.name==="extrema")
assert.deepEqual(Object.keys(rangeProgram.dependencies.eligible_device.definitions),["std::stats::maximum_pair","std::stats::minimum_pair"])
const ranges=await runtime.prepare(rangeProgram.source,"extrema",iris)
for(const [index,species] of ranges.categories.entries()){
  const petals=iris.filter(row=>row.species===species).map(row=>row.petal)
  const [group,center,half]=ranges.series[0].points[index]
  assert.equal(group,index)
  assert.ok(Math.abs(center-half-Math.min(...petals))<1e-12)
  assert.ok(Math.abs(center+half-Math.max(...petals))<1e-12)
}
assert.deepEqual(ranges.execution.groups,[50,50,50])
const browser=await launchChrome()
const errors=[]
const overlay=page=>page.locator("#plot canvas[role=img]")
async function isolatedPetal(page,exclude){
  const canvas=overlay(page)
  await canvas.scrollIntoViewIfNeeded()
  const rect=await canvas.boundingBox()
  const model=await runtime.prepare(sources.petals,"petals",iris)
  const hits=runtime.layout(model,Math.round(rect.width),Math.round(rect.height)).hits
  const isolated=hits.find(hit=>hit.index!==exclude&&hits.every(other=>other===hit||
    Math.hypot(hit.pos[0]-other.pos[0],hit.pos[1]-other.pos[1])>9))
  assert.ok(isolated,"expected an isolated petal mark")
  return {index:isolated.index,x:rect.x+isolated.pos[0],y:rect.y+isolated.pos[1]}
}
const heading=page=>page.locator("#chartTitle")
function route(address,name,query=""){
  return address+query+"#"+name
}

async function open(mobile=false){
  const page=await browser.newPage({
    viewport:mobile?{width:390,height:844}:{width:1366,height:900},
    hasTouch:mobile,isMobile:mobile
  })
  page.on("pageerror",err=>errors.push(err.message))
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  page.setDefaultTimeout(12_000)
  return page
}
async function selected(page,name,index){
  await page.waitForFunction(name=>document.querySelector("#statusText").textContent.startsWith("Checked "+name+" · "),name)
  await page.locator("#irisLinks").waitFor()
  assert.equal(await page.inputValue("#irisSpecimen"),index==null?"":key(index))
  assert.equal(new URL(page.url()).hash,"#"+name)
  assert.equal(specFrom(page),index==null?null:key(index))
  assert.equal(await page.locator("#irisSpecimen option").count(),iris.length+1)
  const details=await page.textContent("#irisDetails")
  if(index==null)assert.equal(details,"")
  else{
    const row=iris[index]
    assert.ok(details.includes(`${key(index)} · ${row.species} · UCI row ${index+1}`))
    assert.ok(details.includes(`Sepal ${row.sepal} × ${row.sepal_width} cm · Petal ${row.petal} × ${row.petal_width} cm`))
  }
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
}
async function waitCompare(page){
  await page.locator('#compareDialog[open][aria-busy="false"]').waitFor()
}
async function checkComparison(page,index){
  await waitCompare(page)
  const setup=page.locator("#compareSetup")
  if(await setup.getAttribute("open")===null)await page.locator("#compareSetupSummary").press("Enter")
  await page.locator("#compareIris").waitFor()
  assert.equal(await page.inputValue("#compareSpecimen"),key(index))
  assert.equal(specFrom(page),key(index))
  assert.match(await page.textContent("#compareSelectionStatus"),/^1 selected key · 1 paired$/)
  const data=await page.locator("#compareDetails .compare-observation span").allTextContents()
  const row=iris[index]
  for(const [i,fields] of [["sepal","sepal_width"],["petal","petal_width"]].entries()){
    assert.deepEqual(data[i].match(/\d+(?:\.\d+)?/g).map(Number),fields.map(field=>row[field]))
    assert.equal(data[i].match(/cm/g)?.length,2)
  }
}

try{
  const desktop=await open()
  const start=iris.findIndex(row=>row.species==="versicolor")
  await desktop.goto(route(studio.href,"petals"))
  await selected(desktop,"petals",null)
  const mark=await isolatedPetal(desktop,0)
  await desktop.mouse.move(mark.x,mark.y)
  assert.equal(specFrom(desktop),null,"pointer hover must not commit a URL")
  await desktop.mouse.click(mark.x,mark.y)
  // A completed pointer dispatch can precede Playwright's same-document
  // navigation event. Wait for the committed history entry explicitly.
  await desktop.waitForURL(url=>url.searchParams.get("specimen")===key(mark.index))
  assert.equal(specFrom(desktop),key(mark.index))
  await desktop.selectOption("#irisSpecimen","")
  await desktop.mouse.move(0,0)
  await overlay(desktop).press("ArrowRight")
  assert.equal(specFrom(desktop),null,"keyboard inspection must not commit a URL")
  await overlay(desktop).press("Enter")
  await desktop.waitForURL(url=>url.searchParams.get("specimen")===key(0))
  assert.equal(specFrom(desktop),key(0))
  const guard=new URL(desktop.url()).searchParams.get("iris")
  assert.match(guard,/^i1-[a-f0-9]{16}$/)
  await desktop.selectOption("#irisSpecimen",key(start))
  await desktop.selectOption("#irisStudy","flowers")
  await desktop.locator("#irisOpen").press("Enter")
  await selected(desktop,"flowers",start)
  assert.equal(await heading(desktop).evaluate(node=>node===document.activeElement),true)
  await desktop.goBack()
  await selected(desktop,"petals",start)
  await desktop.reload()
  await selected(desktop,"petals",start)

  await desktop.selectOption("#irisStudy","extrema")
  await desktop.locator("#irisOpen").press("Enter")
  await selected(desktop,"extrema",start)
  assert.match(await desktop.textContent("#irisDetails"),/Observed range 3–5.1 cm/)
  await desktop.locator("#irisMinimum").press("Enter")
  await selected(desktop,"extrema",98)
  await desktop.locator("#irisMaximum").press("Space")
  await selected(desktop,"extrema",83)
  await desktop.selectOption("#irisStudy","petals")
  await desktop.locator("#irisOpen").press("Enter")
  await selected(desktop,"petals",83)
  assert.ok(await desktop.locator("#irisMinimum").isHidden())
  await desktop.goBack()
  await selected(desktop,"extrema",83)
  await desktop.goBack()
  await selected(desktop,"petals",start)
  await desktop.selectOption("#irisStudy","compare")
  await desktop.locator("#irisOpen").press("Enter")
  await checkComparison(desktop,start)
  await desktop.goBack()
  await selected(desktop,"petals",start)
  await desktop.goForward()
  await checkComparison(desktop,start)
  const reversed=iris.length-1
  await desktop.locator("#compareRightPlot canvas[role=img]").press("Home")
  assert.equal(specFrom(desktop),key(start),"paired inspection must not commit a URL")
  await desktop.locator("#compareRightPlot canvas[role=img]").press("Enter")
  await checkComparison(desktop,reversed)
  await desktop.locator("#compareRightPlot canvas[role=img]").press("ArrowRight")
  await desktop.locator("#compareRightPlot canvas[role=img]").press("Space")
  assert.equal(specFrom(desktop),null)
  assert.equal(await desktop.locator("#compareIrisOpen").getAttribute("href"),null)
  await desktop.selectOption("#compareSpecimen",key(reversed))
  await desktop.getByRole("button",{name:"setosa",exact:true}).click()
  assert.equal(specFrom(desktop),null)
  await desktop.locator("#compareIris").waitFor({state:"hidden"})
  await desktop.getByRole("button",{name:"setosa",exact:true}).click()
  assert.equal(specFrom(desktop),null,"restoring a legend category may not silently commit a specimen")
  await desktop.selectOption("#compareSpecimen","")
  await desktop.selectOption("#compareSpecimen",key(reversed))
  await checkComparison(desktop,reversed)
  await desktop.selectOption("#compareIrisStudy","iris_row")
  await desktop.locator("#compareIrisOpen").press("Enter")
  await selected(desktop,"iris_row",reversed)

  const source=await desktop.locator("#editor").inputValue()
  await desktop.locator("#live").uncheck()
  await desktop.locator("#editor").fill(source+"\n// Private source edit")
  await desktop.locator("#irisLinks").waitFor({state:"hidden"})
  assert.equal(specFrom(desktop),null)
  assert.equal(await desktop.locator("#irisOpen").getAttribute("href"),null)
  await desktop.evaluate(value=>{
    const url=new URL(location.href)
    url.searchParams.set("specimen",value)
    history.pushState(null,"",url)
    dispatchEvent(new PopStateEvent("popstate"))
  },key(start))
  assert.equal(specFrom(desktop),null)
  assert.match(await desktop.locator("#editor").inputValue(),/Private source edit/)
  await desktop.locator("#reset").click()
  await selected(desktop,"iris_row",null)
  await desktop.selectOption("#irisSpecimen",key(start))
  await desktop.locator('[data-tab="data"]').click()
  const unchangedRows=await desktop.locator("#editor").inputValue()
  await desktop.locator("#file").setInputFiles({
    name:"local-iris.json",mimeType:"application/json",buffer:Buffer.from(unchangedRows)
  })
  await desktop.locator("#irisLinks").waitFor({state:"hidden"})
  assert.equal(specFrom(desktop),null,"an explicitly imported table remains private even if its bytes match the example")

  for(const [name,query] of [["extrema","?specimen="+key(44)+"&iris=i1-1234567890123456"],["iris_scores","?specimen=Iris-000"],
    ["iris_scores","?specimen="+key(start)+"&iris=i1-0000000000000000"],
    ["compare","?specimen="+key(start)+"&iris="+guard+"&iris="+guard],["petals","?specimen="+key(0)+"&specimen="+key(1)],
    ["means","?specimen="+key(start)],["station_shift","?specimen="+key(start)]]){
    await desktop.goto(route(studio.href,name,query))
    await desktop.waitForFunction(()=>document.querySelector("#statusText").textContent.startsWith("Checked "))
    if(["station_shift","compare"].includes(name))await waitCompare(desktop)
    assert.equal(specFrom(desktop),null)
    assert.equal(new URL(desktop.url()).searchParams.get("iris"),null)
  }
  await desktop.close()

  const phone=await open(true)
  const hosted="https://iris.test/project/viz-lang-Studio.html"
  await phone.route(hosted+"*",handler=>handler.fulfill({path:fileURLToPath(studio),contentType:"text/html"}))
  await phone.goto(route(hosted,"extrema"))
  await selected(phone,"extrema",null)
  const canvas=overlay(phone)
  await canvas.scrollIntoViewIfNeeded()
  const rect=await canvas.boundingBox()
  const hits=runtime.layout(ranges,Math.round(rect.width),Math.round(rect.height)).hits
  const first=hits.find(hit=>hit.index===0)
  await phone.touchscreen.tap(rect.x+first.pos[0],rect.y+first.bounds[1]+3)
  await selected(phone,"extrema",24)
  await canvas.scrollIntoViewIfNeeded()
  const moved=await canvas.boundingBox()
  const again=runtime.layout(ranges,Math.round(moved.width),Math.round(moved.height)).hits.find(hit=>hit.index===0)
  await phone.touchscreen.tap(moved.x+again.pos[0],moved.y+again.bounds[3]-3)
  await selected(phone,"extrema",22)
  assert.match(await phone.textContent("#irisMaximum"),/1.9 cm · 2 tied/)
  for(const i of [24,44,24]){
    await phone.locator("#irisMaximum").tap()
    await selected(phone,"extrema",i)
  }
  if(process.env.VIZ_IRIS_CAPTURE)await phone.screenshot({path:"target/iris-range-phone.png"})
  await phone.selectOption("#irisStudy","iris_scores")
  await phone.locator("#irisOpen").tap()
  await selected(phone,"iris_scores",24)
  await phone.goBack()
  await selected(phone,"extrema",24)
  await phone.locator("#live").uncheck()
  await phone.locator("#editor").fill(rangeProgram.source+"\n// private")
  await phone.locator("#irisLinks").waitFor({state:"hidden"})
  assert.equal(specFrom(phone),null)
  await phone.goto(route(hosted,"petals","?specimen="+key(start)))
  await selected(phone,"petals",start)
  const isolated=await isolatedPetal(phone,start)
  await phone.touchscreen.tap(isolated.x,isolated.y)
  await selected(phone,"petals",isolated.index)
  await phone.selectOption("#irisStudy","compare")
  await phone.locator("#irisOpen").tap()
  assert.equal(new URL(phone.url()).pathname,"/project/viz-lang-Studio.html")
  await checkComparison(phone,isolated.index)
  const fixture={
    title:"Private measurements",provenance:"Synthetic input with an intentionally public-looking key",
    source:readFileSync(new URL("../examples/paired.viz",import.meta.url),"utf8"),
    spec:{left:{chart:"sepals",key:"specimen",group:"species",rows:[
      {specimen:key(isolated.index),species:"local",length:1,width:2}]},
    right:{chart:"petals",key:"specimen",group:"species",rows:[
      {specimen:key(isolated.index),species:"local",length:3,width:4}]},shared:[true,true]}
  }
  await phone.locator("#compareFile").setInputFiles({
    name:"private.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(fixture))
  })
  await phone.getByRole("heading",{name:"Private measurements"}).waitFor()
  assert.equal(specFrom(phone),null)
  assert.equal(await phone.locator("#compareIrisOpen").getAttribute("href"),null)
  await phone.locator("#compareLeftPlot canvas[role=img]").press("Enter")
  assert.equal(specFrom(phone),null)
  assert.deepEqual(errors,[])
  console.log("Iris specimen links passed across exact Wasm geometry, desktop keyboard/history and phone touch/private data")
}finally{
  await browser.close()
}
