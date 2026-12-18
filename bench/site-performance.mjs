// Read the committed benchmark reports that the website's performance page
// publishes, and refuse any report that should not be published: a missing
// language or size report, a run that was not quiet, a run that overrode a
// gate, chart timings taken on a software WebGPU adapter, or a summary that
// does not match its own raw samples. Scatter reports are optional; the
// chart speed section exists only for the sizes that have one.
import {existsSync,readdirSync,readFileSync} from "node:fs"
import {libraries} from "./browser/libraries.mjs"
import {quietProblems} from "./machine.mjs"

export const reportsFolder=new URL("./reference/performance/",import.meta.url)
export const languageFile="language-pi5.json"
export const sizesFile="sizes.json"
export const scatterPattern=/^scatter-(\d+)\.json$/

// The language metrics bench/headless.mjs records, in the order the page
// shows them. Fresh processes start the release CLI for every sample; warm
// operations reuse one Wasm compiler in Node.
export const languageMetrics=[
  {id:"wasm.warm.terrain",group:"warm",label:"Terrain",what:"Check terrain.viz again, unchanged"},
  {id:"wasm.warm.braid",group:"warm",label:"Braid",what:"Check a one-line program that imports the braid chart"},
  {id:"wasm.warm.library",group:"warm",label:"Library",what:"Check the whole exported standard library"},
  {id:"wasm.warm.preview_field",group:"warm",label:"Preview",what:"Preview a one-field edit to the scatter chart"},
  {id:"wasm.edited.braid",group:"warm",label:"Edit",what:"Check the braid chart after its title changes"},
  {id:"cli.check.terrain",group:"cli",label:"Terrain",what:"Check terrain.viz"},
  {id:"cli.check.braid",group:"cli",label:"Braid",what:"Check a file that imports the braid chart"},
  {id:"cli.check.library_with_solver",group:"cli",label:"Library",what:"Check the exported standard library"},
  {id:"cli.sqlite.preview_field",group:"cli",label:"Preview",what:"Preview a one-field edit stored in a project database"},
]

export const speedStages=[
  {key:"firstTotalReady",label:"First frame",what:"Load the data, build the chart and draw it once"},
  {key:"recolorReady",label:"Warm recolor",what:"Change every mark's color in a drawn chart"},
  {key:"brushReady",label:"Warm brush",what:"Move a brush and highlight the marks inside it"},
]

class ReportError extends Error {
  constructor(file,message){
    super(file+": "+message)
    this.name="ReportError"
  }
}

const isSha256=value=>typeof value==="string"&&/^[0-9a-f]{64}$/.test(value)
const positive=value=>Number.isFinite(value)&&value>0

// Both benchmark scripts take the nearest-rank percentile of the raw samples.
export function nearestRank(raw,p){
  const sorted=raw.toSorted((a,b)=>a-b)
  return sorted[Math.ceil(sorted.length*p)-1]
}

function checkSummary(file,name,raw,median,p95,n){
  if(!Array.isArray(raw)||raw.length!==n||n<2||!raw.every(value=>Number.isFinite(value)&&value>=0))
    throw new ReportError(file,name+" needs at least two finite raw samples")
  // headless.mjs rounds its summary to four decimals.
  const close=(a,b)=>Math.abs(a-b)<=5e-5*Math.max(1,Math.abs(b))
  if(!close(median,nearestRank(raw,.5))||!close(p95,nearestRank(raw,.95)))
    throw new ReportError(file,name+" summary does not match its raw samples")
}

