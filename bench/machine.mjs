// Read how busy the computer is before and during a timing run. Other work on
// the same machine changes every timing, so a published run must start quiet
// and keep these readings beside its results.
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {arch,cpus,loadavg,platform,release,totalmem} from "node:os"

function freeMemoryPercent(){
  if(platform()==="darwin"){
    // macOS counts compressed and cached pages as used in os.freemem(); its
    // own pressure tool reports the share it can hand out without paging.
    const text=execFileSync("memory_pressure",{encoding:"utf8"})
    const match=text.match(/System-wide memory free percentage:\s*(\d+)%/)
    return match?Number(match[1]):null
  }
  if(platform()==="linux"){
    const info=readFileSync("/proc/meminfo","utf8")
    const field=name=>Number(info.match(new RegExp("^"+name+":\\s+(\\d+) kB","m"))?.[1])
    const total=field("MemTotal"),available=field("MemAvailable")
    return total&&available?Math.round(available/total*100):null
  }
  return null
}

function swapUsedBytes(){
  if(platform()==="darwin"){
    const text=execFileSync("sysctl",["-n","vm.swapusage"],{encoding:"utf8"})
    const match=text.match(/used = ([\d.]+)M/)
    return match?Math.round(Number(match[1])*1024*1024):null
  }
  if(platform()==="linux"){
    const info=readFileSync("/proc/meminfo","utf8")
    const field=name=>Number(info.match(new RegExp("^"+name+":\\s+(\\d+) kB","m"))?.[1])
    return (field("SwapTotal")-field("SwapFree"))*1024
  }
  return null
}

function temperatureC(){
  if(platform()!=="linux")return null
  try{return Number(readFileSync("/sys/class/thermal/thermal_zone0/temp","utf8"))/1000}catch{return null}
}

// A Raspberry Pi reports whether its firmware is limiting the clock now in
// the low four bits of get_throttled: under-voltage, frequency capping,
// throttling and the soft temperature limit. Other computers have no such
// tool and record null.
function throttled(){
  if(platform()!=="linux")return null
  try{
    const text=execFileSync("vcgencmd",["get_throttled"],{encoding:"utf8",stdio:["ignore","pipe","ignore"]})
    const match=text.match(/throttled=(0x[0-9a-f]+)/i)
    return match?Number(match[1]):null
  }catch{return null}
}

// Processor use of everything outside this benchmark's own process tree, in
// percent of one processor. The load average cannot separate the two: it
// still carries the benchmark's own browser for a minute after it closes.
function otherCpuPercent(){
  const rows=execFileSync("ps",["-Ao","pid=,ppid=,pcpu="],{encoding:"utf8"}).trim().split("\n")
    .map(line=>line.trim().split(/\s+/).map(Number))
  const children=new Map()
  for(const [pid,ppid] of rows)children.set(ppid,[...(children.get(ppid)??[]),pid])
  const own=new Set([process.pid])
  for(const pid of own)for(const child of children.get(pid)??[])own.add(child)
  return Math.round(rows.filter(([pid])=>!own.has(pid)).reduce((sum,[,,cpu])=>sum+(cpu||0),0))
}

// The last wake from sleep, so a run that spans a sleep is caught: its
// timings would include time the computer was not running.
function wakeTime(){
  if(platform()!=="darwin")return null
  const text=execFileSync("sysctl",["-n","kern.waketime"],{encoding:"utf8"})
  return text.match(/sec = (\d+)/)?.[1]??null
}

// Busy time of all processors together over two seconds, in percent of one
// processor (four fully busy processors read 400), from the kernel's own
// per-processor counters. macOS also counts threads waiting on disk or the
// network in its load average, which can read 30 on an idle machine that has
// just woken, so the start of timing is judged by this measure instead.
export async function processorBusyPercent(seconds=2){
  const total=()=>cpus().reduce((sum,{times})=>{
    const all=times.user+times.nice+times.sys+times.idle+times.irq
    return {busy:sum.busy+all-times.idle,all:sum.all+all}
  },{busy:0,all:0})
  const before=total()
  await new Promise(resolve=>setTimeout(resolve,seconds*1000))
  const after=total()
  return Math.round((after.busy-before.busy)/(after.all-before.all)*cpus().length*100)
}

// A laptop on battery or in a maintenance wake with its lid closed is not a
// machine anyone would time on: it can throttle, and it sleeps again within
// seconds. Linux reports neither here.
function power(){
  if(platform()!=="darwin")return {source:null,lowPowerMode:null}
  const battery=execFileSync("pmset",["-g","batt"],{encoding:"utf8"})
  const settings=execFileSync("pmset",["-g"],{encoding:"utf8"})
  return {source:battery.match(/drawing from '([^']+)'/)?.[1]??null,
    lowPowerMode:/lowpowermode\s+1/.test(settings)}
}

