// Render the performance page's figures, tables and environment notes from
// the committed benchmark reports. Every number on the page comes from a
// report that bench/site-performance.mjs accepted; nothing here is typed in.
import {readFileSync} from "node:fs"
import {libraries} from "../../bench/browser/libraries.mjs"
import {languageFile,languageMetrics,loadPerformance,sizesFile,speedStages} from "../../bench/site-performance.mjs"
import {escapeHtml,repository} from "./shell.mjs"

const chartSource=readFileSync(new URL("./performance.viz",import.meta.url),"utf8")
const reports=repository+"/blob/main/bench/reference/performance/"
// The reference layout path that the chart speed benchmark times refuses
// more rows than this (viz/src/dense.rs).
const referenceRowLimit=50000
// The scatter sizes the chart speed comparison is planned for. The page
// lists each one without a committed report as not measured yet.
const plannedSpeedRows=[10000,referenceRowLimit]

const names={viz:"viz-lang",...Object.fromEntries(Object.entries(libraries).map(([id,library])=>[id,library.name]))}
const barNames={...names,...Object.fromEntries(Object.entries(libraries).map(([id,library])=>[id,library.short??library.name]))}
const grouped=new Intl.NumberFormat("en-US")

// Three significant digits, so a warm check of a few hundredths of a
// millisecond keeps its precision; whole milliseconds from 1,000 up.
export function formatMs(value){
  if(value>=999.5)return grouped.format(Math.round(value))
  return value.toPrecision(3)
}
const kB=bytes=>grouped.format(Math.round(bytes/1000))
const ratio=(a,b)=>{
  const value=a/b
  return value>=10?grouped.format(Math.round(value)):value.toFixed(1)
}
const day=iso=>new Date(iso).toLocaleDateString("en-GB",{day:"numeric",month:"long",year:"numeric",timeZone:"UTC"})
const list=items=>items.length<2?items.join(""):items.slice(0,-1).join(", ")+" and "+items.at(-1)

function definition(name){
  const start=chartSource.indexOf("pub chart "+name+"(")
  const end=chartSource.indexOf("\n}\n",start)
  if(start<0||end<0)throw Error("performance.viz lacks chart "+name)
  return chartSource.slice(start,end+2)
}

// A figure is a plot area for the browser module, a caption and the
// viz-lang definition that draws it. The rows and names go to the page's
// JSON so the plot and the table beside it show the same values.
function figure(charts,{id,name,rows,categories,label,caption,size=""}){
  charts.push({id,name,source:chartSource,rows,categories,label})
  return `<figure class="perf-figure${size}" data-chart="${id}">
<div class="perf-plot"></div>
<figcaption>${caption}</figcaption>
<details class="perf-source"><summary>viz-lang source</summary><pre><code>${escapeHtml(definition(name))}</code></pre></details>
</figure>`
}

// The first column names each row; every other column holds numbers.
// Each group is a tbody; a labelled group starts with a row naming it.
function table(head,groups){
  return `<div class="table-scroll"><table class="facts perf-table">
<thead><tr>${head.map((cell,i)=>`<th scope="col"${i?' class="num"':""}>${cell}</th>`).join("")}</tr></thead>
${groups.map(({label,rows})=>`<tbody>
${label?`<tr class="perf-group"><th scope="rowgroup" colspan="${head.length}">${label}</th></tr>\n`:""}${rows.map(row=>`<tr>${row.map((cell,i)=>i?`<td class="num">${cell}</td>`:`<th scope="row">${cell}</th>`).join("")}</tr>`).join("\n")}
</tbody>`).join("\n")}</table></div>`
}

const described=(name,detail)=>`${name}<span class="perf-detail">${detail}</span>`
const memory=bytes=>(bytes/2**30).toFixed(1)+" GiB"
const machineName=environment=>escapeHtml(environment.model??environment.cpu)
function where(environment){
  return `<strong>Measured on ${machineName(environment)}.</strong> ${escapeHtml(environment.cpu)} × ${environment.logicalCpuCount}, ${memory(environment.hostMemoryBytes)} memory, ${escapeHtml(environment.platform)} ${escapeHtml(environment.release)} ${escapeHtml(environment.architecture)}`
}
// Each clause names a reading the run actually made. Computers without the
// Raspberry Pi firmware's clock report record null and make no clock claim.
function quiet(machine){
  const clocked=machine.samples.every(sample=>Number.isInteger(sample.throttled))
  const memory=Number.isFinite(machine.minFreeMemoryPercent)?`, at least ${machine.minFreeMemoryPercent}% of memory free`:""
  const temperature=Number.isFinite(machine.maxTemperatureC)?`, CPU at most ${machine.maxTemperatureC.toFixed(1)} °C`:""
  const clock=clocked?(temperature?" with":",")+" no clock limit":""
  return `The machine stayed quiet through all ${machine.samples.length} readings: processor use of ${machine.start.busyPercent}% of one core at the start across ${machine.start.logicalCpus} cores, other programs using at most ${machine.maxOtherCpuPercent}% of one core${memory}${temperature}${clock}.`
}

