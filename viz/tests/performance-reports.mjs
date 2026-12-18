// The performance page shows only reports that may be published, and every
// number it shows is the number in its report. The intent is a performance
// page that compares viz-lang with other chart libraries and shows metrics on
// the language itself, rendered from committed reports with no placeholder
// numbers. Chart speed appears only for the sizes whose hardware reports are
// committed.
import assert from "node:assert/strict"
import {mkdtempSync,readdirSync,readFileSync,rmSync,unlinkSync,writeFileSync} from "node:fs"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {fileURLToPath} from "node:url"
import {languageFile,languageMetrics,loadPerformance,reportsFolder,sizesFile,speedStages} from "../../bench/site-performance.mjs"
import {renderPerformance} from "../site/performance.mjs"
import {publishable,quiet,reportsWith,scatterFile,softwareRun,softwareRuns} from "./performance-fixture.mjs"

const read=(folder,file)=>JSON.parse(readFileSync(join(folder,file),"utf8"))
const scratch=mkdtempSync(join(tmpdir(),"viz-performance-"))
let copies=0
// A copy of the committed reports, changed by edit, in a folder of its own.
function variant(edit=()=>{}){
  const folder=join(scratch,String(copies++))
  const url=reportsWith(folder)
  edit(folder)
  return url
}
function rewrite(folder,file,change){
  const report=read(folder,file)
  change(report)
  writeFileSync(join(folder,file),JSON.stringify(report))
}

// A shown number agrees with its report to the digits it shows, and shows at
// least three significant digits.
function shows(text,value,what){
  const match=text.replace(/,/g,"").match(/^(\d+)(?:\.(\d+))?/)
  assert.ok(match,what+" shows a number: "+text)
  const shown=Number(match[0]),decimals=match[2]?.length??0
  assert.ok(Math.abs(shown-value)<=.5*10**-decimals+1e-9,`${what}: ${text} for ${value}`)
  assert.ok(Math.abs(shown-value)<=.005*value,`${what}: ${text} is too coarse for ${value}`)
}

// Rows of the first table after a heading, as [name, ...cells] text.
function tableAfter(html,heading){
  const start=html.indexOf(heading)
  assert.ok(start>=0,heading)
  const table=html.slice(start,html.indexOf("</table>",start))
  return [...table.matchAll(/<tr><th scope="row">([^<]*)(?:<span class="perf-detail">.*?<\/span>)?<\/th>(.*?)<\/tr>/g)]
    .map(([,name,cells])=>[name,...[...cells.matchAll(/<td class="num">(.*?)<\/td>/g)].map(([,cell])=>cell.replace(/<[^>]+>/g," "))])
}
const chartData=html=>JSON.parse(html.match(/<script type="application\/json" id="performance-data">(.*?)<\/script>/s)[1]).charts

