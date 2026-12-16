import { chromium } from 'playwright-core'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { resolve } from 'node:path'
import assert from 'node:assert/strict'

const repo=resolve(fileURLToPath(new URL('../..',import.meta.url)))
const html=resolve(repo,'target/viz/viz-lang-Instruments.html')
const browser=await chromium.launch({channel:'chrome',headless:true})
try {
  const page=await browser.newPage({viewport:{width:1440,height:1000}})
  const errors=[];page.on('pageerror',e=>errors.push(e.message))
  await page.goto(pathToFileURL(html).href)
  await page.waitForFunction(()=>document.querySelector('#renderer')?.textContent!=='INITIALIZING',{timeout:10000})
  assert.equal(await page.locator('#renderer').textContent(),'READY','WebGPU aircraft mesh should render in installed Chrome')
  const aircraft=await page.locator('#flight').screenshot()
  assert.ok(aircraft.length>10_000,'spatial canvas should contain rendered mesh detail, not only a flat clear color')
  assert.equal(await page.title(),'VIZ-LANG / Flight dynamics lab')
  assert.equal(await page.locator('.instrument').count(),4)
  await page.locator('#timeline').fill('800')
  assert.equal(await page.locator('#timeline').inputValue(),'800')
  assert.notEqual(await page.locator('#altValue').textContent(),'3,200')
  const movedTime=await page.locator('#elapsed').textContent()
  assert.equal(movedTime,'06:10')
  const before=await page.locator('.attitude').evaluate(e=>e.getBoundingClientRect().x)
  await page.locator('.attitude .grab').dragTo(page.locator('.scene-label'))
  const after=await page.locator('.attitude').evaluate(e=>e.getBoundingClientRect().x)
  assert.notEqual(before,after)
  await page.locator('#reset').click()
  assert.equal(await page.locator('#timeline').inputValue(),'430')
  await page.setViewportSize({width:390,height:844})
  assert.equal(await page.locator('body').evaluate(e=>e.scrollWidth<=innerWidth),true)
  assert.deepEqual(errors,[])
  console.log('instrument playground browser checks passed')
} finally {await browser.close()}
