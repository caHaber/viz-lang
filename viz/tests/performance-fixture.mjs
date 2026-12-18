// A real browser comparison taken with Chrome's SwiftShader WebGPU adapter on
// a Raspberry Pi 5, and the copy of it the page checks use to stand in for a
// hardware report the repository does not hold yet.
import {cpSync,readFileSync,writeFileSync} from "node:fs"
import {join} from "node:path"
import {pathToFileURL} from "node:url"
import {reportsFolder} from "../../bench/site-performance.mjs"

// As recorded it must never be published: the adapter was software and the
// run overrode the software and busy-machine gates.
export const softwareRun=()=>JSON.parse(readFileSync(new URL("../../bench/fixtures/scatter-swiftshader.json",import.meta.url),"utf8"))
export const scatterFile=report=>`scatter-${report.fixture.rows}.json`

// Marks the machine quiet and the run free of overrides, leaving the adapter
// as it was recorded.
export function quiet(report){
  report.machine={...report.machine,quiet:true,problems:[]}
  report.environment.overrides={...report.environment.overrides,allowBusy:false,allowSoftware:false}
  return report
}

// The software run with every gate it failed marked passed. Its timings stay
// the ones SwiftShader measured, so it checks how the page shows a report and
// says nothing about any library's speed.
export function publishable(run=softwareRun()){
  const report=quiet(structuredClone(run))
  for(const adapter of [report.environment.adapter,report.environment.preflightAdapter])adapter.software=false
  return report
}

// The committed reports copied into folder, with extra reports beside them.
export function reportsWith(folder,reports=[]){
  cpSync(reportsFolder,folder,{recursive:true})
  for(const report of reports)writeFileSync(join(folder,scatterFile(report)),JSON.stringify(report))
  return pathToFileURL(folder+"/")
}