try{
  const data=loadPerformance()
  const slots=renderPerformance(data)
  const html=Object.values(slots).join("\n")
  const charts=chartData(html)

  // The machine sentence names only readings the run made: the committed Pi
  // run read its clock and memory, and a computer without the Pi firmware's
  // clock report or a memory reading gets neither clause.
  const measuredOn=html=>html.match(/<p class="perf-where"><strong>Measured on[^]*?<\/p>/)[0]
  assert.match(measuredOn(html),/% of memory free, CPU at most \d+\.\d °C with no clock limit\.<\/p>$/)
  const unread=Object.values(renderPerformance(loadPerformance(variant(folder=>rewrite(folder,languageFile,report=>{
    for(const sample of [report.machine.start,report.machine.end,...report.machine.samples]){
      sample.throttled=null
      sample.freeMemoryPercent=null
    }
    report.machine.minFreeMemoryPercent=null
  }))))).join("\n")
  assert.match(measuredOn(unread),/% of one core, CPU at most \d+\.\d °C\.<\/p>$/)
  assert.doesNotMatch(measuredOn(unread),/clock|memory free|null/)
  const language=read(fileURLToPath(reportsFolder),languageFile)
  const sizes=read(fileURLToPath(reportsFolder),sizesFile)

  // Language metrics: each table row and each bar is its report's median.
  for(const [group,heading] of [["warm","<h3>In a running compiler</h3>"],["cli","<h3>In a fresh viz process</h3>"]]){
    const metrics=languageMetrics.filter(metric=>metric.group===group)
    const rows=tableAfter(html,heading)
    assert.deepEqual(rows.map(([name])=>name),metrics.map(metric=>metric.label))
    for(const [i,[name,median,p95,samples]] of rows.entries()){
      const metric=language.metrics[metrics[i].id]
      shows(median,metric.median_ms,name+" median")
      shows(p95,metric.p95_ms,name+" p95")
      assert.equal(Number(samples.replace(/,/g,"")),metric.n)
    }
    const chart=charts.find(chart=>chart.id==="language-"+group)
    assert.deepEqual(chart.rows.map(row=>row.milliseconds),metrics.map(metric=>language.metrics[metric.id].median_ms))
    assert.deepEqual(chart.categories,metrics.map(metric=>metric.label))
  }

  // Download size: bytes are exact and the bars are kilobytes of gzip bytes.
  const sizeRows=tableAfter(html,"<h2 id=\"size-title\">")
  assert.deepEqual(sizeRows.map(([name])=>name),sizes.systems.map(system=>system.name))
  for(const [i,[,raw,gzip]] of sizeRows.entries()){
    assert.equal(Number(raw.replace(/,/g,"")),sizes.systems[i].bytes)
    assert.equal(Number(gzip.replace(/,/g,"")),sizes.systems[i].gzipBytes)
  }
  assert.deepEqual(charts.find(chart=>chart.id==="size").rows.map(row=>row.kilobytes),sizes.systems.map(system=>system.gzipBytes/1000))

  // The headline figures repeat report values.
  const tiles=[...slots["<!--PERFORMANCE_SUMMARY-->"].matchAll(/<dd>(.*?)<\/dd>/g)].map(([,text])=>text)
  shows(tiles[0],language.metrics["wasm.warm.terrain"].median_ms,"warm check tile")
  shows(tiles[1],language.metrics["wasm.warm.preview_field"].median_ms,"preview tile")
  shows(tiles[2],language.metrics["cli.check.terrain"].median_ms,"fresh process tile")
  shows(tiles[3],sizes.systems[0].gzipBytes/1000,"download tile")

  // The page states plainly, before any section, which timings are measured
  // and which are not yet, so a comparison that was never run is not read as
  // missing data or as a slow result. Without a scatter report there is no
  // chart speed section and no speed number.
  const unsped=Object.values(renderPerformance(loadPerformance(variant(folder=>{
    for(const file of readdirSync(folder))if(/^scatter-\d+\.json$/.test(file))unlinkSync(join(folder,file))
  })))).join("\n")
  assert.doesNotMatch(unsped,/id="speed"|href="#speed"|Warm recolor|Warm brush/)
  const others="Vega, ECharts, Plotly.js and Chart.js"
  const beyond="Chart speed at 100,000 and 1,000,000 points. viz-lang's reference layout path stops at 50,000 points, so these wait for a resident GPU path (why)."
  const status=html=>Object.fromEntries(["Measured","Not measured yet"].map(title=>{
    const items=html.match(new RegExp(`<div><h2>${title}</h2>\\s*<ul>([^]*?)</ul></div>`))
    assert.ok(items,title+" list")
    return [title,[...items[1].matchAll(/<li>([^]*?)<\/li>/g)].map(([,item])=>item.replace(/<[^>]+>/g,""))]
  }))
  assert.ok(slots["<!--PERFORMANCE_SUMMARY-->"].includes('<div class="perf-status">'),"the lists come before every section")
  const day=iso=>new Date(iso).toLocaleDateString("en-GB",{day:"numeric",month:"long",year:"numeric",timeZone:"UTC"})
  assert.deepEqual(status(unsped),{
    "Measured":[
      `Checking and previewing programs, in a running compiler and in a fresh viz process, on ${language.environment.model}, ${day(language.generatedAt)}.`,
      `Download size of viz-lang, ${others}, ${day(sizes.generatedAt)}.`],
    "Not measured yet":[
      `Chart speed against ${others} at 10,000 and 50,000 points. It needs a quiet computer whose browser has a hardware WebGPU adapter. The Raspberry Pi that timed the language has none, and no such run is committed yet.`,
      beyond],
  })
  // A committed 10,000-point run moves that size to the measured list and
  // leaves 50,000 points not measured yet.
  const tenThousand=publishable()
  tenThousand.fixture.rows=10000
  const partial=status(Object.values(renderPerformance(loadPerformance(reportsWith(join(scratch,"partial"),[tenThousand])))).join("\n"))
  assert.equal(partial["Measured"].at(-1),
    `Chart speed against ${others} at 10,000 points, on ${tenThousand.environment.model??tenThousand.environment.cpu}, ${day(tenThousand.generatedAt)}.`)
  assert.deepEqual(partial["Not measured yet"],[
    `Chart speed against ${others} at 50,000 points. It needs a quiet computer whose browser has a hardware WebGPU adapter. The Raspberry Pi that timed the language has none, and no such run is committed yet.`,
    beyond])
  // The method says why the comparison stops at 50,000 points, with or without speed reports.
  assert.match(html,/refuses more than 50,000 row-series pairs \(<code>viz\/src\/dense\.rs<\/code>\)/)

  // Reports that must not be published stop the page from rendering.
  let refusals=0
  const refused=(edit,message)=>{
    assert.throws(()=>loadPerformance(variant(edit)),message)
    refusals++
  }
  refused(folder=>unlinkSync(join(folder,languageFile)),/needs this committed report/)
  refused(folder=>unlinkSync(join(folder,sizesFile)),/needs this committed report/)
  refused(folder=>rewrite(folder,languageFile,report=>{
    report.machine.quiet=false
    report.machine.problems=["one-minute load 7.57 exceeds 1.00"]
  }),/not quiet/)
  refused(folder=>rewrite(folder,languageFile,report=>{report.environment.allowBusy=true}),/overrode a measurement gate/)
  refused(folder=>rewrite(folder,languageFile,report=>{
    for(const sample of report.machine.samples)delete sample.otherCpuPercent
  }),/other programs' processor use/)
  refused(folder=>rewrite(folder,languageFile,report=>{delete report.machine.start.busyPercent}),/processor use at its start/)
  // The quiet flag alone is not trusted: each reading is judged again by the
  // limits the page states, a quarter of the cores and 40% free memory.
  refused(folder=>rewrite(folder,languageFile,report=>{report.machine.samples[3].otherCpuPercent=report.machine.start.logicalCpus*25+1}),
    /left the quiet limits: other programs use/)
  refused(folder=>rewrite(folder,languageFile,report=>{report.machine.samples[3].freeMemoryPercent=39}),/left the quiet limits: free memory 39%/)
  refused(folder=>rewrite(folder,languageFile,report=>{report.machine.samples[3].wakeTime="1797000000"}),/left the quiet limits: the computer slept/)
  refused(folder=>rewrite(folder,languageFile,report=>{report.machine.maxOtherCpuPercent-=1}),/summary does not match its readings/)
  refused(folder=>rewrite(folder,languageFile,report=>{delete report.environment}),/missing environment/)
  refused(folder=>rewrite(folder,languageFile,report=>{
    const metric=report.metrics["wasm.warm.terrain"]
    metric.raw_ms=metric.raw_ms.map(value=>value*2)
  }),/does not match its raw samples/)
  refused(folder=>rewrite(folder,sizesFile,report=>{report.systems[1].gzipBytes+=1}),/totals do not match/)
  refused(folder=>rewrite(folder,sizesFile,report=>{report.systems[0].files[1].sha256="0".repeat(64)}),/not the compiler/)

  // The software run is refused as recorded, and still refused when only its
  // adapter would stop it.
  const run=softwareRun()
  assert.equal(run.environment.adapter.software,true)
  const scatter=scatterFile(run)
  refused(folder=>writeFileSync(join(folder,scatter),JSON.stringify(run)),/overrode a measurement gate/)
  refused(folder=>writeFileSync(join(folder,scatter),JSON.stringify(quiet(structuredClone(run)))),/hardware WebGPU adapter/)
  refused(folder=>writeFileSync(join(folder,"scatter-10000.json"),JSON.stringify(publishable(run))),
    /file name must give the fixture's row count/)
  // Each library's parity record must still meet the harness limits for
  // every round and frame, and no library may be listed twice.
  const listed=publishable(run)
  const parityEdit=(edit,message)=>refused(folder=>{
    const report=structuredClone(listed)
    edit(report)
    writeFileSync(join(folder,scatter),JSON.stringify(report))
  },message)
  parityEdit(report=>report.reproduction.systems.push("vega"),/unexpected systems/)
  parityEdit(report=>{report.parity=null},/missing parity checks/)
  parityEdit(report=>{report.parity.find(check=>check.system==="vega").brush.nearbyForeground[1]=.99},
    /vega round 1 brush frame does not match/)
  parityEdit(report=>{
    const frame=report.parity.find(check=>check.system==="plotly").recolor
    frame.rgbPigmentDelta=frame.pigmentLimit+.01
  },/plotly round 1 recolor frame does not match/)

  // Sizes are shown together only when the same library versions drew them.
  const [small,large]=softwareRuns().map(publishable)
  refused(folder=>{
    const other=structuredClone(large)
    other.systems.echarts.version="6.0.0"
    for(const report of [small,other])writeFileSync(join(folder,scatterFile(report)),JSON.stringify(report))
  },/same computer, browser, adapter, library versions and plot/)
  refused(folder=>writeFileSync(join(folder,scatterFile(small)),JSON.stringify({...small,rounds:1.5})),/whole numbers of rounds and samples/)

  // Once reports pass, the section shows exactly the sizes that have one,
  // with every stage's median for every system in its table and its bars,
  // and each run's own date, counts and machine readings.
  const runs=[small,large]
  assert.notEqual(small.fixture.rows,large.fixture.rows)
  const withSpeed=loadPerformance(reportsWith(join(scratch,"speed"),runs.toReversed()))
  assert.deepEqual(withSpeed.speed.map(report=>report.fixture.rows),runs.map(run=>run.fixture.rows))
  const speedSlots=renderPerformance(withSpeed)
  const speedHtml=Object.values(speedSlots).join("\n")
  assert.match(speedSlots["<!--PERFORMANCE_TOC-->"],/href="#speed"/)
  assert.equal(speedHtml.match(/ points · median ms/g).length,speedStages.length*runs.length)
  assert.match(speedHtml,/the <a href="#sizes">method<\/a> says why they stop at 50,000 points for now/)
  const systems=["viz","vega","echarts","plotly","chartjs"].filter(id=>small.reproduction.systems.includes(id))
  const speedRows=tableAfter(speedHtml,"<h2 id=\"speed-title\">")
  assert.equal(speedRows.length,systems.length*runs.length)
  for(const [k,run] of runs.entries()){
    const rows=run.fixture.rows.toLocaleString("en-US")
    assert.match(speedHtml,new RegExp(`${rows} points · median ms`))
    assert.match(speedHtml,new RegExp(`<th scope="rowgroup" colspan="${speedStages.length+1}">${rows} points</th>`))
    const footer=speedHtml.match(new RegExp(`<p class="perf-where"><strong>${rows} points</strong>, ([^:]+): (\\d+) browser launches per library and (\\d+) samples[^<]*all (\\d+) readings: processor use of (\\d+)% of one core at the start[^<]*at most (\\d+)% of one core`))
    assert.ok(footer,rows+" points has a footer of its own")
    assert.deepEqual(footer.slice(1).map(String),[new Date(run.generatedAt).toLocaleDateString("en-GB",{day:"numeric",month:"long",year:"numeric",timeZone:"UTC"}),
      run.rounds,run.samples,run.machine.samples.length,run.machine.start.busyPercent,run.machine.maxOtherCpuPercent].map(String))
    for(const [i,[,...cells]] of speedRows.slice(k*systems.length,(k+1)*systems.length).entries())
      for(const [j,stage] of speedStages.entries()){
        const metric=run.metrics[systems[i]][stage.key]
        const [median,p95]=cells[j].split("p95").map(part=>part.trim())
        shows(median,metric.p50Ms,rows+" "+systems[i]+" "+stage.key+" median")
        shows(p95,metric.p95Ms,rows+" "+systems[i]+" "+stage.key+" p95")
      }
    for(const stage of speedStages)
      assert.deepEqual(chartData(speedHtml).find(chart=>chart.id===`speed-${stage.key}-${run.fixture.rows}`).rows.map(row=>row.milliseconds),
        systems.map(id=>run.metrics[id][stage.key].p50Ms))
  }
  console.log(`Performance reports: ${languageMetrics.length} language metrics, ${sizes.systems.length} sizes and ${withSpeed.speed.length} speed sizes checked; ${refusals} unpublishable reports refused`)
}finally{
  rmSync(scratch,{recursive:true,force:true})
}
