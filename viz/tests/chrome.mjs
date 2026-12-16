import {chromium} from "playwright-core"

// Leave Chrome's adapter selection as-is unless the caller explicitly opts in
// to launch flags, for example to exercise Dawn's software implementation.
export function launchChrome() {
  const executablePath=process.env.VIZ_CHROME_PATH
  const args=JSON.parse(process.env.VIZ_CHROME_ARGS||"[]")
  return chromium.launch({...(executablePath?{executablePath}:{channel:"chrome"}),headless:process.env.VIZ_CHROME_HEADFUL!=="1",args})
}

export async function webGpuAdapter(page) {
  return page.evaluate(async()=>{
    const adapter=await navigator.gpu?.requestAdapter()
    if(!adapter)return null
    const {vendor,architecture,device,description,isFallbackAdapter}=adapter.info
    const software=isFallbackAdapter||/swiftshader|llvmpipe|lavapipe|software/i.test(
      [vendor,architecture,device,description].join(" "))
    return {vendor,architecture,device,description,software}
  })
}
