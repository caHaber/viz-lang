// Cross-document routes carry the stable public catalogue ID only. Test a
// standalone download with Canvas, including a phone-sized touch viewport.
import assert from "node:assert/strict"
import {launchChrome} from "./chrome.mjs"
const browser=await launchChrome()
const studio=new URL("../../target/viz/viz-lang-Studio.html",import.meta.url)
const errors=[]
try{
  for(const [name,id,record,count,mobile] of [
    ["lunar_features","usgs-380","Aristarchus",15,false],
    ["apollo_sites","apollo-11","Apollo 11",6,true],
  ]){
    const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1330,height:880},hasTouch:mobile})
    page.on("pageerror",e=>errors.push(e.message))
    await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
    const open=async query=>{
      await page.goto(studio.href+query+"#"+name)
      await page.waitForFunction(name=>document.querySelector("#statusText")?.textContent.startsWith("Checked "+name+" · "),name)
      await page.locator("#lunarLinks").waitFor()
    }
    await open("?t=.5&feature="+id+"&feature="+id)
    assert.equal(new URL(page.url()).search,"")
    assert.equal(await page.textContent("#selection"),"")
    await open("?feature="+(mobile?"usgs-380":"apollo-11"))
    assert.equal(new URL(page.url()).search,"")
    assert.equal(await page.textContent("#selection"),"")
    await open("?feature="+id)
    const select=page.locator("#lunarFeature")
    assert.equal(await select.inputValue(),id)
    assert.equal(await select.locator("option").count(),count)
    assert.match(await page.textContent("#lunarAtlas"),new RegExp(record))
    assert.match(await page.textContent("#selection"),/Mark/)
    assert.match(await page.getAttribute("#lunarSource","href"),mobile?/nssdc\.gsfc\.nasa\.gov/:/planetarynames\.wr\.usgs\.gov/)
    assert.ok(await page.evaluate(()=>document.body.scrollWidth<=document.documentElement.clientWidth))
    const canvas=page.locator("#plot canvas[role=img]")
    await canvas.press("ArrowRight")
    const next=await select.inputValue()
    assert.notEqual(next,id)
    assert.equal(new URL(page.url()).searchParams.get("feature"),next)
    await select.selectOption(id)
    assert.equal(new URL(page.url()).searchParams.get("feature"),id)
    const link=new URL(await page.locator("#lunarAtlas").evaluate(a=>a.href))
    assert.equal(link.search,"?feature="+id)
    assert.equal(link.hash,"#moon")
    await page.click("#lunarAtlas")
    await page.waitForFunction(id=>document.querySelector("#lunar-study")?.href.includes("feature="+id),id)
    assert.equal(await page.inputValue("#lunar-layer"),mobile?"apollo":"gazetteer")
    const back=await page.locator("#lunar-study").evaluate(a=>a.href)
    assert.equal(back,studio.href+"?feature="+id+"#"+name)
    await page.click("#lunar-study")
    await page.waitForFunction(id=>document.querySelector("#lunarFeature")?.value===id,id)
    await page.uncheck("#live")
    await page.click("#dataTab")
    await page.fill("#editor","[[1,2],[3,4]]")
    assert.ok(await page.isHidden("#lunarLinks"))
    await page.click("#run")
    await page.waitForFunction(()=>document.querySelector("#statusText").textContent.includes("2 input rows"))
    assert.ok(await page.isHidden("#lunarLinks"))
    if(mobile)await page.selectOption("#mobileMenu","summary")
    else await page.click('[data-sample="summary"]')
    await page.waitForFunction(()=>location.hash==="#summary")
    assert.equal(new URL(page.url()).search,"")
    await page.close()
  }
  assert.deepEqual(errors,[])
  console.log("USGS and NASA chart selection, keyboard, desktop/mobile Atlas round-trips and local edit isolation passed")
}finally{await browser.close()}
