// Exercise the installed workflow outside the checkout with an empty search
// path. The Linux distribution check in bench/standalone.py also hides the
// checkout and OS executables from the CLI with filesystem isolation.
import assert from "node:assert/strict"
import {execFileSync,spawn,spawnSync} from "node:child_process"
import {once} from "node:events"
import {createInterface} from "node:readline"
import {copyFileSync,mkdtempSync,readFileSync,rmSync,writeFileSync,existsSync} from "node:fs"
import {resolve,join} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const work=mkdtempSync(new URL("target/standalone-",root))
const bin=join(work,process.platform==="win32"?"viz.exe":"viz")
const source="standalone.viz",data="standalone.json"
const env={HOME:work,PATH:join(work,"empty")}
const call=(...args)=>execFileSync(bin,args,{env,cwd:work,encoding:"utf8"})
const json=(...args)=>JSON.parse(call(...args))
const output=join(work,"profile.html")
const browser=await launchChrome()
try{
  copyFileSync(resolve(process.env.VIZ_BIN??"target/debug/viz"),bin)
  for(const file of [source,data])copyFileSync(new URL("bench/fixtures/"+file,root),join(work,file))
  assert.deepEqual(json("check",source).rust_imports,[])
  const info=json("wasm",source,"scale","scale.wasm")
  const module=new WebAssembly.Module(readFileSync(join(work,"scale.wasm")))
  assert.deepEqual(WebAssembly.Module.imports(module),[])
  const {scale}=new WebAssembly.Instance(module).exports
  for(const x of [-7.5,-0,0,1,2,3.25,1e9]){
    const result=json("run",source,"scale",JSON.stringify([x]))
    assert.equal(result,x*1.25+.5)
    assert.equal(scale(x),result)
  }
  for(const invalid of [Infinity,NaN,Number.MAX_VALUE])assert.throws(()=>scale(invalid),WebAssembly.RuntimeError)
  json("wasm",source,"guarded","guard.wasm")
  const {guarded}=(await WebAssembly.instantiate(readFileSync(join(work,"guard.wasm")))).instance.exports
  assert.equal(guarded(0n),0n)
  assert.throws(()=>guarded(-1n),WebAssembly.RuntimeError)
  const gpu=json("gpu",source,"scale","gpu.wasm")
  assert.equal(gpu.id,info.id)
  assert.equal(gpu.details.abi.precision,"f32")
  assert.match(call("wgsl",source,"scale"),/@compute/)
  assert.equal(WebAssembly.validate(readFileSync(join(work,"gpu.wasm"))),true)
  const worker=spawn(bin,["session"],{env,cwd:work,stdio:["pipe","pipe","inherit"]})
  const exited=once(worker,"exit")
  const replies=createInterface({input:worker.stdout})[Symbol.asyncIterator]()
  const ask=async request=>{
    worker.stdin.write(JSON.stringify(request)+"\n")
    const {value,done}=await replies.next()
    assert.equal(done,false)
    return JSON.parse(value)
  }
  try{
    const text=readFileSync(join(work,source),"utf8")
    const {ok:{program}}=await ask({op:"check",source:text})
    for(const [target,file] of [["wasm","scale.wasm"],["webgpu","gpu.wasm"]]){
      const req={op:"compile",program,name:"scale",target}
      const {ok:output}=await ask(req)
      assert.equal(output.cache.module,false)
      assert.equal(output.id,info.id)
      const bytes=Buffer.from(output.binary,"base64")
      assert.deepEqual(bytes,readFileSync(join(work,file)))
      if(target==="wasm"){
        const {scale}=new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports
        assert.equal(scale(2),3)
        assert.throws(()=>scale(NaN),WebAssembly.RuntimeError)
      }else{
        assert.equal(output.wgsl.trim(),call("wgsl",source,"scale").trim())
        assert.equal(output.abi.precision,"f32")
      }
      const {ok:cached}=await ask(req)
      assert.equal(cached.cache.module,true)
      assert.equal(cached.binary,output.binary)
    }
    assert.equal((await ask({op:"check",source:text.replace("1.25","false")})).error.code,"E_TYPE")
    const {ok:retained}=await ask({op:"run",program,name:"scale",args:[2]})
    assert.equal(retained.value,3)
    assert.equal(retained.execution,"interpreter")
  }finally{
    worker.stdin.end()
    assert.deepEqual(await exited,[0,null])
  }
  const layout=json("plot",source,"profile",data)
  const receipt=json("web",source,"profile",data,output)
  assert.equal(receipt.id,layout.id)
  assert.match(receipt.runtime_id,/^[0-9a-f]{64}$/)
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  const requests=[],errors=[]
  page.on("request",r=>{if(/^https?:/.test(r.url()))requests.push(r.url())})
  page.on("pageerror",error=>errors.push(error.message))
  await page.goto(pathToFileURL(output).href)
  await page.waitForFunction(()=>!document.getElementById("save").disabled||document.getElementById("plot-error").textContent)
  assert.equal(await page.textContent("#plot-error"),"")
  assert.equal(await page.textContent("#title"),"Sensor response")
  assert.match(await page.textContent("#kind"),/3 input rows/)
  assert.deepEqual(requests,[])
  assert.deepEqual(errors,[])
  await page.close()
  const stale=Buffer.from(readFileSync(new URL("target/viz/viz.wasm",root)))
  const section="viz-lang.runtime"
  const marker=stale.indexOf(section+receipt.runtime_id)
  assert.ok(marker>=0)
  const offset=marker+section.length
  stale[offset]=stale[offset]===48?49:48
  const [changed]=WebAssembly.Module.customSections(new WebAssembly.Module(stale),section)
  assert.notEqual(Buffer.from(changed).toString(),receipt.runtime_id)
  writeFileSync(join(work,"stale.wasm"),stale)
  for(const [file,code] of [["stale.wasm","E_WEB_RUNTIME"],["scale.wasm","E_WEB_RUNTIME"],[data,"E_WASM"]]){
    const refused=spawnSync(bin,["web",source,"profile",data,"bad.html"],
      {cwd:work,env:{...env,VIZ_WASM:file},encoding:"utf8"})
    assert.notEqual(refused.status,0,file)
    assert.equal(JSON.parse(refused.stderr).code,code)
    assert.equal(existsSync(join(work,"bad.html")),false)
  }
  console.log("Standalone CLI passed direct Wasm execution, precision and contract checks, GPU emission, offline HTML and stale runtime rejection")
}finally{
  await browser.close()
  rmSync(work,{recursive:true,force:true})
}