function languageSection(language,charts){
  const metric=id=>language.metrics[id]
  const groups={
    warm:{title:"In a running compiler",chart:"warm",
      caption:"Median time for each operation in one Wasm compiler kept running in Node. Lower is faster."},
    cli:{title:"In a fresh viz process",chart:"cli",
      caption:"Median time for each command, starting the release <code>viz</code> process every time. Lower is faster."},
  }
  const figures=Object.entries(groups).map(([group,{title,chart,caption}])=>{
    const entries=languageMetrics.filter(entry=>entry.group===group)
    const rows=entries.map((entry,operation)=>({operation,milliseconds:metric(entry.id).median_ms}))
    const label=`Bar chart, ${title.toLowerCase()}: `+entries.map(entry=>entry.label+" "+formatMs(metric(entry.id).median_ms)+" ms").join(", ")
    return `<h3>${title}</h3>
${figure(charts,{id:"language-"+chart,name:"timing",rows,categories:entries.map(entry=>entry.label),label,caption})}
${table(["Operation","Median ms","p95 ms","Samples"],[{rows:entries.map(entry=>{
  const value=metric(entry.id)
  return [described(entry.label,escapeHtml(entry.what)),formatMs(value.median_ms),formatMs(value.p95_ms),grouped.format(value.n)]
})}])}`
  }).join("\n")
  const environment=language.environment
  const solver=environment.solver?`Z3 for library laws: ${escapeHtml(environment.solver)}.`:
    "No Z3 solver was installed, so the library check ran without proving laws with a solver."
  return `<section id="language" aria-labelledby="language-title">
<h2 id="language-title">The language itself</h2>
<p>These timings answer how long a person, an editor or an agent waits for viz-lang to check a program. The standard library holds ${language.defs} definitions. Warm operations reuse one compiler; fresh processes include starting <code>viz</code>, opening its project database and exiting.</p>
<p class="perf-where">${where(environment)}. Node ${escapeHtml(environment.node)}. ${solver} ${day(language.generatedAt)}. ${quiet(language.machine)}</p>
${figures}
</section>`
}

function sizeSection(sizes,charts){
  const systems=sizes.systems
  const rows=systems.map((system,index)=>({system:index,kilobytes:system.gzipBytes/1000}))
  const label="Bar chart of download size, gzip: "+systems.map(system=>system.name+" "+kB(system.gzipBytes)+" kB").join(", ")
  return `<section id="size" aria-labelledby="size-title">
<h2 id="size-title">Download size</h2>
<p>Before a chart can draw, the browser downloads the library. viz-lang's download is its engine, <code>engine.js</code>, and the whole compiler as WebAssembly, <code>viz.wasm</code>, because the page checks each chart before drawing it. Each library is the build its package documents for a script tag.</p>
${figure(charts,{id:"size",name:"download",rows,categories:systems.map(system=>barNames[system.id]),label,
  caption:"Bytes sent over the network with gzip compression, in kilobytes of 1,000 bytes. Lower downloads sooner."})}
${table(["Library","Raw bytes","Gzip bytes"],[{rows:systems.map(system=>[
  described(escapeHtml(system.name),escapeHtml(system.version)+" · "+system.files.map(file=>"<code>"+escapeHtml(file.file).replaceAll("/","/<wbr>")+"</code>").join(" + ")),
  grouped.format(system.bytes),grouped.format(system.gzipBytes)])}])}
<p class="perf-where">Weighed with ${escapeHtml(sizes.compression)} on ${day(sizes.generatedAt)}. The viz-lang files were built from this repository; their SHA-256 hashes are in the <a href="${reports}${sizesFile}">size report</a>.</p>
</section>`
}

