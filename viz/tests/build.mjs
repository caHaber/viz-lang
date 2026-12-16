// A suite launched on its own compiles the browser host as usual. The full
// runner supplies one fresh, consistent build to every child process.
import {execFileSync} from "node:child_process"
import {fileURLToPath} from "node:url"

export function buildBrowser(){
  execFileSync(process.execPath,["viz/build.mjs"],{
    cwd:fileURLToPath(new URL("../../",import.meta.url)),stdio:"inherit",
  })
}
export function buildStandalone(){
  if(process.env.VIZ_TEST_BUNDLE_OWNER!==String(process.ppid))buildBrowser()
}
