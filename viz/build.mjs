import {ridgeFractionFixture} from "./web/fraction-reference.js"
import {createRuntime} from "./web/engine.js"
import {attachStudyLinks} from "./study-links.mjs"
import {architectureStudies} from "./architecture.mjs"
import {writeGallery} from "./gallery-index.mjs"
import {stationFixtureLesson} from "./fixture-lesson.mjs"
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {readFileSync,writeFileSync,mkdirSync,existsSync,copyFileSync,readdirSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"
import {homedir} from "node:os"
const root=fileURLToPath(new URL("../",import.meta.url))
process.chdir(root)
const target="wasm32-unknown-unknown"
// Public Wasm can carry panic locations even when debug info is stripped.
// Avoid publishing the developer's home directory in those strings.
const flags=process.env.CARGO_ENCODED_RUSTFLAGS?.split("\x1f")||process.env.RUSTFLAGS?.split(/\s+/).filter(Boolean)||[]
const cargoHome=process.env.CARGO_HOME||resolve(homedir(),".cargo")
const remap=[homedir()+"=/home/builder",resolve(root)+"=.",resolve(cargoHome)+"=/cargo"]
const env={...process.env,CARGO_ENCODED_RUSTFLAGS:[...flags,...remap.map(p=>"--remap-path-prefix="+p)].join("\x1f")}
// Host-only development can rebundle the exact previous Wasm image. The
// default build, tests and site generator always invoke Cargo.
const bundleOnly=process.argv[2]==="--bundle-only"
if(!bundleOnly)execFileSync("cargo",["build","-p","viz-runtime","--target",target,"--profile","web","--locked"],{stdio:"inherit",env})
const wasm=readFileSync(bundleOnly?"target/viz/viz.wasm":resolve(process.env.CARGO_TARGET_DIR||"target",target,"web/viz_runtime.wasm"))
// Resolve stock chart closures once with the very same compiler the page
// carries. Studio still checks each opened chart, including all draft edits.
const runtime=await createRuntime(wasm,{compute:"wasm"})
const compiler=runtime.compiler
const ridgeSource=readFileSync("viz/examples/stream-lab.viz","utf8")
const fractionFixture=await ridgeFractionFixture(runtime,ridgeSource,
  readFileSync("arrow/fixtures/normalized.arrows"))
const library=compiler.library()
const architecture=architectureStudies(library,fractionFixture,compiler,ridgeSource,readFileSync("bench/fixtures/numeric.viz","utf8"))
const studioCatalogue={definitions:library.definitions.filter(d=>d.module==="charts")
  .map(({module,name,mark,linked_source,id})=>({module,name,mark,linked_source,id}))}

// Bind links to the checked charts and the exact public Arrow fixture.
const transects=[0,1].map(axis=>runtime.ridgeProfile({axis,ordinal:101}))
const ridgeGrid={grid:transects[0].grid,arrow:transects[0].arrow_sha256,side:transects[0].rows.length,
  charts:transects.map(({chart,definition})=>({name:chart,definition}))}
if(transects.some(cut=>cut.grid!==ridgeGrid.grid||cut.rows.length!==ridgeGrid.side))
  throw Error("Ridge profiles must share one square source grid")
const get=file=>readFileSync("viz/web/"+file,"utf8")
const mark=`<svg viewBox="0 0 40 40" fill="none" aria-hidden="true"><path fill="var(--primary)" d="M1 13 20 2l19 11-19 11z"/><path fill="var(--accent)" d="M1 18v7l19 11v-7z"/><path fill="var(--middle)" d="M39 18v7L20 36v-7z"/></svg>`
const out="target/viz"
mkdirSync(out,{recursive:true})
const fixtureLesson=stationFixtureLesson({compiler,bundleOnly,cache:out+"/station-fixture-lesson.json"})
if(!bundleOnly)writeFileSync(out+"/viz.wasm",wasm)
for(const script of ["engine","stream","compact","histogram-chart","view","interaction","dot-motion","palettes"])copyFileSync("viz/web/"+script+".js",out+"/"+script+".js")
// Escape embedded data so a title or record containing </script> cannot
// prematurely close the offline document's module.
const inline=value=>JSON.stringify(value).replaceAll("<","\\u003c")
function arrowReviewSample(){
  const packet=name=>{
    const bytes=readFileSync("arrow/fixtures/"+name)
    return {name,bytes:bytes.length,ipc:bytes.toString("base64"),
      data_id:createHash("sha256").update(bytes).digest("hex")}
  }
  return {
    description:"Synthetic coastal buoy readings · CC0. These streams have different batch boundaries. The second adds one row and changes both readings and gaps.",
    before:packet("buoy-before.arrows"),after:packet("buoy-after.arrows"),
  }
}
const publicArrowReview=arrowReviewSample()
function exampleSource(){
  const files = readdirSync("viz/examples").filter(name=>name.endsWith(".viz")&&!["buoys.viz","gauges.viz"].includes(name)).sort()
  const programs = Object.fromEntries(files.map(file=>[
    file.slice(0,-4),readFileSync("viz/examples/"+file,"utf8")
  ]))
  for(const [name,path] of Object.entries({
    observatory:"examples/observatory/iris.viz",latency:"examples/statistics/latency.viz",
    orbits:"viz/examples/atlas/orbits.viz",multiview:"examples/statistics/multiview.viz",
  }))programs[name]=readFileSync(path,"utf8")
  const rows=JSON.parse(readFileSync("viz/examples/iris.json","utf8"))
  return get("samples.js")
    .replace("/*STUDIO_CATALOGUE*/null",()=>inline(studioCatalogue))
    .replace("/*IRIS*/[]",()=>inline(rows))
    .replace("/*LUNAR_CATALOGUES*/null",()=>inline(["moon-features","apollo-sites"].map(
      name=>JSON.parse(readFileSync("viz/examples/atlas/data/"+name+".json","utf8")))))
    .replace("/*STATION_FIXTURE*/null",()=>inline(JSON.parse(
      readFileSync("examples/statistics/multiview-requirements.json","utf8")).comparison_fixtures.station_shift))
    .replace("/*LATENCY*/[]",()=>inline(JSON.parse(readFileSync("examples/statistics/latency.json","utf8"))))
    .replace("/*FRACTION*/[]",()=>inline(fractionFixture))
    .replace("/*NORMALIZED*/[]",()=>inline(JSON.parse(readFileSync("viz/examples/normalized.json","utf8"))))
    .replace("/*EXAMPLES*/{}",()=>inline(programs))
}
let gallery
for(const page of ["plan","studio","atlas","instruments","volume","stream-lab","flow","signal","architecture","motion","buoys","gauges"]){
  if(!existsSync("viz/web/"+page+".html") || !existsSync("viz/web/"+page+".js"))continue
  const modules=["engine","stream","compact","histogram-chart","palettes","dot-motion","interaction","view"]
  if(page==="studio"||page==="stream-lab")modules.push("projection-density","fraction","studio-ridge")
  if(page==="instruments"||page==="studio"||page==="motion")modules.push("instruments-scene")
  if(page==="studio"||page==="atlas"||page==="instruments"||page==="motion")modules.push("timeline")
  if(page==="studio"||page==="motion")modules.push("playback")
  if(page==="studio")modules.push("studio-timeline","arrow-review","tide-interval","studio-tide","studio-orbit","studio-lunar","studio-instruments","samples","dense","studio-iris","requirements","edit","compare-editor","compare")
  if(page==="atlas")modules.push("navigation","planets","space","atlas-scene","atlas-placement","atlas-match")
  if(page==="volume"||page==="studio")modules.push("studio-volume")
  if(page==="flow"||page==="studio")modules.push("studio-flow")
  if(page==="flow")modules.push("flow-data","flow-render")
  if(page==="volume")modules.push("volume-data","volume-column","volume-render")
  if(page==="architecture")modules.push("architecture-ir","architecture-policy")
  modules.push(page)
  const sources=modules.map(file=>{
    let source=file==="samples"?exampleSource():get(file+".js")
    if(file==="architecture")source=source.replace("/*ARCHITECTURE*/null",()=>inline(architecture))
    if(file==="motion")source=source.replace('/*MOTION_SOURCE*/""',()=>inline(readFileSync("viz/examples/flight-notes.viz","utf8")))
    if(file==="buoys"){
      source=source.replace('/*BUOY_SOURCE*/""',()=>inline(readFileSync("viz/examples/buoys.viz","utf8")))
        .replace("/*BUOY_DATA*/null",()=>inline(JSON.parse(readFileSync("viz/examples/buoys.json","utf8"))))
    }
    if(file==="gauges"){
      source=source.replace('/*GAUGES_SOURCE*/""',()=>inline(readFileSync("viz/examples/gauges.viz","utf8")))
        .replace("/*GAUGES_DATA*/null",()=>inline(JSON.parse(readFileSync("viz/examples/gauges.json","utf8"))))
    }
    if(file==="signal"){
      const input=name=>inline(JSON.parse(readFileSync("viz/examples/signal/"+name+".json","utf8")))
      source=source.replace("/*SIGNAL_INPUT*/null",()=>input("delayed"))
        .replace("/*SIGNAL_REQUEST*/null",()=>input("request"))
    }
    if(file==="studio")source=source.replace("/*FIXTURE_LESSON*/null",()=>inline(fixtureLesson))
      .replace("/*ARROW_REVIEW_FIXTURE*/null",()=>inline(publicArrowReview))
    if(file==="atlas"){
      source=source.replace('/*ORBIT_SOURCE*/""',()=>inline(readFileSync("viz/examples/atlas/orbits.viz","utf8")))
      const jpg=file=>"data:image/jpeg;base64,"+readFileSync("viz/examples/atlas/maps/"+file+".jpg").toString("base64")
      source=source.replace("/*PLANET_MAPS*/{}",()=>inline({earth:jpg("earth"),moon:jpg("moon")}))
      const data=file=>JSON.parse(readFileSync("viz/examples/atlas/data/"+file,"utf8"))
      source=source.replace("/*PLACEMENT*/{}",()=>inline(data("placement.json")))
      source=source.replace("/*MATCH_EXAMPLE*/{}",()=>inline(data("dateline-match.json")))
      source=source.replace('/*AIRCRAFT*/""',()=>inline(readFileSync("viz/examples/aircraft/research_aircraft.glb").toString("base64")))
      source=source.replace("/*ATLAS_DATA*/{}",()=>inline({
        earth:data("earth-land-110m.geojson"),moon:data("moon-features.json"),sites:data("apollo-sites.json"),
        training:data("pacific-training.geojson")
      }))
    }
    if(file==="studio-ridge")source=source.replace("/*RIDGE_GRID*/null",()=>inline(ridgeGrid))
    if(file==="stream-lab"){
      source=source.replace('/*STREAM_SOURCE*/""',()=>inline(readFileSync("viz/examples/stream-lab.viz","utf8")))
      source=source.replace('/*STREAM_ARROW*/""',()=>inline(readFileSync("arrow/fixtures/normalized.arrows").toString("base64")))
    }
    if(file==="flow"){
      source=source.replace('/*FLOW_SOURCE*/""',()=>inline(readFileSync("viz/examples/flow.viz","utf8")))
    }
    if(file==="volume"){
      source=source.replace('/*VOLUME_FIELD*/""',()=>inline("use std::geometry::thermal_plume;"))
      source=source.replace("/*VOLUME_SAMPLE*/{}",()=>inline(JSON.parse(readFileSync("viz/examples/volume/strata.json","utf8"))))
    }
    if(file==="instruments-scene"){
      const routes=["coastal","basin"].map(name=>readFileSync("viz/examples/aircraft/"+name+".json","utf8"))
      source=source.replace("/*FLIGHT_SCENES*/[]",()=>inline(routes))
    }
    if(file==="instruments"){
      const glb=readFileSync("viz/examples/aircraft/research_aircraft.glb")
      source=source.replace('/*GLB*/""',()=>inline(glb.toString("base64")))
    }
    return source.replace(/^import .*$/gm,"").replace(/^export /gm,"")
  })
  if(page==="studio")gallery=await writeGallery(runtime,["instruments-scene","samples"].map(name=>sources[modules.indexOf(name)]),out,fixtureLesson,architecture,publicArrowReview)
  const bundle=`function wasmBytes(){return decodeBase64Bytes("${wasm.toString('base64')}")}\n`+sources.join("\n")
  // Flattened modules share a scope. Check the assembled script before an
  // offline file can ship with a duplicate binding or unresolved syntax.
  try{
    execFileSync(process.execPath,["--input-type=module","--check"],{
      input:bundle,stdio:["pipe","ignore","pipe"],maxBuffer:16*1024*1024,
    })
  }catch(error){
    const detail=String(error.stderr||error.message).split("\n").slice(0,7).map(line=>line.slice(0,160)).join("\n")
    throw Error("Invalid "+page+" bundle\n"+detail)
  }
  const html=get(page+".html")
    .replace("/*DENSITY_CSS*/",()=>get("projection-density.css")+"\n"+get("fraction.css"))
    .replace("<!--DENSITY-->",()=>get("projection-density.html")+"\n"+get("fraction.html"))
    .replace("/*BASE*/",()=>get("base.css")).replace("/*CSS*/",()=>get(page+".css")).replace("/*EDITOR_CSS*/",()=>get("edit.css")).replace("/*COMPARE_CSS*/",()=>get("compare.css")).replace("<!--COMPARE-->",()=>get("compare.html")).replace("<!--MARK-->",()=>mark).replace("/*BUNDLE*/",()=>bundle)
  const title=page==="stream-lab"?"Stream":page[0].toUpperCase()+page.slice(1)
  const name="viz-lang-"+title+".html"
  writeFileSync(out+"/"+name,gallery?attachStudyLinks(html,gallery,page):html)
  console.log(resolve(out,name))
}
runtime.destroy()
