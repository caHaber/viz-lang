import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const url=process.env.VIZ_COMPARE_URL||new URL("../../target/viz/viz-lang-Studio.html",import.meta.url).href
const iris=JSON.parse(readFileSync(new URL("../examples/iris.json",import.meta.url),"utf8"))
const source=readFileSync(new URL("../examples/paired.viz",import.meta.url),"utf8")
const browser=await launchChrome()
const errors=[]
const observation=(specimen,species,length,width)=>({specimen,species,length,width})
const fixture={
  title:"Synthetic shuffled and dropped rows",
  provenance:"Synthetic measurements in centimetres for the comparison acceptance case.",
  source,
  spec:{
    left:{chart:"sepals",key:"specimen",group:"species",rows:[
      observation("shared","A",1,10),
      observation("left-only","B",2,20),
      observation("right-only","B",null,30),
    ]},
    right:{chart:"petals",key:"specimen",group:"species",rows:[
      observation("right-only","B",9,90),
      observation("shared","A",5,50),
      observation("left-only","B",4,null),
    ]},
    shared:[true,true],
  },
}

async function open({mobile=false,hash=""}={}){
  const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1440,height:960},
    deviceScaleFactor:1,isMobile:mobile,hasTouch:mobile,acceptDownloads:true})
  page.on("pageerror",error=>errors.push(error.message))
  page.on("console",message=>{
    if(message.type()==="error"||/GPUValidationError/.test(message.text()))errors.push(message.text())
  })
  await page.goto(url+hash)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  await page.waitForFunction(()=>document.getElementById("statusText")?.textContent.startsWith("Checked "))
  if(!hash){
    if(mobile)await page.selectOption("#mobileMenu","compare")
    else await page.click("#compare")
  }
  await page.waitForFunction(()=>document.querySelector("#compareCounts")?.textContent.includes("150 matched keys"))
  return page
}
const plot=(page,side)=>page.locator("#compare"+side+"Plot canvas[role=img]")
const selected=page=>page.textContent("#compareSelectionStatus")
async function ringCenter(canvas){
  return canvas.evaluate(el=>{
    const pixels=el.getContext("2d").getImageData(0,0,el.width,el.height).data
    let count=0,sumX=0,sumY=0
    for(let i=0;i<pixels.length;i+=4){
      if(pixels[i]===222&&pixels[i+1]===69&&pixels[i+2]===0&&pixels[i+3]>240){
        sumX+=(i/4)%el.width
        sumY+=Math.floor(i/4/el.width)
        count++
      }
    }
    if(!count)return null
    const rect=el.getBoundingClientRect()
    return {x:rect.left+sumX/count*rect.width/el.width,y:rect.top+sumY/count*rect.height/el.height}
  })
}

async function exportSelection(page){
  const pending=page.waitForEvent("download")
  await page.click("#compareExport")
  const download=await pending
  assert.equal(download.suggestedFilename(),"comparison-selection.json")
  const data=JSON.parse(readFileSync(await download.path(),"utf8"))
  await download.delete()
  assert.equal(data.format,"viz-lang.comparison-selection@1")
  return data.selected
}
async function load(page,value){
  await page.locator("#compareFile").setInputFiles({
    name:"comparison.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(value)),
  })
}

