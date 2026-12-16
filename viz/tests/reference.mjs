import assert from "node:assert/strict"
import {launchChrome} from "./chrome.mjs"
import {makeReferenceRows,referenceLinkData,referenceLinkSelection,referenceDistribution,referenceEqualTail} from "../web/reference.js"

const examples={scatter:2048,surface:1089,interference:1089,braid:2048,spiral:2048}
for(const [name,length] of Object.entries(examples)){
  const sample=makeReferenceRows(name)
  assert.equal(sample.rows.length,length)
  assert.ok(sample.rows.every(row=>row.every(Number.isFinite)))
  assert.deepEqual(makeReferenceRows(name),sample)
}
const data=referenceLinkData({axes:["A","B","C"],series:[{points:[[1,2,3],null,[2,4,9],[3,6,15]]}]},
  {projection:["x","y"],histogram:"z",bins:4},(value,bins)=>Math.min(Math.floor(value*bins),bins-1))
assert.deepEqual(data.totals,[1,0,1,1])
assert.deepEqual(referenceLinkSelection(data,
  (x,y,z,left,bottom,right,top,low,high)=>x>=left&&x<=right&&y>=bottom&&y<=top&&z>=low&&z<=high,
  [.5,.5,1,1],[.5,.5]),{bins:[0,0,1,0],indices:[2]})

assert.deepEqual(referenceDistribution([1,0,1,1],[0,0,1,0],false),{totals:[1,0,1,1],selected:[0,0,1,0],scale:1})
assert.deepEqual(referenceDistribution([1,0,1,1],[0,0,1,0],true),{totals:[1,1,2,3],selected:[0,0,1,1],scale:3})
const rank=(count,numerator)=>(count*numerator+9n)/10n
assert.deepEqual(referenceEqualTail([0,2,0,1],rank),{count:3,bins:[2,2,4]})
assert.deepEqual(referenceEqualTail([0,0,0],()=>assert.fail("must not rank empty counts")),{count:0,bins:null})

const studio=process.env.VIZ_REFERENCE_URL||new URL("../../target/viz/viz-lang-Studio.html",import.meta.url).href
const browser=await launchChrome()
const errors=[],metrics={}
async function pageFor(hash,mobile=false){
  const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1360,height:960},
    deviceScaleFactor:1,isMobile:mobile,hasTouch:mobile})
  page.on("pageerror",error=>errors.push(error.message))
  page.on("console",message=>{if(message.type()==="error")errors.push(message.text())})
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(studio+"#"+hash)
  return page
}

async function openSample(page,name,measurement=name){
  const button=page.locator("#openReferenceSample")
  await page.locator("#plot[data-availability=preview]").waitFor()
  await page.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("Source checked"))
  const source=await page.inputValue("#editor")
  assert.match(source,/performance\s*\{/)
  assert.match(source,/resident gpu/)
  assert.ok(await page.isDisabled("#png"),"the original scene cannot report a Canvas result")
  await button.click()
  const dialog=page.locator("#referenceDialog")
  await dialog.waitFor()
  try{
    await page.waitForFunction(()=>document.getElementById("referenceDialog").dataset.ready==="true",null,{timeout:60_000})
  }catch(error){
    throw Error(await page.textContent("#referenceStatus"),{cause:error})
  }
  assert.match(await page.textContent("#referencePolicy"),/still requires WebGPU/)
  assert.equal(await page.textContent("#referenceStatus"),
    examples[name].toLocaleString("en-US")+" sampled rows · Wasm f64 projection · Canvas 2D")
  assert.ok(await page.locator("#referencePlot canvas").first().evaluate(canvas=>!!canvas.getContext("2d")))
  assert.equal(await page.inputValue("#editor"),source)
  assert.ok(await page.isDisabled("#png"))
  assert.equal(await page.locator("#referenceLinked").isVisible(),name==="braid"||name==="spiral")
  metrics[measurement]=await page.textContent("#referenceTiming")
  return dialog
}