function checkQuiet(file,machine,overrides){
  if(!machine||machine.quiet!==true||!Array.isArray(machine.problems)||machine.problems.length)
    throw new ReportError(file,"the machine was not quiet for the whole run")
  const samples=machine.samples
  if(!Array.isArray(samples)||samples.length<2)
    throw new ReportError(file,"the run did not record the machine state")
  // A run without these readings was judged by the load average, which
  // counts the benchmark's own browser; the page states only the
  // processor-use rule.
  if(!samples.every(sample=>Number.isFinite(sample.otherCpuPercent))||!Number.isFinite(machine.maxOtherCpuPercent))
    throw new ReportError(file,"the run did not record other programs' processor use")
  const start=machine.start
  if(!Number.isFinite(start?.busyPercent)||!Number.isInteger(start.logicalCpus))
    throw new ReportError(file,"the run did not measure processor use at its start")
  if(overrides.some(Boolean))throw new ReportError(file,"the run overrode a measurement gate")
  // The quiet flag is the benchmark's own verdict; the page judges the
  // readings again by the rules it states, and shows only summaries that
  // match them.
  const problems=[...quietProblems(start),
    ...samples.flatMap(sample=>quietProblems({...sample,logicalCpus:start.logicalCpus},undefined,true)),
    ...(samples.some(sample=>sample.wakeTime!==start.wakeTime)?["the computer slept and woke during the run"]:[])]
  if(problems.length)throw new ReportError(file,"a reading left the quiet limits: "+problems[0])
  const free=samples.map(sample=>sample.freeMemoryPercent).filter(value=>value!==null)
  const temperatures=samples.map(sample=>sample.temperatureC).filter(Number.isFinite)
  if(machine.maxOtherCpuPercent!==Math.max(...samples.map(sample=>sample.otherCpuPercent))||
    machine.minFreeMemoryPercent!==(free.length?Math.min(...free):null)||
    machine.maxTemperatureC!==(temperatures.length?Math.max(...temperatures):null))
    throw new ReportError(file,"the machine summary does not match its readings")
}

function checkHost(file,environment){
  if(!environment)throw new ReportError(file,"missing environment")
  for(const key of ["platform","release","architecture","cpu","logicalCpuCount","hostMemoryBytes","node"])
    if(environment[key]===undefined||environment[key]===null)throw new ReportError(file,"environment lacks "+key)
}

export function checkLanguage(report,file=languageFile){
  if(report?.schemaVersion!==2)throw new ReportError(file,"expected a bench/headless.mjs report, schema version 2")
  checkHost(file,report.environment)
  if(!isSha256(report.environment.cliSha256)||!isSha256(report.environment.wasmSha256))
    throw new ReportError(file,"the report does not identify the CLI and compiler it timed")
  checkQuiet(file,report.machine,[report.environment.allowBusy])
  if(!Number.isInteger(report.defs)||report.defs<1)throw new ReportError(file,"missing the library definition count")
  for(const {id} of languageMetrics){
    const metric=report.metrics?.[id]
    if(!metric)throw new ReportError(file,"missing metric "+id)
    checkSummary(file,id,metric.raw_ms,metric.median_ms,metric.p95_ms,metric.n)
  }
  return report
}

export function checkSizes(report,file=sizesFile){
  if(report?.schemaVersion!==1||!Array.isArray(report.systems))throw new ReportError(file,"expected a bench/sizes.mjs report")
  const ids=report.systems.map(system=>system.id)
  const expected=["viz",...Object.keys(libraries)]
  if(ids.join()!==expected.join())throw new ReportError(file,"expected systems "+expected.join(", "))
  for(const system of report.systems){
    if(!system.version||!system.files?.length)throw new ReportError(file,system.id+" lacks a version or files")
    for(const entry of system.files)
      if(!positive(entry.bytes)||!positive(entry.gzipBytes)||!isSha256(entry.sha256))
        throw new ReportError(file,system.id+" has an unmeasured file")
    const sum=key=>system.files.reduce((total,entry)=>total+entry[key],0)
    if(system.bytes!==sum("bytes")||system.gzipBytes!==sum("gzipBytes"))
      throw new ReportError(file,system.id+" totals do not match its files")
  }
  return report
}