// Force a navigation after both panes have checked their first inputs and
// before their initial draw has completed.
async function switchWhileDrawing(){
  const page=await browser.newPage({viewport:{width:950,height:800}})
  page.on("pageerror",e=>errors.push(e.message))
  await page.addInitScript(()=>{
    const complete=GPUQueue.prototype.onSubmittedWorkDone
    const pending=new Promise(resolve=>{window.finishCompare=resolve})
    GPUQueue.prototype.onSubmittedWorkDone=function(){
      const submitted=complete.call(this)
      if(document.querySelector('#compareDialog[open][aria-busy="true"]')&&
         document.querySelector("#compareCounts").textContent.includes("150 matched keys")){
        window.compareQueued=true
        return submitted.then(()=>pending)
      }
      return submitted
    }
  })
  await page.goto(url+"#compare")
  await page.waitForFunction(()=>window.compareQueued)
  await page.evaluate(()=>new Promise(done=>{
    addEventListener("hashchange",()=>done(),{once:true})
    location.hash="station_shift"
  }))
  await page.evaluate(()=>window.finishCompare())
  await page.locator('#compareDialog[open][aria-busy="false"]').waitFor()
  assert.match(await page.textContent("#compareCounts"),/24 matched keys/)
  assert.equal(await page.inputValue("#compareStudy"),"station_shift")
  await page.close()
}
try{
  await switchWhileDrawing()
  const page=await open()
  // Document shortcuts must never operate on an obscured private draft.
  const modalKeys=await page.evaluate(()=>{
    let downloads=0,statusChanges=0
    const download=document.querySelector("#downloadSource")
    const observer=new MutationObserver(()=>statusChanges++)
    observer.observe(document.querySelector("#statusText"),{childList:true})
    const detect=e=>{e.stopImmediatePropagation();downloads++}
    download.addEventListener("click",detect,true)
    const canceled=["s","Enter"].map(key=>!document.activeElement.dispatchEvent(
      new KeyboardEvent("keydown",{key,ctrlKey:true,bubbles:true,cancelable:true})))
    statusChanges+=observer.takeRecords().length
    observer.disconnect()
    download.removeEventListener("click",detect,true)
    return {downloads,canceled,statusChanges}
  })
  assert.deepEqual(modalKeys,{downloads:0,canceled:[true,true],statusChanges:0})
  assert.equal(await page.textContent("#compareTitle"),"One flower, two measurements")
  assert.equal(await page.textContent("#compareCounts"),"150 matched keys · 0 left only · 0 right only")
  assert.match(await page.textContent("#compareProvenance"),/Fisher.*Iris.*reversed/)
  assert.ok(await page.isChecked("#compareSharedX"))
  assert.ok(await page.isChecked("#compareSharedY"))
  const scales=await page.textContent("#compareLeftAxes")
  await page.uncheck("#compareSharedX")
  assert.notEqual(await page.textContent("#compareLeftAxes"),scales)
  await page.check("#compareSharedX")
  assert.equal(await page.textContent("#compareLeftAxes"),scales)

  const left=plot(page,"Left"),right=plot(page,"Right")
  await left.press("Home")
  assert.match(await page.textContent("#compareDetails"),/Iris-001/)
  await left.press("Enter")
  assert.equal(await selected(page),"1 selected key · 1 paired")
  assert.ok(await ringCenter(right),"the matched right observation must be drawn with a linked ring")
  const [first]=await exportSelection(page)
  assert.equal(first.key,"Iris-001")
  assert.deepEqual(first.left.axes.map(axis=>[axis.value,axis.unit]),[[iris[0].sepal,"cm"],[iris[0].sepal_width,"cm"]])
  assert.deepEqual(first.right.axes.map(axis=>[axis.value,axis.unit]),[[iris[0].petal,"cm"],[iris[0].petal_width,"cm"]])
  await left.press("ArrowRight")
  await left.press("Space")
  assert.equal(await selected(page),"2 selected keys · 2 paired")
  await page.selectOption("#compareSelected","Iris-001")
  assert.match(await page.textContent("#compareDetails"),/Iris-001/)
  await page.click("#compareClear")
  assert.equal(await selected(page),"No keys selected")
  assert.ok(await page.isDisabled("#compareExport"))

  await right.press("Home")
  await right.press("Enter")
  const [last]=await exportSelection(page)
  assert.equal(last.key,"Iris-150")
  assert.deepEqual(last.left.axes.map(axis=>axis.value),[iris.at(-1).sepal,iris.at(-1).sepal_width])

  const setosa=page.getByRole("button",{name:"setosa",exact:true})
  await setosa.click()
  assert.equal(await setosa.getAttribute("aria-pressed"),"false")
  assert.equal(await page.textContent("#compareLeftAxes"),scales,"categories must retain the checked domains")
  await left.press("Home")
  await left.press("Enter")
  assert.match(await page.textContent("#compareDetails"),/Iris-051/)
  await setosa.click()
  await left.scrollIntoViewIfNeeded()
  const box=await left.boundingBox()
  await page.mouse.move(box.x+6,box.y+box.height-6)
  await page.mouse.down()
  await page.mouse.move(box.x+box.width-6,box.y+6,{steps:10})
  await page.mouse.up()
  assert.equal(await selected(page),"150 selected keys · 150 paired")
  for(const category of await page.locator("#compareGroups button").all())await category.click()
  assert.equal(await selected(page),"No keys selected")
  assert.match(await left.getAttribute("aria-label"),/0 plotted observations/)
  assert.equal(await page.textContent("#compareLeftAxes"),scales)

  await load(page,fixture)
  await page.waitForFunction(()=>document.querySelector("#compareTitle").textContent==="Synthetic shuffled and dropped rows")
  assert.equal(await page.textContent("#compareCounts"),"1 matched key · 1 left only · 1 right only")
  await left.press("Home")
  await left.press("Enter")
  const [paired]=await exportSelection(page)
  assert.equal(paired.key,"shared")
  assert.deepEqual(paired.left.axes.map(axis=>axis.value),[1,10])
  assert.deepEqual(paired.right.axes.map(axis=>axis.value),[5,50])
  await right.press("Home")
  await right.press("Enter")
  const [unpaired]=await exportSelection(page)
  assert.equal(unpaired.key,"right-only")
  assert.equal(unpaired.left,null)
  assert.deepEqual(unpaired.right.axes.map(axis=>axis.value),[9,90])
  const invalid=structuredClone(fixture)
  invalid.spec.right.rows[2].specimen="shared"
  await load(page,invalid)
  await page.locator("#compareError").waitFor()
  assert.match(await page.textContent("#compareError"),/duplicate comparison key/i)
  assert.equal(await page.textContent("#compareCounts"),"1 matched key · 1 left only · 1 right only")
  const separate=structuredClone(fixture)
  separate.source=source.replace('title "Petals";\n    axes "Length", "Width";\n    units "cm", "cm";',
    'title "Petals";\n    axes "Length", "Width";\n    units "mm", "cm";')
  separate.title="Separate declared units"
  separate.spec.shared=[false,true]
  await load(page,separate)
  await page.waitForFunction(()=>document.querySelector("#compareTitle").textContent==="Separate declared units")
  assert.match(await page.textContent("#compareRightAxes"),/Length \(mm\)/)
  await page.locator("#compareSharedX").click()
  assert.equal(await page.isChecked("#compareSharedX"),false)
  assert.match(await page.textContent("#compareError"),/identical declared units/)
  await left.press("Escape")
  assert.equal(await page.locator("#compareDialog").isVisible(),false)
  await page.waitForFunction(()=>document.activeElement.id==="compare")
  await page.close()

  const mobile=await open({mobile:true,hash:"#compare"})
  assert.match(await mobile.textContent("#compareLeftRenderer"),/WebGPU/)
  assert.ok(await mobile.locator("#compareDialog").evaluate(el=>el.scrollWidth<=el.clientWidth))
  const mobileLeft=plot(mobile,"Left"),mobileRight=plot(mobile,"Right")
  assert.ok((await mobileRight.boundingBox()).y>(await mobileLeft.boundingBox()).y)
  const overview=mobile.locator("#compareSetupSummary")
  assert.equal(await mobile.locator("#compareSetup").getAttribute("open"),null)
  async function checkPairVisible(){
    assert.ok(await mobile.locator("#compareDialog").evaluate(dialog=>{
      const surface=dialog.getBoundingClientRect()
      return [...dialog.querySelectorAll(".compare-plot,#compareDetails")].every(el=>{
        const rect=el.getBoundingClientRect()
        return rect.top>=surface.top&&rect.bottom<=surface.bottom&&rect.bottom<=innerHeight
      })
    }),"Both charts and their paired readings must fit on the phone")
  }
  await checkPairVisible()
  await mobileLeft.scrollIntoViewIfNeeded()
  await mobileLeft.press("Home")
  const point=await ringCenter(mobileLeft)
  assert.ok(point)
  await mobile.touchscreen.tap(point.x,point.y)
  assert.equal(await selected(mobile),"1 selected key · 1 paired")
  assert.equal(await mobile.locator("#compareDetails .compare-observation").count(),2)
  assert.match(await mobile.textContent("#compareDetails"),/Sepals.*cm.*Petals.*cm/)
  await checkPairVisible()
  if(process.env.VIZ_STUDY_FIX_SHOTS)await mobile.locator("#compareDialog").screenshot({
    path:resolve(process.env.VIZ_STUDY_FIX_SHOTS,"compare-phone-pair.png"),
  })
  await mobile.click("#compareClear")
  await overview.press("Enter")
  assert.equal(await mobile.locator("#compareSetup").getAttribute("open"),"")
  await mobile.click("#compareBrush")
  await overview.press("Enter")
  await mobileLeft.scrollIntoViewIfNeeded()
  const mobileBox=await mobileLeft.boundingBox()
  const cdp=await mobile.context().newCDPSession(mobile)
  const touch=(type,coords)=>cdp.send("Input.dispatchTouchEvent",{type,touchPoints:coords?[{...coords,id:1}]:[]})
  await touch("touchStart",{x:mobileBox.x+7,y:mobileBox.y+mobileBox.height-7})
  await touch("touchMove",{x:mobileBox.x+mobileBox.width-7,y:mobileBox.y+7})
  await touch("touchEnd")
  await mobile.waitForFunction(()=>document.querySelector("#compareSelectionStatus").textContent==="150 selected keys · 150 paired")
  await cdp.detach()
  await mobile.click("#compareClose")
  assert.equal(await mobile.locator("#compareDialog").isVisible(),false)
  await mobile.close()
  const unavailable=await browser.newPage()
  unavailable.on("pageerror",error=>errors.push(error.message))
  await unavailable.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await unavailable.goto(url+"#compare")
  await unavailable.locator("#compareDialog[open]").waitFor()
  for(const side of ["Left","Right"]){
    const pane=unavailable.locator("#compare"+side+"Plot")
    await pane.getByRole("alert").waitFor()
    assert.match(await pane.textContent(),/WebGPU/i)
    assert.equal(await pane.locator("canvas,svg,img").count(),0)
  }
  await unavailable.waitForFunction(()=>document.querySelector("#compareCounts").textContent.includes("150 matched keys"))
  assert.ok(await unavailable.locator("#compareBrush").isDisabled())
  await unavailable.locator("#compareClose").click()
  await unavailable.close()
  assert.deepEqual(errors,[])
  console.log("Studio comparison checked keys, units, categories, pointer, keyboard, touch and export passed")
}finally{await browser.close()}
