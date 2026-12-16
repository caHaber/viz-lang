// Run with node viz/tests/studio.mjs after installing viz's dev dependencies.
// The desktop test requires Chrome with a working WebGPU adapter. The mobile
// run explicitly disables that API to exercise the independent Canvas path.
import {buildStandalone} from "./build.mjs"
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {launchChrome} from "./chrome.mjs"
import {palettes} from "../web/palettes.js"

const root=new URL("../../",import.meta.url)
buildStandalone()
const pageURL=new URL("target/viz/viz-lang-Studio.html",root)
const iris=JSON.parse(readFileSync(new URL("viz/examples/iris.json",root)))
const examples={
  summary:3,means:6,profile:194,area_plot:242,petals:150,lengths:16,
  field:361,shares:4,terrain:2401,flowers:150,coil:241,multiplication:81,
  polar:730,trajectory:722,quartiles:9,normalize:2401,
}

async function checked(page,name){
  await page.waitForFunction(name=>{
    const el=document.getElementById("runStatus")
    return el.classList.contains("error")||
      document.getElementById("statusText").textContent.startsWith("Checked "+name+" · ")
  },name,{timeout:process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"?60_000:10_000}).catch(async err=>{
    const state=await page.evaluate(()=>({
      sample:document.getElementById("mobileMenu")?.value,
      status:document.getElementById("statusText")?.textContent,
      renderer:document.getElementById("plot")?.dataset.renderer,
    })).catch(()=>null)
    throw Error(`Expected checked chart ${name}, got ${JSON.stringify(state)}`,{cause:err})
  })
  const status=await page.textContent("#statusText")
  assert.ok(status.startsWith("Checked "+name+" · "),status)
}

async function file(page,selector,filename){
  const event=page.waitForEvent("download")
  await page.click(selector)
  const item=await event
  assert.equal(item.suggestedFilename(),filename)
  const bytes=readFileSync(await item.path())
  await item.delete()
  return bytes
}

// Verify pixels in the actual exported PNG below the legend. Its overlay alone
// can look healthy even when a WebGPU presentation texture was cleared early.
async function png(page,name,palette){
  const bytes=await file(page,"#png",name+".png")
  assert.equal(bytes.toString("hex",0,8),"89504e470d0a1a0a")
  const result=await page.evaluate(async({bytes,inks})=>{
    const image=await createImageBitmap(new Blob([Uint8Array.from(atob(bytes),c=>c.charCodeAt(0))]))
    const {width,height}=image
    const context=new OffscreenCanvas(width,height).getContext("2d")
    context.drawImage(image,0,0)
    image.close()
    const pixels=context.getImageData(0,64,width,height-64).data
    const counts=inks.map(()=>0)
    const rgb=inks.map(v=>[1,3,5].map(i=>parseInt(v.slice(i,i+2),16)))
    for(let i=0;i<pixels.length;i+=4){
      const ink=rgb.findIndex(([r,g,b])=>Math.abs(pixels[i]-r)<=3 &&
        Math.abs(pixels[i+1]-g)<=3 && Math.abs(pixels[i+2]-b)<=3)
      if(ink>=0)counts[ink]++
    }
    return {width,height,counts}
  },{bytes:bytes.toString("base64"),inks:palettes[palette].slice(0,4)})
  assert.ok(result.width>=280 && result.height>=304)
  assert.ok(result.counts[0]>50,"PNG has no plotted marks: "+result.counts)
  return result.counts
}

async function select(page,name,mobile=false){
  if(mobile)await page.selectOption("#mobileMenu",name)
  else await page.click(`[data-sample="${name}"]`)
  await checked(page,name==="normalize"?"terrain":name)
  assert.equal(await page.getAttribute(`[data-sample="${name}"]`,"aria-pressed"),"true")
}

