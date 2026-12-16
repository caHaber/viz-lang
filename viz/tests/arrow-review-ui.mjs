import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const override=process.env.VIZ_ARROW_REVIEW_STUDIO
const bundle=override?(URL.canParse(override)?override:pathToFileURL(resolve(override)).href):
  new URL("target/viz/viz-lang-Studio.html",root).href
const runtime=await createRuntime(readFileSync(process.env.VIZ_ARROW_REVIEW_WASM||
  new URL("target/viz/viz.wasm",root)),{compute:"wasm"})
function localStream(name,values,batchRows=2){
  const table=runtime.table(["private_x","private_y"],new Float32Array(values))
  try{return {name,mimeType:"application/vnd.apache.arrow.stream",
    buffer:Buffer.from(runtime.exportArrow(table,{batchRows}))}}
  finally{table.destroy()}
}
const first=localStream("PRIVATE-before.arrows",[-0,7,2,8,3,9],1)
const second=localStream("PRIVATE-after.arrows",[0,7,2,8,3,10,4,11])
const repacked=localStream("PRIVATE-repacked.arrows",[-0,7,2,8,3,9])
runtime.destroy()

const browser=await launchChrome()
const pageErrors=[]
const selectors={dialog:"#arrowReview",opener:"#reviewArrow",before:"#arrowReviewBefore",
  after:"#arrowReviewAfter",run:"#arrowReviewRun",sample:"#arrowReviewSample",
  status:"#arrowReviewStatus",result:"#arrowReviewResult"}
try{
  for(const mobile of [false,true]){
    const page=await browser.newPage({viewport:mobile?{width:320,height:700}:{width:1200,height:900},
      isMobile:mobile,hasTouch:mobile})
    try{
      page.setDefaultTimeout(18_000)
      page.on("pageerror",error=>pageErrors.push(error.message))
      const requests=[]
      page.on("request",request=>requests.push(request.url()))
      await page.addInitScript(()=>{
        // The review is CPU-only, but there must never be an alternate plot.
        Object.defineProperty(navigator,"gpu",{value:undefined})
        const original=Blob.prototype.arrayBuffer
        Blob.prototype.arrayBuffer=async function(...args){
          if(this.name==="PRIVATE-stale.arrows")
            await new Promise(resolve=>{window.releaseArrowReviewRead=resolve})
          return original.apply(this,args)
        }
      })
      await page.goto(bundle+"#envelope")
      await page.locator("#plot [data-webgpu-error]").waitFor()
      const el=name=>page.locator(selectors[name])
      const activate=locator=>mobile?locator.tap():locator.press("Enter")
      const status=pattern=>page.waitForFunction(({selector,source})=>
        new RegExp(source,"i").test(document.querySelector(selector)?.textContent),
        {selector:selectors.status,source:pattern.source})
      await activate(page.locator("#dataTab"))
      const activeBefore=await page.locator("#editor").inputValue()
      const activeURL=page.url()
      const networkBefore=requests.length
      await activate(el("opener"))
      await el("dialog").waitFor()
      assert.equal(await page.locator(":focus").getAttribute("id"),"arrowReviewTitle")
      const contrast=await el("dialog").evaluate(node=>{
        const light=color=>{
          const values=color.match(/\d+/g).slice(0,3).map(value=>value/255)
            .map(c=>c<=.04045?c/12.92:((c+.055)/1.055)**2.4)
          return .2126*values[0]+.7152*values[1]+.0722*values[2]
        }
        const style=getComputedStyle(node),a=light(style.color),b=light(style.backgroundColor)
        return (Math.max(a,b)+.05)/(Math.min(a,b)+.05)
      })
      assert.ok(contrast>=4.5,"Dialog text must be legible against the paper")
      assert.equal(await page.locator("#plot canvas").count(),0)
      assert.ok(await el("run").isDisabled())
      await el("before").setInputFiles(first)
      assert.ok(await el("run").isDisabled(),"one file must never be reviewed")
      await el("after").setInputFiles(second)
      await activate(el("run"))
      await status(/differences found/)
      assert.deepEqual(await el("result").locator("dd").allTextContents(),["2","3","4","2","0","1","0","2","0"])
      assert.match(await el("result").textContent(),/\[0,0\].*\[2,1\]/s)
      assert.doesNotMatch(await el("result").textContent(),/private_x|private_y/)
      assert.equal(await el("result").locator("code").filter({hasText:/^[a-f0-9]{64}$/}).count(),2)

      await el("after").setInputFiles(repacked)
      assert.ok(await el("result").isHidden())
      await activate(el("run"))
      await status(/different bytes, same ordered schema and values/)
      await el("after").setInputFiles({...second,buffer:second.buffer.subarray(0,-4)})
      await activate(el("run"))
      await status(/expected valid uncompressed arrow/)
      assert.ok(await el("result").isHidden())
      await el("after").setInputFiles({...second,buffer:Buffer.alloc(1_048_577)})
      await activate(el("run"))
      await status(/up to 1 MiB/)
      assert.ok(await el("result").isHidden())

      await el("after").setInputFiles({...second,name:"PRIVATE-stale.arrows"})
      await activate(el("run"))
      await page.waitForFunction(()=>!!window.releaseArrowReviewRead)
      if(mobile)await activate(page.locator("#arrowReviewClose"))
      else await page.keyboard.press("Escape")
      await el("dialog").waitFor({state:"hidden"})
      assert.equal(await page.locator(":focus").getAttribute("id"),"reviewArrow")
      await activate(el("opener"))
      assert.ok(await el("run").isDisabled())
      await activate(el("sample"))
      await status(/differences found/)
      assert.deepEqual(await el("result").locator("dd").allTextContents(),["5","4","5","4","2","1","0","8","2"])
      const latest=await el("result").textContent()
      await page.evaluate(async()=>{
        window.releaseArrowReviewRead()
        await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
      })
      assert.equal(await el("result").textContent(),latest)
      assert.doesNotMatch(latest,/PRIVATE-stale/)
      assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)
      assert.equal(await el("dialog").evaluate(node=>node.scrollWidth<=node.clientWidth),true)
      assert.equal(page.url(),activeURL)
      assert.equal(requests.length,networkBefore,"review made a network request")
      await activate(page.locator("#arrowReviewClose"))
      assert.equal(await page.locator("#editor").inputValue(),activeBefore)
    }finally{await page.close()}
  }
  assert.deepEqual(pageErrors,[])
  console.log("Arrow review compares local IPC files without changing Studio data or rendering a fallback")
}finally{await browser.close()}
