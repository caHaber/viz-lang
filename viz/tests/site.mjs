// The language pages share one navigation, work below a repository subpath at
// phone and desktop widths, forward the old gallery addresses and run the
// playground with the published compiler. None of this needs a GPU.
import assert from "node:assert/strict"
import {createServer} from "node:http"
import {readFileSync,statSync} from "node:fs"
import {extname,resolve,sep} from "node:path"
import {fileURLToPath} from "node:url"
import {launchChrome} from "./chrome.mjs"
import {manifests} from "../site/render.mjs"
import {pages as sitePages} from "../site/shell.mjs"

// Split a command as a POSIX shell does with single quotes and backslashes,
// and keep the characters left outside quotes, which a shell would interpret.
function shellWords(line){
  const words=[]
  let word,bare=""
  for(let i=0;i<line.length;i++){
    const c=line[i]
    if(c===" "){
      if(word!==undefined)words.push(word)
      word=undefined
      continue
    }
    word??=""
    if(c==="'"){
      const end=line.indexOf("'",i+1)
      assert.ok(end>i,"unclosed quote in "+line)
      word+=line.slice(i+1,end)
      i=end
    }else if(c==="\\")word+=line[++i]
    else{
      word+=c
      bare+=c
    }
  }
  if(word!==undefined)words.push(word)
  return {words,bare}
}

const docs=fileURLToPath(new URL("../../docs/",import.meta.url))
const base="/viz-lang/"
const mime={".html":"text/html",".js":"text/javascript",".wasm":"application/wasm",".webp":"image/webp",".png":"image/png",".json":"application/json"}
const server=createServer((req,res)=>{
  const pathname=new URL(req.url,"http://localhost").pathname
  const file=resolve(docs,decodeURIComponent(pathname.slice(base.length)||"index.html"))
  if(!pathname.startsWith(base)||!file.startsWith(docs.replace(/\/$/,"")+sep)){res.writeHead(404).end();return}
  try{
    if(!statSync(file).isFile())throw Error("not a file")
    res.writeHead(200,{"content-type":mime[extname(file)]||"application/octet-stream"}).end(readFileSync(file))
  }catch{res.writeHead(404).end()}
})
await new Promise(ok=>server.listen(0,"127.0.0.1",ok))
const site=`http://127.0.0.1:${server.address().port}${base}`
const pages=Object.fromEntries(sitePages.map(({file,label})=>[file,label]))
// The site must keep an explanation, an introduction to the language, a
// tutorial, a reference of the actual interfaces, a playground, every example,
// an architecture description and a performance page; further pages join the
// same navigation.
for(const label of ["Overview","Learn","Tutorial","Reference","Playground","Examples","Architecture","Performance"])
  assert.ok(Object.values(pages).includes(label),label)
// The header links in order. The brand is the way to the overview, and a page
// inside a section, such as the tutorial under Learn, marks that section as
// current.
const sections={"learn.html":"Learn","reference.html":"Reference","playground.html":"Playground",
  "examples.html":"Examples","architecture.html":"Architecture","performance.html":"Performance"}
const currentOf={"index.html":null,"learn.html":"Learn","tutorial.html":"Learn","reference.html":"Reference",
  "playground.html":"Playground","examples.html":"Examples","architecture.html":"Architecture","performance.html":"Performance"}
assert.deepEqual(Object.keys(pages).sort(),Object.keys(currentOf).sort(),"each page has an expected current section")