async function gallery(page,mobile){
  const renderer=mobile?"Canvas 2D":"WebGPU"
  await checked(page,"summary")
  assert.equal(await page.getAttribute("#plot","data-renderer"),renderer)
  assert.equal(await page.inputValue("#mobileMenu"),"summary")
  assert.match(await page.textContent("#legend"),/setosa.*1\.46[0-9]* ± 0\.17/)
  assert.match(await page.textContent("#statusText"), /150 input rows/)
  assert.ok((await page.inputValue("#editor")).includes("group_by(species)"))
  const overlay=page.locator("#plot canvas[role=img]")
  await overlay.press("ArrowRight")
  assert.match(await page.textContent("#plot>div"),/setosa[\s\S]*1\.46[0-9]* ± 0\.17/i)
  assert.equal(await page.textContent("#selection"),"Mark 1")
  await overlay.press("Escape")
  await png(page,"summary","coast")
  if(mobile) await page.tap("#openHelp")
  else await page.click("#openHelp")
  assert.ok(await page.isVisible("#help"))
  await page.keyboard.press("Escape")
  assert.equal(await page.isVisible("#help"),false)

  for(const [name,count] of Object.entries(examples)){
    await select(page,name,mobile)
    assert.equal(await page.getAttribute("#plot","data-renderer"),renderer)
    const samples=await page.textContent("#counts")
    assert.equal(parseInt(samples.replaceAll(",","")),count,name+" · "+samples)
    assert.match(await page.inputValue("#editor"),/missing (reject|gap|drop);/)
    assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth))
  }
  await select(page,"means",mobile)
  const key=page.locator('[data-series="0"]')
  if(mobile) await key.tap()
  else await key.click()
  assert.equal(await key.getAttribute("aria-pressed"),"false")
  assert.match(await page.textContent("#counts"),/^3 marks/)
  assert.ok(await page.isDisabled('[data-series="1"]'))
  await key.click()
  assert.match(await page.textContent("#counts"),/^6 marks/)
  await overlay.press("ArrowRight")
  assert.match(await page.textContent("#plot>div"),/setosa/i)
  await overlay.press("Escape")
  assert.equal(await page.isVisible("#plot>div"),false)

  await select(page,"terrain",mobile)
  assert.ok(await page.isVisible("#cameraTools"))
  const evaluation=await page.textContent("#compute")
  console.log("Studio",mobile?"mobile":"desktop",renderer,"·",evaluation)
  assert.match(evaluation,/Wasm|WebGPU compute/)
  if(mobile) await page.tap('[data-theme="kiln"]')
  else await page.click('[data-theme="kiln"]')
  const count=async()=> (await png(page,"terrain","kiln")).reduce((a,b)=>a+b)
  const initial=await count()
  if(mobile) await page.tap("#zoomIn")
  else await page.click("#zoomIn")
  assert.ok((await count())>initial*1.15,"zoom should enlarge the mesh")
  await page.click("#home")
  assert.ok(Math.abs((await count())/initial-1)<0.05)
  await page.click('[data-theme="coast"]')
  const coast=await png(page,"terrain","coast")
  assert.ok(coast.every(n=>n>25),"missing surface bands "+coast)
  await overlay.press("Shift+ArrowRight")
  assert.equal(await page.textContent("#selection"),"Mark 1")
  await overlay.press("Escape")
  for(let i=0;i<5;i++)await overlay.press("ArrowUp")
  const rotated=await png(page,"terrain","coast")
  assert.ok(rotated.some((n,i)=>Math.abs(n/coast[i]-1)>.1),"camera should change the mesh projection")
  await overlay.press("Home")
}

