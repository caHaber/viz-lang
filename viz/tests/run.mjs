// Run the browser regression suite with the repository as the working directory.
// This keeps file paths and build scripts stable for both `node viz/tests/run.mjs`
// and `npm --prefix viz test`.
import {spawnSync} from "node:child_process"
import {fileURLToPath} from "node:url"
import {dirname,resolve} from "node:path"

const repo=resolve(dirname(fileURLToPath(import.meta.url)),"../..")
const tests=[
  "browser", "studio", "compute", "library", "dense", "edit", "inspect",
  "navigation", "atlas", "instruments",
]

for (const name of tests) {
  console.log(`\n=== ${name} browser regression ===`)
  const result=spawnSync(process.execPath,[`viz/tests/${name}.mjs`],{
    cwd:repo,env:process.env,stdio:"inherit",
  })
  if (result.error) {
    console.error(`${name}: could not start test: ${result.error.message}`)
    process.exit(1)
  }
  if (result.signal) {
    console.error(`${name}: test terminated by ${result.signal}`)
    process.exit(1)
  }
  if (result.status!==0) {
    console.error(`${name}: test failed with exit code ${result.status}`)
    process.exit(result.status ?? 1)
  }
}
console.log(`\nAll ${tests.length} browser regression tests passed.`)
