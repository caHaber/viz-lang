import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const browserOverride=process.env.VIZ_STUDIO_ARROW_URL
const bundle=browserOverride?
  (URL.canParse(browserOverride)?browserOverride:pathToFileURL(resolve(browserOverride)).href):
  new URL("target/viz/viz-lang-Studio.html",root).href
const wasm=process.env.VIZ_STUDIO_ARROW_WASM||new URL("target/viz/viz.wasm",root)
const assets=process.env.VIZ_STUDIO_ARROW_ASSETS?
  pathToFileURL(resolve(process.env.VIZ_STUDIO_ARROW_ASSETS)+"/"):new URL("target/viz/gallery-data/",root)
const runtime=await createRuntime(readFileSync(wasm),{compute:"wasm"})
const browser=await launchChrome()
const errors=[]
const digest=bytes=>createHash("sha256").update(bytes).digest("hex")

// Compare record-batch bodies separately from schema metadata, so stripping
// the definition tag cannot mask any change to packed values after an edit.
function recordBodies(bytes){
  const hash=createHash("sha256")
  let offset=0,records=0
  while(offset<bytes.length){
    assert.equal(bytes.readUInt32LE(offset),0xffffffff,"expected Arrow IPC stream continuation")
    const length=bytes.readUInt32LE(offset+4)
    offset+=8
    if(!length)break
    assert.ok(offset+length<=bytes.length)
    const table=offset+bytes.readUInt32LE(offset)
    const directory=table-bytes.readInt32LE(table)
    const field=(index)=>4+2*index+2<=bytes.readUInt16LE(directory)?bytes.readUInt16LE(directory+4+2*index):0
    const header=field(1),body=field(3)
    const size=body?Number(bytes.readBigUInt64LE(table+body)):0
    offset+=length
    assert.ok(Number.isSafeInteger(size)&&offset+size<=bytes.length)
    // Arrow MessageHeader enum value 3 is RecordBatch.
    if(header&&bytes[table+header]===3){
      hash.update(bytes.subarray(offset,offset+size))
      records++
    }
    offset+=size
  }
  assert.equal(offset,bytes.length)
  assert.ok(records)
  return {records,sha256:hash.digest("hex")}
}

async function open(name,mobile=false){
  const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1360,height:900},
    isMobile:mobile,hasTouch:mobile,acceptDownloads:true})
  page.setDefaultTimeout(18_000)
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(()=>{
    Object.defineProperty(navigator,"gpu",{value:undefined})
    const instantiate=WebAssembly.instantiate
    window.generatedTables=[]
    WebAssembly.instantiate=async function(...args){
      const loaded=await instantiate.apply(this,args)
      const api=(loaded.instance??loaded).exports
      if(!api.dense_open)return loaded
      const exports={...api,dense_open(words){generatedTables.push(words);return api.dense_open(words)}}
      return {module:loaded.module,instance:{exports}}
    }
  })
  await page.goto(bundle+"#"+name)
  return page
}
async function save(page,selector,filename,mobile=false){
  const control=page.locator(selector)
  const [download]=await Promise.all([page.waitForEvent("download"),mobile?control.tap():control.press("Enter")])
  assert.equal(download.suggestedFilename(),filename)
  const bytes=readFileSync(await download.path())
  await download.delete()
  return bytes
}
const checked=(page,name)=>page.waitForFunction(name=>
  document.querySelector("#statusText")?.textContent.startsWith("Checked "+name+" · "),name)