const browser=await launchChrome()
try{
  for(const viewport of [{width:1366,height:900},{width:390,height:844}]){
    const context=await browser.newContext({viewport,isMobile:viewport.width<500,hasTouch:viewport.width<500})
    const page=await context.newPage()
    const errors=[]
    page.on("pageerror",error=>errors.push(error.message))
    page.on("response",response=>{if(response.status()>=400)errors.push(response.status()+" "+response.url())})
    for(const file of Object.keys(pages)){
      await page.goto(site+file,{waitUntil:"load"})
      const nav=page.getByRole("navigation",{name:"Site"})
      assert.deepEqual(await nav.getByRole("link").allTextContents(),[...Object.values(sections),"GitHub"],file)
      if(currentOf[file])assert.equal(await nav.locator('[aria-current="page"]').textContent(),currentOf[file],file)
      else assert.equal(await nav.locator('[aria-current="page"]').count(),0,file)
      assert.equal(await page.locator('.brand[aria-current="page"]').count(),currentOf[file]?0:1,file)
      assert.equal(await page.locator(".brand").getAttribute("href"),"./index.html")
      for(const [target,label] of Object.entries(sections))
        assert.equal(await nav.getByRole("link",{name:label,exact:true}).getAttribute("href"),"./"+target)
      const links=await page.locator("a[href]").evaluateAll(links=>links.map(link=>link.getAttribute("href")))
      assert.deepEqual(links.filter(href=>href.startsWith("/")),[],file+" links must work below a repository subpath")
      await page.evaluate(()=>{for(const image of document.images)image.loading="eager"})
      await page.waitForFunction(()=>[...document.images].every(image=>image.complete))
      assert.deepEqual(await page.evaluate(()=>[...document.images].filter(image=>!image.naturalWidth).map(image=>image.src)),[],file)
      assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth-document.documentElement.clientWidth),0,
        file+" fits "+viewport.width+" pixels")
    }
    assert.deepEqual(errors,[])
    await context.close()
  }

  // Links shared when the gallery lived at the site root keep their target.
  const page=await browser.newPage({acceptDownloads:true})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  for(const [from,to] of [
    ["?action=interval","examples.html?action=interval"],
    ["index.html?q=plume&topic=spatial","examples.html?q=plume&topic=spatial"],
    ["?def=links%3A%3Alinked_bin#library","examples.html?def=links%3A%3Alinked_bin#library"],
    ["#charts","examples.html#charts"],
    ["#compiler","playground.html?program=normalize"],
  ]){
    await page.goto(site+from)
    await page.waitForURL(site+to)
  }
  await page.goto(site+"?example=studio-summary")
  await page.waitForURL(site+"examples.html?example=studio-summary")
  await page.getByRole("dialog",{name:"Flower measurements"}).waitFor()

  // Every command printed in the tutorial and on the Learn page, typed into a
  // POSIX shell, runs the arguments its manifest runs: no word splits and
  // nothing expands.
  for(const [folder,manifest] of Object.entries(manifests)){
    await page.goto(site+folder+".html")
    const shown=await page.locator("[data-command]").evaluateAll(panels=>
      panels.map(panel=>[panel.dataset.command,panel.querySelector("pre").textContent.split("\n")[0]]))
    assert.deepEqual(shown.map(([id])=>id),Object.keys(manifest.commands))
    for(const [id,line] of shown){
      assert.ok(line.startsWith("$ "),id)
      const {words,bare}=shellWords(line.slice(2))
      assert.deepEqual(words,["viz",...manifest.commands[id].args],id)
      assert.doesNotMatch(bare,/[|&;<>()$`"*?[\]{}#~!\\]/,id+" leaves a shell character unquoted")
    }
  }

  // A Learn program opens in the playground, runs there and links back to
  // its section on the Learn page.
  await page.goto(site+"learn.html#values")
  await page.locator("#values").getByRole("link",{name:"Open in the playground →"}).click()
  await page.waitForURL(site+"playground.html?program=values")
  await page.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Checked"))
  assert.equal(await page.inputValue("#definition"),"depth_band")
  await page.click("#run")
  // Scalar WebAssembly takes numbers and bools only, so a Result of a String
  // runs in the interpreter alone.
  assert.equal(await page.textContent("#result"),'Interpreter  {"Ok":"deep"}')
  const back=page.getByRole("link",{name:"Learn section"})
  assert.equal(await back.getAttribute("href"),"./learn.html#values")
  // The linked-views chart needs a device the playground does not run, so Run
  // shows its six points from the CPU reference and says so.
  await page.goto(site+"learn.html#linked")
  await page.locator("#linked").getByRole("link",{name:"Open in the playground →"}).click()
  await page.waitForURL(site+"playground.html?program=linked")
  await page.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Checked"))
  assert.equal(await page.inputValue("#definition"),"cloud")
  await page.click("#run")
  await page.waitForFunction(()=>document.getElementById("result").textContent.startsWith("Chart"))
  assert.equal(await page.textContent("#result"),["Chart        Linked cloud","Input rows   6",
    "Target       WebAssembly reference inspection · f64","Series       Points  6 points",
    "Note         This chart needs WebGPU. The playground shows its bounded CPU reference; no device plan ran."].join("\n"))

  await page.goto(site+"playground.html?program=gauge")
  await page.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Checked 2 definitions"))
  assert.equal(await page.inputValue("#definition"),"metres")
  assert.equal(await page.inputValue("#arguments"),"[250]")
  await page.click("#run")
  assert.equal(await page.textContent("#result"),"Interpreter  2.5\nWebAssembly  2.5")
  await page.click("#compile")
  assert.match(await page.textContent("#stats"),/^90 B scalar WebAssembly · \d+ B WebGPU module/)
  assert.match(await page.textContent("#shader"),/^@group\(0\) @binding\(0\) var<storage, read> inputs: array<f32>;/)
  const [download]=await Promise.all([page.waitForEvent("download"),page.click("#save")])
  assert.equal(download.suggestedFilename(),"metres.wasm")
  assert.deepEqual([...readFileSync(await download.path()).subarray(0,4)],[0,97,115,109])

  await page.selectOption("#definition","gauge")
  assert.equal(await page.isVisible("#arguments"),false)
  assert.equal(await page.isVisible("#rows"),true)
  await page.click("#run")
  assert.match(await page.textContent("#result"),/Series {7}Level {2}6 points, 1 gap/)
  assert.deepEqual(await page.locator("#series th").allTextContents(),["Hour","Level (m)"])
  assert.equal(await page.locator("#series td[colspan]").textContent(),"gap")

  await page.selectOption("#program","stations")
  await page.waitForFunction(()=>document.getElementById("definition").value==="stations")
  await page.click("#run")
  assert.deepEqual(await page.locator("#series th").allTextContents(),["Station","Level (m)","±"])
  assert.deepEqual(await page.locator("#series tbody tr td:first-child").allTextContents(),["Lagoon","Harbor Outer","North Jetty"])
  assert.match(await page.textContent("#stages"),/Group by station · Wasm/)

  await page.selectOption("#program","halves")
  await page.waitForFunction(()=>document.getElementById("status").textContent.includes("rounds_down (101 cases)"))
  assert.equal(await page.inputValue("#arguments"),"[17]")
  await page.click("#run")
  assert.equal(await page.textContent("#result"),"Interpreter  8\nWebAssembly  8")
  // An i64 past 2^53 reaches WebAssembly exactly; a rounded 9007199254740996 would give ...498.
  await page.fill("#arguments","[9007199254740995]")
  await page.click("#run")
  assert.equal(await page.textContent("#result"),"Interpreter  4503599627370497\nWebAssembly  4503599627370497")
  await page.fill("#arguments","[-1]")
  await page.click("#run")
  assert.equal(await page.textContent("#result"),"E_REQUIRES · requires clause 1 failed in half")
  await page.click("#compile")
  assert.equal(await page.isDisabled("#save"),false)
  await page.fill("#source","pub fn f(x: i64) -> i64 {\n    x +\n}")
  await page.press("#source","Control+Enter")
  assert.match(await page.textContent("#status"),/^E_PARSE · .* at line 3, column 1/)
  assert.equal(await page.getAttribute("#status","data-error"),"true")
  assert.equal(await page.isDisabled("#run"),true)
  assert.equal(await page.isDisabled("#save"),true,"a module from earlier source must not be saved")
  assert.equal(await page.isHidden("#result-panel"),true)

  // Both lines print a bool, a whole float and a negative zero the same way.
  await page.fill("#source","pub fn flooded(level: f64, limit: f64) -> bool { level > limit }\npub fn depth(level: f64) -> f64 { level * -1.0 }")
  await page.press("#source","Control+Enter")
  for(const [definition,args,result] of [["flooded","[2.4, 2.0]","true"],["depth","[2]","-2.0"],["depth","[0]","-0.0"]]){
    await page.selectOption("#definition",definition)
    await page.fill("#arguments",args)
    await page.click("#run")
    assert.equal(await page.textContent("#result"),`Interpreter  ${result}\nWebAssembly  ${result}`)
  }

  // The program behind the gallery's old compiler link gives the same result here.
  await page.goto(site+"playground.html?program=normalize")
  await page.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Checked"))
  await page.click("#run")
  assert.equal(await page.textContent("#result"),"Interpreter  0.375\nWebAssembly  0.375")
  assert.deepEqual(errors,[])
  console.log(`Site pages, legacy gallery links and the playground passed at ${site}`)
}finally{
  await browser.close()
  await new Promise(ok=>server.close(ok))
}