// The loader admits several sizes only from one computer, browser, adapter
// and set of library versions, so those come from the first report; each
// run's date, counts and machine readings are its own.
function speedSection(speed,charts){
  const first=speed[0]
  const systems=["viz",...Object.keys(libraries)].filter(id=>first.reproduction.systems.includes(id))
  const sizes=speed.map(report=>report.fixture.rows)
  const panels=speedStages.map(stage=>`<h3>${stage.label}</h3>
<p class="muted">${stage.what}.</p>
<div class="perf-multiples">
${speed.map(report=>{
    const medians=systems.map(id=>report.metrics[id][stage.key].p50Ms)
    return figure(charts,{id:`speed-${stage.key}-${report.fixture.rows}`,name:"speed",size:" perf-small",
      rows:medians.map((milliseconds,system)=>({system,milliseconds})),categories:systems.map(id=>barNames[id]),
      label:`Bar chart, ${stage.label.toLowerCase()} with ${grouped.format(report.fixture.rows)} points: `+
        systems.map((id,i)=>names[id]+" "+formatMs(medians[i])+" ms").join(", "),
      caption:`${grouped.format(report.fixture.rows)} points · median ms, lower is faster`})
  }).join("\n")}
</div>`).join("\n")
  // Columns are the stages and each size is a row group, so the table keeps
  // four columns however many sizes have reports.
  const head=["Library",...speedStages.map(stage=>stage.label)]
  const groups=speed.map(report=>({label:`${grouped.format(report.fixture.rows)} points`,rows:systems.map(id=>[escapeHtml(names[id]),...speedStages.map(stage=>{
    const metric=report.metrics[id][stage.key]
    return `${formatMs(metric.p50Ms)} ms<span class="perf-detail">p95 ${formatMs(metric.p95Ms)}</span>`
  })])}))
  const environment=first.environment
  const versions=systems.filter(id=>id!=="viz").map(id=>`${names[id]} ${escapeHtml(first.systems[id].version)} (${escapeHtml(environment.renderer[id])})`)
  const adapter=environment.adapter
  return `<section id="speed" aria-labelledby="speed-title">
<h2 id="speed-title">Chart speed against other libraries</h2>
<p>Each library draws the same scatter plot of ${list(sizes.map(rows=>grouped.format(rows)))} seeded points on a ${first.fixture.geometry.width} × ${first.fixture.geometry.height} canvas at device pixel ratio 1, with the same plot rectangle and ${first.fixture.geometry.radius*2} px round marks. Each library uses the settings its documentation recommends for large scatter plots. A timing ends at the library's own completion signal plus two animation frames, and each library's marks are checked against viz-lang's in a screenshot before its timings count. The sizes are the ones with a committed report; the <a href="#sizes">method</a> says why they stop at ${grouped.format(referenceRowLimit)} points for now.</p>
${panels}
${table(head,groups)}
<p class="perf-where">${where(environment)}. Chrome ${escapeHtml(environment.browserVersion)} with the ${escapeHtml(adapter.vendor)} ${escapeHtml(adapter.architecture)} WebGPU adapter. ${list(versions)}.</p>
${speed.map(report=>`<p class="perf-where"><strong>${grouped.format(report.fixture.rows)} points</strong>, ${day(report.generatedAt)}: ${report.rounds} browser launches per library and ${report.samples} samples of each warm operation per launch. ${quiet(report.machine)}</p>`).join("\n")}
</section>`
}

// Generated from the reports so a change in the numbers changes the text.
function slowerSection(data){
  const items=[]
  const vizSize=data.sizes.systems[0]
  const others=data.sizes.systems.slice(1)
  const smaller=others.filter(system=>system.gzipBytes<vizSize.gzipBytes)
  const larger=others.filter(system=>system.gzipBytes>vizSize.gzipBytes)
  if(smaller.length)items.push(`<li><strong>Download size.</strong> viz-lang downloads ${kB(vizSize.gzipBytes)} kB with gzip, more than ${list(smaller.map(system=>`${escapeHtml(system.name)} (${kB(system.gzipBytes)} kB)`))}${larger.length?`; only ${list(larger.map(system=>`${escapeHtml(system.name)} (${kB(system.gzipBytes)} kB)`))} ${larger.length>1?"are":"is"} larger`:""}. Most of it is the compiler, which a page needs to check charts in the browser.</li>`)
  const warm=data.language.metrics["wasm.warm.terrain"].median_ms
  const fresh=data.language.metrics["cli.check.terrain"].median_ms
  items.push(`<li><strong>Starting a process.</strong> A fresh <code>viz check</code> of terrain.viz takes ${formatMs(fresh)} ms, ${ratio(fresh,warm)} times the ${formatMs(warm)} ms of the same check in a running compiler. Tools that check often should keep one compiler running.</li>`)
  for(const report of data.speed){
    for(const stage of speedStages){
      const viz=report.metrics.viz[stage.key].p50Ms
      const faster=Object.keys(libraries).filter(id=>report.metrics[id]&&report.metrics[id][stage.key].p50Ms<viz)
      if(faster.length)items.push(`<li><strong>${stage.label}, ${grouped.format(report.fixture.rows)} points.</strong> ${list(faster.map(id=>`${names[id]} (${formatMs(report.metrics[id][stage.key].p50Ms)} ms)`))} ${faster.length>1?"finish":"finishes"} before viz-lang (${formatMs(viz)} ms).</li>`)
    }
  }
  return `<section id="slower" aria-labelledby="slower-title">
<h2 id="slower-title">Where viz-lang is slower or larger</h2>
<ul>
${items.join("\n")}
</ul>
</section>`
}

