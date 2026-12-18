// Verify all embedded destinations without a gallery request, then exercise
// keyboard and touch across representative hosts with their network disabled.
import assert from "node:assert/strict"
import {existsSync,readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {studyGuide} from "../study-links.mjs"
import {renderExamples} from "../site/render.mjs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const directory=resolve(process.env.VIZ_STUDY_LINKS_DIR||"target/viz")
const index=JSON.parse(readFileSync(resolve(directory,"gallery.json"),"utf8"))
const records=new Map(index.examples.map(e=>[e.id,e]))
const pages=new Set(index.examples.map(e=>e.route.split("#")[0].slice(1)))
let edges=0
for(const app of pages){
  const {studies,routes}=studyGuide(index,app)
  for(const [hash,[title,links]] of Object.entries(studies)){
    const owner=records.get(app+(hash?"-"+hash:""))
    assert.equal(title,owner.title)
    assert.ok(links.length)
    assert.deepEqual(links,owner.related)
    for(const destination of links){
      const {title,description,route,offline,related}=records.get(destination)
      assert.ok(related.includes(owner.id))
      assert.deepEqual(routes[destination],{title,description,route,offline})
      assert.match(offline,/^\.\/viz-lang-[A-Za-z-]+\.html(#[a-z_0-9-]+)?$/)
      edges++
    }
  }
}

const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
  const errors=[],http=[]
  page.on("pageerror",error=>errors.push(error.message))
  page.on("request",request=>{if(request.url().startsWith("http"))http.push(request.url())})
  page.setDefaultTimeout(60_000)
  const dialog=page.locator("#relatedStudiesDialog")
  const button=page.locator("#hints [data-related-studies]")
  function file(example){
    const [filename,hash]=example.offline.split("#")
    let path=resolve(directory,filename)
    if(example.id==="proof"&&!existsSync(path))path=resolve("docs",filename)
    return pathToFileURL(path).href+(hash?"#"+hash:"")
  }
  async function expectLinks(id){
    await dialog.waitFor()
    const owner=records.get(id)
    assert.equal(await dialog.locator("p").textContent(),"From "+owner.title)
    const links=await dialog.locator("a").evaluateAll(links=>links.map(a=>({
      name:a.querySelector("strong").textContent,url:a.href.split("/").at(-1),opener:a.target==="_blank"&&!a.relList.contains("noopener"),
    })))
    assert.deepEqual(links,owner.related.map(dest=>{
      const {title,offline}=records.get(dest)
      return {name:title,url:offline.slice(2),opener:false}
    }))
    assert.ok(await dialog.evaluate(d=>d.scrollWidth<=d.clientWidth&&d.getBoundingClientRect().right<=innerWidth))
    assert.equal(await page.evaluate(()=>document.activeElement.textContent),"Close")
  }
  async function loaded(name){
    await page.waitForFunction(name=>document.querySelector("#statusText")?.textContent.startsWith("Checked "+name+" ·")&&
      document.querySelector("#plot")?.dataset.renderer==="WebGPU",name)
  }
  await page.goto(file(records.get("studio-summary")))
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  await loaded("summary")
  const source=await page.inputValue("#editor")
  await page.fill("#editor",source+"\n// Private draft")
  await button.tap()
  await expectLinks("studio-summary")
  const second="studio-mean_error"
  await dialog.getByRole("link",{name:records.get(second).title}).tap()
  await loaded("mean_error")
  assert.equal(new URL(page.url()).hash,"#mean_error")
  await page.waitForFunction(()=>document.activeElement.id==="chartTitle")
  await page.goBack()
  await page.waitForFunction(()=>document.querySelector("#editor")?.value.includes("Private draft"))
  await button.focus()
  await page.keyboard.press("Enter")
  await expectLinks("studio-summary")
  await page.keyboard.press("Escape")
  assert.ok(await button.evaluate(el=>el===document.activeElement))
  const fraction="studio-std_brush_fraction"
  await page.goto(file(records.get(fraction)))
  await loaded("brush_fraction")
  await button.tap()
  await expectLinks(fraction)
  assert.deepEqual(new Set(records.get(fraction).related),
    new Set(["stream","studio-braid","studio-spiral","studio-std_histogram"]))
  await dialog.getByRole("button",{name:"Close"}).tap()
  // Chrome sends a tap's click after the touch ends, at the same point, so a
  // trigger that moves in between loses the click to whatever is there now.
  // Each selector marks the page settled: the comparison's trigger moves down
  // while the dialog is busy, and the Atlas footer moves when its feature list
  // first renders.
  for(const [id,selector] of [
    ["studio-compare",'#compareDialog[open][aria-busy="false"]'],["flow-cell","#flowStage[data-ready=true][data-backend=webgpu]"],
    ["volume-strata","#volumeStage[data-ready=true][data-backend=webgpu]"],["instruments-basin",".workspace[data-ready=true]"],
    ["stream","#stream-status[data-ready=true][data-mode=gpu]"],["atlas-moon",'#globe[aria-busy="false"]'],["proof","#stage canvas[role=img]"],
  ]){
    await page.goto(file(records.get(id)))
    await page.locator(selector).first().waitFor()
    const trigger=page.locator((id==="studio-compare"?"#compareDialog ":"")+"[data-related-studies]").first()
    await trigger.tap()
    await expectLinks(id)
    if(id==="volume-strata"){
      await dialog.getByRole("link",{name:records.get("volume").title}).tap()
      await page.waitForFunction(()=>document.getElementById("volumeDataset").value==="plume")
      await page.waitForFunction(()=>document.activeElement.id==="volumeTitle")
      await trigger.tap()
      await expectLinks("volume")
    }
    await dialog.getByRole("button",{name:"Close"}).tap()
  }
  assert.deepEqual(errors,[])
  assert.deepEqual(http,[])
  await page.close()

  const mobile=await browser.newContext({viewport:{width:320,height:730},isMobile:true,hasTouch:true})
  const site="https://viz.test/project/"
  const gallery=renderExamples(index,{pages:true}).html
  await mobile.route(site+"**",route=>{
    const path=new URL(route.request().url()).pathname.split("/").at(-1)
    if(path==="examples.html")return route.fulfill({body:gallery,contentType:"text/html"})
    if(/^viz-lang-[A-Za-z-]+\.html$/.test(path))return route.fulfill({path:resolve(directory,path),contentType:"text/html"})
    return route.fulfill({status:404,body:"Resource unused in study-link test"})
  })
  const phone=await mobile.newPage()
  phone.setDefaultTimeout(60_000)
  const snapshot=site+"examples.html?q=plume&topic=spatial&action=slice&feature=private-value"
  await phone.goto(snapshot)
  const matches=phone.locator("#matches")
  assert.match(await matches.textContent(),/^2 of /)
  assert.deepEqual(await phone.locator(".example-card:not([hidden]) a[data-example]").evaluateAll(
    items=>items.map(item=>item.dataset.example)),["volume","volume-plume-surface"])
  const card=phone.locator('a[data-example="volume"]')
  assert.ok(await card.evaluate(el=>el.getBoundingClientRect().top<innerHeight),"a narrow filtered result must start in the first viewport")
  await phone.getByRole("button",{name:"Show results"}).tap()
  assert.equal(await card.evaluate(el=>document.activeElement===el),true)
  await phone.keyboard.press("Enter")
  await phone.locator("#volumeStage[data-backend=webgpu][data-ready=true]").waitFor()
  const expectedGallery=site+"examples.html?q=plume&topic=spatial&action=slice"
  const context="q=plume&topic=spatial&action=slice"
  assert.equal(new URL(phone.url()).searchParams.get("gallery"),context)
  const back=phone.locator("#volumeGallery")
  assert.equal(await back.evaluate(el=>el.href),expectedGallery)
  // Every study page is a host, so an inline link to Gauges or Buoys keeps the gallery context.
  const carried=await phone.evaluate(()=>{
    const seen=[]
    const record=event=>{seen.push(new URL(event.target.href).searchParams.get("gallery"));event.preventDefault()}
    document.addEventListener("click",record)
    for(const name of ["Gauges","Buoys"]){
      const link=document.createElement("a")
      link.href="./viz-lang-"+name+".html"
      document.querySelector("main").append(link)
      link.click()
      link.remove()
    }
    document.removeEventListener("click",record)
    return seen
  })
  assert.deepEqual(carried,[context,context])

  await phone.getByRole("button",{name:"Related studies"}).tap()
  const related=phone.getByRole("dialog",{name:"Related studies"})
  const flow=related.getByRole("link",{name:"Oscillating double gyre",exact:true})
  assert.match(await flow.getAttribute("aria-describedby"),/^related-study-description-/)
  assert.match(await flow.ariaSnapshot(),/Oscillating double gyre/)
  assert.match(await flow.evaluate(el=>document.getElementById(el.getAttribute("aria-describedby")).textContent),/Opens in a new tab/)
  const [other]=await Promise.all([mobile.waitForEvent("page"),flow.tap()])
  await other.locator("#flowStage[data-ready=true][data-backend=webgpu]").waitFor()
  assert.equal(new URL(other.url()).searchParams.get("gallery"),context)
  assert.equal(await other.locator("#flowGallery").evaluate(a=>a.href),expectedGallery)
  await other.close()
  await related.getByRole("button",{name:"Close",exact:true}).tap()
  await back.tap()
  await phone.locator("#find").waitFor()
  assert.equal(phone.url(),expectedGallery)
  assert.equal(await phone.locator("#find").inputValue(),"plume")
  assert.equal(await phone.locator("#gallery-action").inputValue(),"slice")

  await phone.locator("#find").press("Escape")
  await phone.locator("#find").fill("symmetry")
  assert.ok(await phone.locator('a[data-example="studio-std_polar"]').isVisible())
  await phone.locator("#find").press("Escape")
  await phone.locator("#topic").selectOption("patterns")
  assert.ok(await phone.locator('a[data-example="studio-braid"]').isVisible())
  assert.ok(await phone.locator('a[data-example="studio-std_polar"]').isVisible())
  assert.ok(await phone.locator('a[data-example="studio-summary"]').isHidden())

  const unsafe=new URL(site+"viz-lang-Volume.html")
  unsafe.searchParams.set("gallery","q=duplicate&q=other&topic=invalid&action=slice&feature=hidden")
  unsafe.searchParams.set("view","data-omitted")
  await phone.goto(unsafe.href)
  await phone.locator("#volumeStage[data-ready=true][data-backend=webgpu]").waitFor()
  assert.equal(await back.evaluate(el=>el.href),site+"examples.html?action=slice")
  unsafe.searchParams.append("gallery","q=second")
  await phone.goto(unsafe.href)
  await phone.locator("#volumeStage[data-ready=true][data-backend=webgpu]").waitFor()
  assert.equal(await back.evaluate(el=>el.href),site+"examples.html")
  await mobile.close()
}finally{await browser.close()}
console.log(index.examples.length,"gallery studies,",edges,"directed links, preserved drafts, focus, sanitized gallery returns and offline touch navigation passed")