const recipe=page=>page.locator("#editor").inputValue()
const field=(name,unit)=>({metadata:{unit},name,type:"F32"})
const names=[
  ["envelope",100_000,[field("sample","sample"),field("signal","mV")]],
  ["tide_watch",86_400,[field("hour","h"),field("level","m"),field("lower","m"),field("upper","m")]],
]
const all={}
try{
  for(const [name,rows,columns] of names){
    const mobile=name==="tide_watch"
    const page=await open(name,mobile)
    await page.locator("#plot [data-webgpu-error]").waitFor()
    await page.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("Source checked"))
    assert.equal(await page.locator("#plot canvas").count(),0)
    assert.equal(await page.locator("#png").isDisabled(),true)
    assert.deepEqual(await page.evaluate(()=>generatedTables),[])
    const original=await page.locator("#editor").inputValue()
    assert.ok(await page.locator("#saveArrow").isHidden())
    if(mobile)await page.locator("#dataTab").tap()
    else await page.locator("#sourceTab").press("ArrowRight")
    assert.equal(await page.locator("#dataTab").getAttribute("aria-selected"),"true")
    const before=await recipe(page)
    assert.equal(JSON.parse(before).rows,rows)
    assert.deepEqual(await page.evaluate(()=>generatedTables),[rows*columns.length])
    assert.equal(await page.locator("#editor").evaluate(el=>el.readOnly),true)
    const input=await save(page,"#saveArrow",name+".arrows",mobile)
    const reference=readFileSync(new URL(name+".arrows",assets))
    assert.equal(digest(input),digest(reference),"the shipped fixture and Studio export must match byte for byte")
    const metadata=await runtime.inspectArrow(input)
    const definition=runtime.compiler.check(original).definitions[name]
    assert.deepEqual(metadata.columns,columns)
    assert.equal(metadata.rows,rows)
    assert.equal(metadata.metadata["viz.definition"],definition.id)
    assert.equal(metadata.metadata["viz.recipe"],JSON.parse(before).recipe)
    assert.equal(await recipe(page),before)
    assert.equal((await save(page,"#downloadSource",name+"-recipe.json",mobile)).toString(),before)
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
    if(!mobile){
      await page.locator("#dataTab").press("ArrowLeft")
      assert.equal(await recipe(page),original)
      const edited=original.replace('title "Sensor trace with extrema preserved"','title "Private sensor draft"')
      assert.notEqual(edited,original)
      await page.locator("#live").uncheck()
      await page.locator("#editor").fill(edited)
      await page.locator("#sourceTab").press("ArrowRight")
      const unpinned=await save(page,"#saveArrow",name+".arrows")
      const draft=await runtime.inspectArrow(unpinned)
      assert.equal(Object.hasOwn(draft.metadata,"viz.definition"),false)
      assert.deepEqual(draft.metadata,Object.fromEntries(Object.entries(metadata.metadata).filter(([key])=>key!=="viz.definition")))
      assert.deepEqual(draft.columns,metadata.columns)
      assert.equal(draft.rows,metadata.rows)
      assert.deepEqual(recordBodies(unpinned),recordBodies(input))
      assert.equal(await recipe(page),before)
      await page.locator("#dataTab").press("ArrowLeft")
      assert.equal(await recipe(page),edited)
      await page.locator("#file").setInputFiles({
        name:"private-input.json",mimeType:"application/json",buffer:Buffer.from("[[0,1],[1,2]]"),
      })
      await checked(page,name)
      await page.locator("#sourceTab").press("ArrowRight")
      assert.equal(await recipe(page),"[[0,1],[1,2]]")
      assert.ok(await page.locator("#saveArrow").isHidden())
    }else{
      await page.locator("#file").setInputFiles({
        name:"private-input.arrows",mimeType:"application/vnd.apache.arrow.stream",buffer:input,
      })
      await checked(page,name)
      await page.locator("#dataTab").tap()
      assert.ok(await page.locator("#saveArrow").isHidden())
      assert.equal(digest(await save(page,"#downloadSource","private-input.arrows",true)),digest(input))
    }
    assert.equal(await page.locator("#plot [data-webgpu-error]").count(),1)
    assert.equal(await page.locator("#plot canvas").count(),0)
    all[name]={rows,batches:metadata.batches,bytes:input.length,sha256:digest(input)}
    await page.close()
  }

  const dense=await open("surface")
  await dense.locator("#plot [data-webgpu-error]").waitFor()
  assert.ok(await dense.locator("#saveArrow").isHidden())
  assert.equal(await dense.evaluate(()=>generatedTables.length),0)
  await dense.locator("#sourceTab").press("ArrowRight")
  const shape=JSON.parse(await recipe(dense))
  assert.equal(shape.rows,262144)
  assert.deepEqual(shape.columns,["x","y","z"])
  assert.deepEqual(await dense.evaluate(()=>generatedTables),[shape.rows*shape.columns.length])
  const packed=await save(dense,"#saveArrow","surface.arrows")
  const metadata=await runtime.inspectArrow(packed)
  assert.equal(metadata.rows,shape.rows)
  assert.deepEqual(metadata.columns,[field("x","km"),field("y","km"),field("z","m")])
  assert.equal(metadata.metadata["viz.generator"],"surface")
  assert.deepEqual(JSON.parse(metadata.metadata["viz.recipe"]),shape.recipe)
  assert.match(metadata.metadata["viz.definition"],/^[a-f0-9]{64}$/)
  assert.equal(await dense.locator("#png").isDisabled(),true)
  assert.equal(await dense.locator("#compute").isEnabled(),true)
  assert.deepEqual(JSON.parse(await recipe(dense)),shape)
  assert.deepEqual(await dense.evaluate(()=>generatedTables),[shape.rows*shape.columns.length])
  all.surface={rows:metadata.rows,batches:metadata.batches,bytes:packed.length,sha256:digest(packed)}
  assert.deepEqual(errors,[])
  console.log(JSON.stringify(all))
  console.log("Studio Arrow downloads: typed fixture parity, edited metadata, private inputs, keyboard, touch and CPU-only dense export passed")
}finally{
  await browser.close()
  runtime.destroy()
}