// One command per committed size, with the options that report recorded.
// Before any is committed, the example names the first size the page expects.
function speedCommands(speed){
  const all=["viz",...Object.keys(libraries)].join(",")
  if(!speed.length)return [`node bench/browser/compare.mjs --systems=${all} --rows=10000 --out=bench/reference/performance/scatter-10000.json`]
  return speed.map(report=>`node bench/browser/compare.mjs --systems=${report.reproduction.systems.join(",")} --transport=${escapeHtml(report.reproduction.transport)} --rows=${report.fixture.rows} --rounds=${report.rounds} --samples=${report.samples} --out=bench/reference/performance/scatter-${report.fixture.rows}.json`)
}

function methodSection(data){
  return `<section id="method" aria-labelledby="method-title">
<h2 id="method-title">Method</h2>
<h3>Why these libraries</h3>
<p>Vega is a declarative grammar of graphics, the closest design to viz-lang's chart blocks. ECharts is a widely used library with a large-data mode for Canvas. Plotly.js draws its <code>scattergl</code> traces with WebGL, the nearest GPU-drawn alternative. Chart.js is a small, popular Canvas library. Together they cover a declarative grammar, Canvas, WebGL and a general-purpose library.</p>
<h3 id="sizes">Why chart speed stops at ${grouped.format(referenceRowLimit)} points</h3>
<p>The chart speed section shows each scatter size that has a committed report, up to ${grouped.format(referenceRowLimit)} points for now. viz-lang's reference layout path, which the comparison times, refuses more than ${grouped.format(referenceRowLimit)} row-series pairs (<code>viz/src/dense.rs</code>). Comparisons at 100,000 and 1,000,000 points wait for a resident GPU path that keeps the points on the device.</p>
<h3>Why these measurements</h3>
<p>A warm check is what an editor or an agent waits for while it changes a program. A fresh process is what a script or a build waits for. The download is what a visitor waits for before anything draws. Chart speed covers the first frame and the two warm interactions people repeat most, recoloring and brushing.</p>
<h3>Rules for every number</h3>
<ul>
<li>Every number on this page is read from a committed report that keeps its raw samples, and the page refuses a report whose median or p95 does not match those samples.</li>
<li>Each benchmark refuses to start unless the computer is quiet: its processors together at most a quarter busy over two seconds, other programs using at most a quarter of its cores, at least 40% of memory free, a Mac on mains power and out of low power mode, and a Raspberry Pi with no clock limit from the firmware. While it runs, every limit but the first still holds and a Mac must not sleep. The load average is recorded but not judged, because it counts the benchmark's own work and, on a Mac, waits for disk and network. The report keeps every reading, and the page refuses a report that left these limits.</li>
<li>Chart speed is timed only on a hardware WebGPU adapter; the benchmark and the page refuse a software one.</li>
<li>Medians and p95 are nearest-rank percentiles. Numbers from different computers are never compared with each other.</li>
</ul>
<h3>Reproduce</h3>
<div class="code shell"><div class="label">Terminal · from the repository root</div><pre><span class="prompt">$ </span>cargo build --release --locked --bin viz
<span class="prompt">$ </span>VIZ_BIN=target/release/viz node viz/build.mjs
<span class="prompt">$ </span>npm --prefix bench/browser ci --ignore-scripts
<span class="prompt">$ </span>python3 -m venv target/solver
<span class="prompt">$ </span>target/solver/bin/python -m pip install z3-solver==5.5.0.0
<span class="prompt">$ </span>VIZ_Z3="$PWD/target/solver/bin/z3" node bench/headless.mjs 31 --out=bench/reference/performance/${languageFile}
<span class="prompt">$ </span>node bench/sizes.mjs --out=bench/reference/performance/${sizesFile}
${speedCommands(data.speed).map(command=>`<span class="prompt">$ </span>${command}\n`).join("")}<span class="prompt">$ </span>npm --prefix viz run site:pages</pre></div>
<p>The reports are in <a href="${repository}/tree/main/bench/reference/performance"><code>bench/reference/performance</code></a>. The page's charts are drawn by viz-lang through WebGPU from <a href="${repository}/blob/main/viz/site/performance.viz"><code>performance.viz</code></a>. Without WebGPU each chart says so, and the tables carry the same numbers.</p>
</section>`
}