async function count(page){
  const text=await page.textContent("#referenceCount")
  return Number(text.split(" / ")[0].replaceAll(",",""))
}
const table=page=>page.locator("#referenceBinRows tr").evaluateAll(rows=>rows.map(row=>[Number(row.cells[1].textContent),Number(row.cells[2].textContent)]))
const markerRows=page=>page.locator("#referenceMarkerReport tbody tr").evaluateAll(rows=>rows.map(row=>[...row.cells].map(cell=>cell.textContent)))
function expectedMarkers(counts){
  return ["All","Brushed"].map((label,column)=>{
    const ranks=counts.flatMap((count,bin)=>Array(count[column]).fill(bin+1))
    return [label,String(ranks.length),...[.1,.5,.9].map(p=>ranks.length?String(ranks[Math.ceil(ranks.length*p)-1]):"—")]
  })
}
const prefix=rows=>{
  const sum=[0,0]
  return rows.map(([all,brushed])=>[sum[0]+=all,sum[1]+=brushed])
}
const selectedReady=page=>page.waitForFunction(()=>document.getElementById("referenceDialog").dataset.selectionReady==="true")
const drag=async(page,locator,a,b)=> {
  await locator.scrollIntoViewIfNeeded()
  const box=await locator.boundingBox()
  await page.mouse.move(box.x+box.width*a[0],box.y+box.height*a[1])
  await page.mouse.down()
  await page.mouse.move(box.x+box.width*b[0],box.y+box.height*b[1],{steps:8})
  await page.mouse.up()
  await selectedReady(page)
}