export function checkScatter(report,file){
  if(report?.schemaVersion!==2||report.reproduction?.protocol!=="matched-scatter@2")
    throw new ReportError(file,"expected a bench/browser/compare.mjs report, protocol matched-scatter@2")
  if(!Number.isInteger(report.rounds)||report.rounds<1||!Number.isInteger(report.samples)||report.samples<2)
    throw new ReportError(file,"expected whole numbers of rounds and samples")
  const environment=report.environment
  checkHost(file,environment)
  const overrides=environment.overrides??{}
  checkQuiet(file,report.machine,[overrides.allowBusy,overrides.allowSoftware])
  for(const adapter of [environment.adapter,environment.preflightAdapter])
    if(!adapter||adapter.software!==false)throw new ReportError(file,"chart speed needs a hardware WebGPU adapter")
  const match=file.match(scatterPattern)
  if(!match||Number(match[1])!==report.fixture?.rows)throw new ReportError(file,"the file name must give the fixture's row count")
  const systems=report.reproduction.systems
  if(!Array.isArray(systems)||!systems.includes("viz")||new Set(systems).size!==systems.length||
    systems.some(id=>id!=="viz"&&!Object.hasOwn(libraries,id)))
    throw new ReportError(file,"unexpected systems")
  if(!Array.isArray(report.parity))throw new ReportError(file,"missing parity checks")
  for(const id of systems){
    for(const {key} of speedStages){
      const metric=report.metrics?.[id]?.[key]
      if(!metric)throw new ReportError(file,"missing "+key+" for "+id)
      checkSummary(file,id+" "+key,metric.rawMs,metric.p50Ms,metric.p95Ms,metric.n)
    }
    if(id==="viz")continue
    const checks=report.parity.filter(entry=>entry.system===id)
    if(checks.length!==report.rounds)throw new ReportError(file,id+" lacks a parity check for every round")
    // The harness stops a round whose frames disagree with viz-lang's. A
    // report is shown only when every recorded frame still meets those limits.
    for(const check of checks)for(const frame of parityFrames)
      if(!parityHolds(check[frame]))
        throw new ReportError(file,`${id} round ${check.round} ${frame} frame does not match viz-lang's marks`)
  }
  return report
}

// Frames and limits of bench/browser/compare.mjs: every foreground pixel of
// each drawing within one CSS pixel of the other's, and total ink within the
// pigment limit the harness recorded for that library.
const parityFrames=["first","recolor","brush"]
function parityHolds(frame){
  const near=frame?.nearbyForeground
  return Array.isArray(near)&&near.length===2&&near.every(share=>Number.isFinite(share)&&share>=.995)&&
    Number.isFinite(frame.pigmentLimit)&&Number.isFinite(frame.rgbPigmentDelta)&&
    frame.rgbPigmentDelta>=0&&frame.rgbPigmentDelta<=frame.pigmentLimit
}

const readJson=(folder,file)=>JSON.parse(readFileSync(new URL(file,folder),"utf8"))

export function loadPerformance(folder=reportsFolder){
  for(const file of [languageFile,sizesFile])
    if(!existsSync(new URL(file,folder)))throw new ReportError(file,"the performance page needs this committed report")
  const speed=readdirSync(folder).filter(file=>scatterPattern.test(file))
    .map(file=>checkScatter(readJson(folder,file),file))
    .sort((a,b)=>a.fixture.rows-b.fixture.rows)
  // Small multiples compare sizes only when one browser on one adapter timed
  // the same library versions drawing the same plot.
  const identity=report=>JSON.stringify([report.environment.model,report.environment.cpu,
    report.environment.browserVersion,report.environment.adapter,report.environment.renderer,
    report.reproduction.systems,report.reproduction.transport,report.fixture.geometry,
    Object.fromEntries(report.reproduction.systems.filter(id=>id!=="viz").map(id=>[id,report.systems[id]?.version]))])
  if(speed.some(report=>identity(report)!==identity(speed[0])))
    throw new ReportError("scatter reports","every size must come from the same computer, browser, adapter, library versions and plot")
  const language=checkLanguage(readJson(folder,languageFile))
  const sizes=checkSizes(readJson(folder,sizesFile))
  // The page describes one compiler: the one it weighed is the one it timed.
  const wasm=sizes.systems[0].files.find(entry=>entry.file==="viz.wasm")
  if(wasm?.sha256!==language.environment.wasmSha256)
    throw new ReportError(sizesFile,"viz.wasm is not the compiler "+languageFile+" timed")
  return {language,sizes,speed}
}
