// Build the published lesson through the same checked project commands.
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {dirname,join,resolve} from "node:path"
import {mkdtempSync,readFileSync,renameSync,rmSync,writeFileSync} from "node:fs"

const fixturePath="examples/statistics/visual_fixture.json"
const name="fixture_station"
const choices=[
  {label:"Try a passing title edit",id:"presentation/title",value:"Station readings · reviewed"},
  {label:"Try a failing selection edit",id:"marks/0/y",value:"if sample == 4.0 { mv + 1.0 } else { mv }"},
  {label:"Try a failing axis range edit",id:"marks/0/x",value:"sample + 1.0"},
]

export function stationFixtureLesson({compiler,bundleOnly,cache}){
  const source=readFileSync(fixturePath)
  const fixture_sha256=createHash("sha256").update(source).digest("hex")
  const fixture=JSON.parse(source)
  const checked=compiler.check(fixture.source)
  const {checker}=checked
  const chart=fixture.rule.chart
  function confirmed(lesson){
    const {packet}=lesson
    if(lesson.name!==name||lesson.fixture_sha256!==fixture_sha256||lesson.description!==fixture.description||
      packet.checker!==checker||packet.name!==chart||packet.revision!==2||
      packet.id!==checked.definitions[chart].id||
      JSON.stringify(JSON.parse(packet.json))!==JSON.stringify(["viz-lang-data-1",fixture.rule.rows,fixture.rule.categories??[]]))
      return false
    const {fixtures}=JSON.parse(packet.fixture_review_json)
    const required=fixtures.find(f=>f.name===fixture.rule_name)
    const portableKeys=["axis_units","retained_rows","series_counts","gaps","points","selections"]
    const expectedLayout={viewport:fixture.rule.viewport,
      axis_ranges:fixture.rule.axis_ranges.map(range=>({...range,tolerance:range.tolerance??0})),
      hit_extent:fixture.rule.hit_extent}
    if(fixtures.length!==1||!required||portableKeys.some(key=>JSON.stringify(required.expected[key])!==JSON.stringify(fixture.rule[key]))||
      required.native_only.some(key=>key==="axis_ranges"||key==="hit_extent")||
      JSON.stringify(required.expected.layout)!==JSON.stringify(expectedLayout))
      return false
    const check=source=>compiler.reviewFixtures(source,packet.name,packet.json,packet.fixture_review_json).fixtures[0]
    if(check(packet.source).status!=="passed")return false
    const fields=compiler.fields(packet.source,packet.name)
    const reports=choices.map(({id,value})=>{
      const field=fields.find(f=>f.id===id)
      return check(compiler.preview(packet.source,packet.name,[{id,hash:field.hash,value}]).source)
    })
    return reports[0].status==="passed"&&reports[1].status==="failed"&&
      reports[1].diagnostic.details.name==="selection_slots"&&reports[2].status==="failed"&&
      reports[2].diagnostic.details.name==="axis_range"
  }
  if(bundleOnly){
    try{
      const lesson=JSON.parse(readFileSync(cache,"utf8"))
      if(confirmed(lesson))return {...lesson,choices}
    }catch{}
    if(!process.env.VIZ_BIN)throw Error("The station lesson cache needs a matching native viz. Run a normal build or set VIZ_BIN for --bundle-only.")
  }
  let binary=process.env.VIZ_BIN
  if(!binary){
    execFileSync("cargo",["build","--locked","--bin","viz"],{stdio:"inherit"})
    binary=join(process.env.CARGO_TARGET_DIR||"target","debug",process.platform==="win32"?"viz.exe":"viz")
  }
  const directory=mkdtempSync(join(dirname(cache),"station-fixture-"))
  try{
    const project=join(directory,"private.sqlite")
    const run=(args,input)=>JSON.parse(execFileSync(resolve(binary),["--db",project,...args],{input}))
    run(["init","-"],fixture.source)
    run(["apply","-"],JSON.stringify({base:1,mode:"requirements",reason:"Install the published station fixture",
      visual_rules:{[fixture.rule_name]:fixture.rule}}))
    const packet=run(["studio-db",fixture.rule.chart,"-"],JSON.stringify({
      rows:fixture.rule.rows,categories:fixture.rule.categories??[],
    }))
    const lesson={name,description:fixture.description,fixture_sha256,packet}
    if(!confirmed(lesson))throw Error("The station fixture lesson or checked title/selection behavior differs from the matching Wasm runtime.")
    const generated=join(directory,"lesson.json")
    writeFileSync(generated,JSON.stringify(lesson)+"\n")
    renameSync(generated,cache)
    return {...lesson,choices}
  }finally{
    rmSync(directory,{recursive:true,force:true})
  }
}