export function machineState(){
  const [load1,load5,load15]=loadavg()
  return {
    at:new Date().toISOString(),load1,load5,load15,logicalCpus:cpus().length,
    otherCpuPercent:otherCpuPercent(),freeMemoryPercent:freeMemoryPercent(),swapUsedBytes:swapUsedBytes(),
    wakeTime:wakeTime(),power:power(),temperatureC:temperatureC(),throttled:throttled(),
  }
}

export function hostDescription(){
  let model=null
  if(platform()==="darwin"){
    try{model=execFileSync("sysctl",["-n","hw.model"],{encoding:"utf8"}).trim()}catch{/* Older systems lack hw.model. */}
  }
  if(platform()==="linux"){
    try{model=readFileSync("/proc/device-tree/model","utf8").replace(/\0/g,"").trim()}catch{/* Only boards with a device tree name their model. */}
  }
  return {platform:platform(),release:release(),architecture:arch(),cpu:cpus()[0]?.model,model,
    logicalCpuCount:cpus().length,hostMemoryBytes:totalmem(),node:process.version}
}

// Quiet means at most a quarter of the logical processors are in use by
// other programs and at least 40% of memory is free. At the start nothing of
// the benchmark runs yet, so all processors together must also be under a
// quarter busy. Where the firmware reports it, nothing may be limiting the
// processor clock. A run that leaves a limit or spans a sleep is marked
// quiet: false and must not be published. Load averages are recorded only.
export const quietLimits={loadPerCpu:0.25,freeMemoryPercent:40}

export function quietProblems(state,limits=quietLimits,during=false){
  const problems=[]
  const limit=Math.round(state.logicalCpus*limits.loadPerCpu*100)
  if(!during&&state.busyPercent>limit)
    problems.push(`all processors together use ${state.busyPercent}% of a processor, above ${limit}%`)
  if(state.otherCpuPercent>limit)
    problems.push(`other programs use ${state.otherCpuPercent}% of a processor, above ${limit}%`)
  if(state.power.source&&state.power.source!=="AC Power")problems.push(`the computer runs on ${state.power.source}`)
  if(state.power.lowPowerMode)problems.push("low power mode is on")
  if(state.freeMemoryPercent!==null&&state.freeMemoryPercent<limits.freeMemoryPercent)
    problems.push(`free memory ${state.freeMemoryPercent}% is below ${limits.freeMemoryPercent}%`)
  if(state.throttled!==null&&state.throttled!==undefined&&(state.throttled&0xf))
    problems.push(`the firmware is limiting the clock now (throttled=0x${state.throttled.toString(16)})`)
  return problems
}

// Refuse to start timing on a busy machine unless VIZ_BENCH_ALLOW_BUSY=1, and
// then return a record that says so.
export async function requireQuiet(label){
  const state={...machineState(),busyPercent:await processorBusyPercent()}
  const problems=quietProblems(state)
  if(problems.length&&process.env.VIZ_BENCH_ALLOW_BUSY!=="1")
    throw Error(`${label}: the machine is not quiet (${problems.join("; ")}). Wait until it is idle and on mains power, or set VIZ_BENCH_ALLOW_BUSY=1 for a run that will not be published.`)
  return {limits:quietLimits,quietAtStart:!problems.length,problems:problems.map(problem=>state.at+" "+problem),
    start:state,samples:[state]}
}

export function sampleMachine(record){
  const state=machineState()
  record.samples.push(state)
  const problems=quietProblems(state,quietLimits,true)
  if(state.wakeTime!==record.start.wakeTime)problems.push("the computer slept and woke during the run")
  if(problems.length)record.problems.push(...problems.map(problem=>state.at+" "+problem))
  return state
}

export function finishMachine(record){
  const end=sampleMachine(record)
  const free=record.samples.map(sample=>sample.freeMemoryPercent).filter(value=>value!==null)
  const temperatures=record.samples.map(sample=>sample.temperatureC).filter(Number.isFinite)
  return {...record,end,quiet:record.problems.length===0,
    maxLoad1:Math.max(...record.samples.map(sample=>sample.load1)),
    maxOtherCpuPercent:Math.max(...record.samples.map(sample=>sample.otherCpuPercent)),
    minFreeMemoryPercent:free.length?Math.min(...free):null,
    maxTemperatureC:temperatures.length?Math.max(...temperatures):null}
}