async function edits(page){
  await select(page,"summary")
  const source=await page.inputValue("#editor")
  await page.locator("#sourceTab").press("ArrowRight")
  assert.equal(await page.getAttribute("#dataTab","aria-selected"),"true")
  assert.deepEqual(JSON.parse(await page.inputValue("#editor")),iris)
  const dataFile=await file(page,"#downloadSource","summary.json")
  assert.deepEqual(JSON.parse(dataFile),iris)
  await page.click("#sourceTab")
  const edited=source.replace("Petal length by species","Group estimates")
  await page.fill("#editor",edited)
  await page.waitForFunction(()=>document.getElementById("chartTitle").textContent==="Group estimates")
  assert.equal((await file(page,"#downloadSource","summary.viz")).toString(),edited)
  await page.uncheck("#live")
  await page.fill("#editor",edited.replace("missing reject;",""))
  await page.locator("#editor").press("Control+Enter")
  await page.locator("#runStatus.error").waitFor()
  assert.match(await page.textContent("#statusText"),/missing/i)
  assert.equal(await page.textContent("#chartTitle"),"Group estimates")
  await png(page,"summary","coast")
  await select(page,"profile")
  await page.click('[data-sample="summary"]')
  assert.equal(await page.textContent("#chartTitle"),"Group estimates")
  assert.ok(!(await page.inputValue("#editor")).includes("missing reject;"))
  await page.click("#reset")
  await checked(page,"summary")
  assert.equal(await page.inputValue("#editor"),source)
  await page.click("#undo")
  assert.equal(await page.inputValue("#editor"),edited.replace("missing reject;",""))
  await page.click("#reset")
  await checked(page,"summary")
  await page.click("#dataTab")
  await page.fill("#editor","[")
  await page.click("#run")
  await page.locator("#runStatus.error").waitFor()
  assert.match(await page.textContent("#statusText"),/Data/)
  assert.equal(await page.textContent("#chartTitle"),"Petal length by species")
  await page.click("#reset")
  await checked(page,"summary")
}

async function imports(page){
  const input=(name,text)=>({name,mimeType:"text/plain",buffer:Buffer.from(text)})
  const upload=(...files)=>page.setInputFiles("#file",files)
  const program=`pub chart sized(t: f64, v: f64) {
    title "Results";
    missing gap;
    rows |> line(t, v) as "Signal";
}`
  await upload(input("sized.viz",program),
               input("values.csv",'t,v,name\r\n0,1,"A, flower"\r\n1,,"on ""a""\nline"\r\n2,3e1,"001"\r\n'))
  await checked(page,"sized")
  assert.equal(await page.textContent("#chartTitle"),"Results")
  assert.match(await page.textContent("#counts"),/^2 marks/)
  await page.click("#dataTab")
  const parsed=await page.inputValue("#editor")
  assert.deepEqual(JSON.parse(parsed),[
    {t:0,v:1,name:"A, flower"},
    {t:1,v:null,name:'on "a"\nline'},
    {t:2,v:30,name:"001"},
  ])
  await upload(input("bad.csv","t,v\n1,2,3"))
  await page.locator("#runStatus.error").waitFor()
  assert.equal(await page.inputValue("#editor"),parsed)
  assert.match(await page.textContent("#statusText"),/CSV row 2/)
  await upload(input("new.json","[[0,1],[1,2],[2,3],[3,4]]"))
  await checked(page,"sized")
  assert.match(await page.textContent("#counts"),/^4 marks/)
  await page.click("#sourceTab")
  assert.equal(await page.inputValue("#editor"),program)
  await upload(input("two.viz",program+"\n"+program.replace("sized","other")))
  await page.locator("#runStatus.error").waitFor()
  assert.equal(await page.textContent("#chartTitle"),"Results")
  await page.click("#dataTab")
  assert.equal(await page.inputValue("#editor"),"[[0,1],[1,2],[2,3],[3,4]]")
}

const browser=await launchChrome()
try{
  for(const mobile of [false,true]){
    const page=await browser.newPage({
      viewport:mobile?{width:375,height:812}:{width:1440,height:940},
      deviceScaleFactor:1,isMobile:mobile,hasTouch:mobile,acceptDownloads:true,
    })
    const errors=[]
    page.setDefaultTimeout(10000)
    page.on("pageerror",e=>errors.push(e.message))
    page.on("console",m=>{
      if(m.type()==="error" || /GPUValidationError|validation error|uncaptured error/i.test(m.text()))
        errors.push(m.text().slice(0,500))
    })
    page.on("request",r=>{if(/^https?:/.test(r.url()))errors.push("Offline document requested "+r.url())})
    if(mobile) await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
    try{
      await page.goto(pageURL.href)
      await gallery(page,mobile)
      if(!mobile){await edits(page);await imports(page)}
      assert.deepEqual(errors,[])
    }finally{
      if(errors.length)console.error(errors)
      await page.close()
    }
  }
}finally{await browser.close()}
console.log("Studio examples, live edits, restoration, CSV, JSON, source and PNG exports passed")