try{
  const page=await pageFor("scatter")
  for(const name of Object.keys(examples)){
    if(name!=="scatter")await page.click('[data-sample="'+name+'"]')
    const dialog=await openSample(page,name)
    const chart=page.locator("#referencePlot canvas[role=img]")
    await chart.press(name==="scatter"?"ArrowRight":"Shift+ArrowRight")
    assert.match(await page.textContent("#referenceInspect"),/[-\d]+/)
    if(name==="braid"||name==="spiral"){
      await selectedReady(page)
      assert.equal(await count(page),2048)
      const projection=page.locator("#referenceProjection"),histogram=page.locator("#referenceHistogram")
      await drag(page,projection,[.19,.18],[.49,.82])
      const brushed=await count(page)
      assert.ok(brushed>0&&brushed<2048,name+" projection brush")
      await histogram.press("ArrowRight")
      await selectedReady(page)
      const sliced=await count(page)
      assert.ok(sliced<brushed,name+" keyboard slice")
      await histogram.press("Shift+ArrowRight")
      await selectedReady(page)
      assert.ok(await count(page)>=sliced,name+" enlarged keyboard slice")
      const beforeMode=await count(page)
      const sliceRange=await page.textContent("#referenceHistogramRange")
      await page.locator("#referenceDistributionDetails summary").press("Enter")
      await page.locator("#referenceBinRows tr").first().waitFor()
      const ordinary=await table(page)
      const markers=page.getByRole("button",{name:"Equal-tail markers"})
      assert.equal(await markers.getAttribute("aria-pressed"),"false")
      assert.ok(await page.locator("#referenceMarkerReport").isHidden())
      const noMarkers=await histogram.evaluate(canvas=>canvas.toDataURL())
      await markers.press("Enter")
      await page.getByRole("table",{name:"Equal-tail percentile bins"}).waitFor()
      assert.equal(await markers.getAttribute("aria-pressed"),"true")
      assert.deepEqual(await markerRows(page),expectedMarkers(ordinary))
      assert.notEqual(await histogram.evaluate(canvas=>canvas.toDataURL()),noMarkers)
      assert.equal(await page.getByRole("columnheader",{name:"10th percentile bin"}).count(),1)
      const distribution=page.locator("#referenceDistributionMode")
      await distribution.press("End")
      await selectedReady(page)
      assert.equal(await distribution.inputValue(),"cumulative")
      assert.equal(await count(page),beforeMode)
      assert.equal(await page.textContent("#referenceHistogramRange"),sliceRange)
      assert.deepEqual(await table(page),prefix(ordinary))
      assert.deepEqual(await markerRows(page),expectedMarkers(ordinary))
      assert.deepEqual((await table(page)).at(-1),[2048,beforeMode])
      assert.equal(await page.textContent("#referenceDistributionEndpoint"),"Endpoint · "+
        new Intl.NumberFormat("en-US",{style:"percent",maximumFractionDigits:2}).format(beforeMode/2048)+" brushed")
      assert.match(await page.textContent("#referenceAnnouncement"),/^Cumulative\./)
      await distribution.press("Home")
      await selectedReady(page)
      assert.deepEqual(await table(page),ordinary)
      assert.deepEqual(await markerRows(page),expectedMarkers(ordinary))
      assert.ok(await page.locator("#referenceDistributionEndpoint").isHidden())
      await page.locator("#referenceDistributionDetails summary").press("Enter")
      await page.click("#referenceClear")
      await selectedReady(page)
      assert.equal(await count(page),2048)
      const cleared=await markerRows(page)
      assert.deepEqual(cleared[0].slice(1),cleared[1].slice(1))
      await drag(page,histogram,[.21,.55],[.31,.55])
      assert.ok(await count(page)<2048,name+" histogram drag")
      const slicedMarkers=await markerRows(page)
      assert.deepEqual(slicedMarkers[0],cleared[0])
      assert.equal(Number(slicedMarkers[1][1]),await count(page))
      await markers.press("Space")
      await selectedReady(page)
      assert.ok(await page.locator("#referenceMarkerReport").isHidden())
      const brushTiming=await page.textContent("#referenceBrushTime")
      assert.match(brushTiming,/Latest Wasm selection and count: [\d.]+ ms/)
      metrics[name]+=" · "+brushTiming
    }
    await chart.press("Escape")
    await dialog.waitFor({state:"hidden"})
    assert.equal(await page.locator("#plot").getAttribute("data-availability"),"preview")
  }

  // Changing the checked helper in a Studio draft must change the reference
  // result. An independent JavaScript reimplementation would fail this case.
  await page.click('[data-sample="braid"]')
  await page.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("Source checked"))
  const braid=await page.inputValue("#editor")
  const changed=braid.replace(/(fn linked_selected\([^{}]*?\)\s*->\s*bool\s*\{)\s*[^{}]+(\})/s,"$1\n    false\n$2")
  assert.notEqual(changed,braid)
  await page.fill("#editor",changed)
  await page.click("#run")
  await openSample(page,"braid","braid-edited")
  await selectedReady(page)
  assert.equal(await count(page),0,"the reference must invoke the edited checked Wasm predicate")
  await page.getByRole("button",{name:"Equal-tail markers"}).click()
  await page.locator("#referenceMarkerReport").waitFor()
  const emptyMarkers=await markerRows(page)
  assert.equal(emptyMarkers[0][1],"2048")
  assert.deepEqual(emptyMarkers[1],["Brushed","0","—","—","—"])
  assert.equal(await page.getByRole("cell",{name:"No bin for an empty sample"}).count(),3)
  assert.equal(await page.inputValue("#editor"),changed)
  await page.click("#referenceClose")

  const customBin=braid.replace(/(kernel linked_bin\([^{}]*?\)\s*->\s*f64\s*\{)\s*[^{}]+(\})/s,"$1\n    0.0\n$2")
  assert.notEqual(customBin,braid)
  await page.fill("#editor",customBin)
  await page.click("#run")
  await openSample(page,"braid","braid-custom-bin")
  await selectedReady(page)
  assert.ok(await page.locator("#referenceEqualTail").isHidden(),"edited bin definitions cannot show stock markers")
  await page.click("#referenceClose")
  await page.close()

  const mobile=await pageFor("spiral",true)
  await openSample(mobile,"spiral","spiral-mobile")
  await selectedReady(mobile)
  assert.ok(await mobile.locator("#referenceDialog").evaluate(el=>el.scrollWidth<=el.clientWidth))
  await mobile.locator("#referenceDistributionMode").selectOption("cumulative")
  await selectedReady(mobile)
  await mobile.locator("#referenceDistributionDetails summary").tap()
  await mobile.locator("#referenceBinRows tr").first().waitFor()
  await mobile.getByRole("button",{name:"Equal-tail markers"}).tap()
  await mobile.locator("#referenceMarkerReport").waitFor()
  assert.ok(await mobile.locator("#referenceDialog").evaluate(el=>el.scrollWidth<=el.clientWidth))
  const histogram=mobile.locator("#referenceHistogram")
  await histogram.scrollIntoViewIfNeeded()
  const box=await histogram.boundingBox()
  const cdp=await mobile.context().newCDPSession(mobile)
  const touch=(type,point)=>cdp.send("Input.dispatchTouchEvent",{type,touchPoints:point?[{...point,id:3}]:[]})
  await touch("touchStart",{x:box.x+box.width*.33,y:box.y+box.height/2})
  await touch("touchMove",{x:box.x+box.width*.55,y:box.y+box.height/2})
  await touch("touchEnd")
  await selectedReady(mobile)
  const touched=await count(mobile)
  assert.ok(touched>0&&touched<2048)
  assert.deepEqual((await table(mobile)).at(-1),[2048,touched])
  const cumulative=await table(mobile)
  const ordinary=cumulative.map(([all,brushed],i)=>[all-(cumulative[i-1]?.[0]??0),brushed-(cumulative[i-1]?.[1]??0)])
  assert.deepEqual(await markerRows(mobile),expectedMarkers(ordinary))
  await cdp.detach()
  await mobile.close()
  assert.deepEqual(errors,[])
  console.log("Studio reduced reference samples, checked scalar Wasm selection, Canvas, keyboard, pointer and touch passed")
  console.log(JSON.stringify(metrics))
}finally{await browser.close()}
