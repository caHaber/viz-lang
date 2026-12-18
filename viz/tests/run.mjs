// Run the browser regression suite with the repository as the working directory.
// This keeps file paths and build scripts stable for both `node viz/tests/run.mjs`
// and `npm --prefix viz test`.
import {buildBrowser} from "./build.mjs"
import {spawnSync} from "node:child_process"
import {fileURLToPath} from "node:url"
import {dirname,resolve} from "node:path"

const repo=resolve(dirname(fileURLToPath(import.meta.url)),"../..")
const tests=[
  "browser", "semantic", "numeric-ir", "numeric-guard", "numeric-class", "arrow-revision", "arrow-review-ui", "arrow-keyed", "arrow-keyed-ui", "compiler-policy", "policy", "dot-motion", "dot-engine", "interaction-view", "interaction-browser", "playback", "motion", "timeline-export", "studio-timeline", "guide-labels", "guide-browser", "guide-brush", "guide-editor", "buoys", "graph-dependencies", "incremental", "studio", "sampling", "tide-interval", "tide-interval-ui", "gauges", "sampled-band", "layout-reuse", "typed-layout", "spatial-sign", "table-layout-studio", "arrow-export", "arrow-downloads", "reduction-finish", "extrema", "deviation", "facets", "availability", "webgpu-required", "reference", "compute", "library", "linked", "histogram-chart", "fraction-reference", "fraction-ui", "linked-density", "density-ui", "density-line-ui", "mixed-ui", "consumer-replacement", "consumer-swap-ui", "consumer-ports", "consumer-ports-ui", "frame-pacing", "equal-tail-ui", "stream", "compact", "stream-lab", "stream-reference", "ridge-profile", "ridge-links", "dense", "edit", "snapshot", "snapshot-precision", "studio-revision", "data-revision", "fixture-review", "camera-fixture-review", "station-fixture", "requirements-ui", "requirements-transfer", "multiview", "comparison-revision", "compare", "inspect",
  "navigation", "plan-navigation", "routes", "tutorial", "api-reference", "site", "performance-reports", "performance", "lunar-links", "iris-links", "study-links", "flight-plan", "flight-links", "gallery-sources", "standalone", "diagram-parity", "architecture", "gallery-index", "gallery-values", "gallery-inspect", "gallery-navigation", "gallery-coverage", "atlas", "atlas-startup", "atlas-match", "placement", "instruments", "volume", "volume-column", "volume-focus", "surface-render", "surface-study", "volume-profile", "volume-links", "volume-interval", "contour", "contour-links", "flow", "flow-advance", "flow-profile", "flow-links", "study-replay", "signal",
]

const args=process.argv.slice(2)
const keepGoing=args.includes("--no-fail-fast")
const requested=args.filter(arg=>arg!=="--no-fail-fast")
const selected=requested.length?requested:tests
for(const name of selected)if(!tests.includes(name))throw Error("Unknown browser regression: "+name)
buildBrowser()
const failed=[]
for(const name of selected){
  console.log(`\n=== ${name} browser regression ===`)
  const result=spawnSync(process.execPath,[`viz/tests/${name}.mjs`],{
    cwd:repo,env:{...process.env,VIZ_TEST_BUNDLE_OWNER:String(process.pid)},stdio:"inherit",
  })
  if(result.status===0)continue
  const reason=result.error?.message||result.signal||("exit code "+result.status)
  console.error(`${name} failed (${reason})`)
  failed.push(name)
  if(!keepGoing||result.signal==="SIGINT"||result.signal==="SIGTERM")break
}
if(failed.length){
  console.error("\nFailed browser regressions: "+failed.join(" "))
  process.exitCode=1
}else console.log(`\nAll ${selected.length} browser regression tests passed.`)
