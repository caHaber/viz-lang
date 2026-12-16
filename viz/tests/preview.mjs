// Encode only actual chart and scene captures. An explicit height gives
// chart cards a common aspect ratio, otherwise retain the original crop.
import assert from "node:assert/strict"
import {writeFileSync} from "node:fs"
import {resolve} from "node:path"

export async function preview(page,name,png,{width=640,height,quality=.9,directory="docs/preview"}={}){
  const encoded=await page.evaluate(async ({source,width,height,quality})=>{
    const bitmap=await createImageBitmap(await (await fetch("data:image/png;base64,"+source)).blob())
    const canvas=document.createElement("canvas")
    canvas.width=width
    canvas.height=height??Math.round(width*bitmap.height/bitmap.width)
    const ctx=canvas.getContext("2d")
    ctx.fillStyle=getComputedStyle(document.body).backgroundColor
    ctx.fillRect(0,0,canvas.width,canvas.height)
    const scale=Math.min(canvas.width/bitmap.width,canvas.height/bitmap.height)
    const w=bitmap.width*scale,h=bitmap.height*scale
    ctx.imageSmoothingQuality="high"
    ctx.drawImage(bitmap,(canvas.width-w)/2,(canvas.height-h)/2,w,h)
    bitmap.close()
    return canvas.toDataURL("image/webp",quality).split(",")[1]
  },{source:png.toString("base64"),width,height,quality})
  const bytes=Buffer.from(encoded,"base64")
  assert.equal(bytes.toString("ascii",8,12),"WEBP")
  writeFileSync(resolve(directory,name+".webp"),bytes)
}

export async function volumeSurfacePreviews(page,volumeUrl,directory){
  for(const scene of ["plume","strata"]){
    const url=new URL(volumeUrl)
    url.hash=scene+"-surface"
    await page.goto("about:blank")
    await page.goto(url.href)
    await page.waitForSelector('#volumeStage[data-style="surface"][data-backend="webgpu"][data-ready="true"]',
      {timeout:90_000})
    assert.equal(await page.inputValue("#volumeDataset"),scene)
    await page.mouse.move(0,0)
    const name=scene+"-surface"
    const png=await page.locator("#volumeCanvas").screenshot()
    await preview(page,name,png,{height:391,directory})
    console.log("Captured "+name)
  }
}