function summary(data){
  const metric=id=>data.language.metrics[id].median_ms
  const viz=data.sizes.systems[0]
  const tiles=[
    [formatMs(metric("wasm.warm.terrain"))+" ms","to check a chart again in a running compiler"],
    [formatMs(metric("wasm.warm.preview_field"))+" ms","to preview a one-field chart edit"],
    [formatMs(metric("cli.check.terrain"))+" ms","for a fresh <code>viz check</code> process"],
    [kB(viz.gzipBytes)+" kB","gzip download of the engine and compiler"],
  ]
  return `<dl class="perf-summary">
${tiles.map(([value,text])=>`<div><dt>${text}</dt><dd>${value}</dd></div>`).join("\n")}
</dl>
<p class="perf-summary-note muted">Language timings are medians measured on ${machineName(data.language.environment)}.</p>
${status(data)}`
}

// What the committed reports cover and what they do not cover yet, stated
// before any section so a missing comparison is never read as a slow one.
function status(data){
  const others=list(Object.values(libraries).map(library=>library.name))
  const timed=new Set(data.speed.map(report=>report.fixture.rows))
  const missing=plannedSpeedRows.filter(rows=>!timed.has(rows))
  const measured=[
    `<a href="#language">Checking and previewing programs</a>, in a running compiler and in a fresh <code>viz</code> process, on ${machineName(data.language.environment)}, ${day(data.language.generatedAt)}.`,
    `<a href="#size">Download size</a> of viz-lang, ${others}, ${day(data.sizes.generatedAt)}.`,
    ...data.speed.map(report=>`<a href="#speed">Chart speed</a> against ${others} at ${grouped.format(report.fixture.rows)} points, on ${machineName(report.environment)}, ${day(report.generatedAt)}.`),
  ]
  const pending=[
    ...(missing.length?[`Chart speed against ${others} at ${list(missing.map(rows=>grouped.format(rows)))} points. It needs a quiet computer whose browser has a hardware WebGPU adapter. The Raspberry Pi that timed the language has none, and no such run is committed yet.`]:[]),
    `Chart speed at 100,000 and 1,000,000 points. viz-lang's reference layout path stops at ${grouped.format(referenceRowLimit)} points, so these wait for a resident GPU path (<a href="#sizes">why</a>).`,
  ]
  const column=(title,items)=>`<div><h2>${title}</h2>
<ul>
${items.map(item=>`<li>${item}</li>`).join("\n")}
</ul></div>`
  return `<div class="perf-status">
${column("Measured",measured)}
${column("Not measured yet",pending)}
</div>`
}

export function renderPerformance(data=loadPerformance()){
  const charts=[]
  const sections=[
    data.speed.length&&["speed","Chart speed",speedSection(data.speed,charts)],
    ["size","Download size",sizeSection(data.sizes,charts)],
    ["language","The language itself",languageSection(data.language,charts)],
    ["slower","Where viz-lang is slower",slowerSection(data)],
    ["method","Method",methodSection(data)],
  ].filter(Boolean)
  return {
    "<!--PERFORMANCE_SUMMARY-->":summary(data),
    "<!--PERFORMANCE_TOC-->":sections.map(([id,label])=>`<li><a href="#${id}">${label}</a></li>`).join("\n"),
    "<!--PERFORMANCE_SECTIONS-->":sections.map(([,,html])=>html).join("\n"),
    // JSON inside a script element must not be able to close it.
    "<!--PERFORMANCE_DATA-->":`<script type="application/json" id="performance-data">${JSON.stringify({charts}).replaceAll("<","\\u003c")}</script>`,
  }
}
