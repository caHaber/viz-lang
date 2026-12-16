// Differential checks for canonical one-definition edits. A trailing line
// comment forces a complete parse with the same line/column diagnostics.
import {readFileSync} from "node:fs"
import assert from "node:assert/strict"
import {createCompiler} from "../web/engine.js"
const wasm=await WebAssembly.compile(readFileSync(new URL("../../target/viz/viz.wasm",import.meta.url)))
const next=await createCompiler(wasm),reference=await createCompiler(wasm)
let count=0
function check(compiler,text){
  try{
    const {checker,definitions,canonical,laws}=compiler.check(text)
    return {checker,definitions,canonical,laws}
  }catch({code,message,location,definition}){
    return {code,message,location,definition}
  }
}
const test=text=>{
  const a=check(next,text),b=check(reference,text+"\n// full parse "+count)
  assert.deepEqual(a,b,"differential edit "+count)
  count++
  return a
}
try{
  const source=next.library().definitions.find(d=>d.name==="braid").linked_source
  assert.equal(source,test(source).canonical)
  const titles=["A","Aβ","Aβ🌑","β🌑","A long title", "literal } {", "two chart names", "s".repeat(240)]
  for(let i=0;i<48;i++){
    const title=titles[i%titles.length]+" "+i
    const changed=source.replace(/title "[^"]+"/,'title "'+title+'"')
    const report=test(changed);assert.ok(report.definitions?.braid, i+" "+report.message)
  }
  const initial=test('fn alpha(x:f64)->f64{x+1.0} fn beta(x:f64)->f64{alpha(x)} pub chart gamma(x:f64){title "Δ";missing reject;scatter(x,beta(x));}').canonical
  for(const edit of [
    s=>s.replace("1.0","4.0"),
    s=>s.replace("alpha(x)","x + 9.0"),
    s=>s.replace("Δ","δδδ"),
    s=>s.replace("Δ","s".repeat(8192)),
    s=>s.replace("Δ","broken\nline"),
    s=>s.replace("alpha(x)","alpha(alpha(x))"),
    s=>s.replace("alpha(x)","missing_function(x)"),
    s=>s.replace("alpha(x)","beta(x)"),
    s=>s.replace("alpha(x)","alpha(0)"),
    s=>s.replace("title","// title"),
    s=>s.replace("missing","/* missing"),
    s=>s.replace("beta(x)","beta("),
    s=>s.replace("fn beta","fn renamed"),
    s=>s+"fn alpha()->bool{true}",
    s=>s+"use std::stats::clamp_i64;",
    s=>s+"\n".repeat(65536),
    s=>s+"\n".repeat(1048576),
    s=>s+";".repeat(100001),
    s=>s.replace("Δ","string /* open }} //"),
  ]){
    test(initial)
    test(edit(initial))
  }
  const group=readFileSync(new URL("../examples/percentiles.viz",import.meta.url),"utf8")
  const f=next.fields(group,"percentiles").find(f=>f.id==="summary/reducers/p10/probability")
  assert.deepEqual(f.numeric,{min:0,max:1,step:null})
  const edit=value=>next.preview(group,"percentiles",[{id:f.id,hash:f.hash,value}])
  assert.match(edit(.225).source,/quantile\(petal, 0\.225\)/)
  assert.throws(()=>edit(-.1))
  assert.throws(()=>edit(1.25))
  console.log(count+" differential Wasm source checks plus guarded percentile edits passed")
}finally{next.destroy();reference.destroy()}
