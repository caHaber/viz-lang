import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {launchChrome} from "./chrome.mjs"

const plan = new URL("../../target/viz/viz-lang-Plan.html", import.meta.url)
const browser = await launchChrome()
try {
  const page = await browser.newPage()
  await page.addInitScript(() => Object.defineProperty(navigator, "gpu", {value: undefined}))
  const html = readFileSync(plan)
  for (const [address, label, target] of [
    [plan.href, "viz-lang Studio", new URL("./viz-lang-Studio.html", plan).href],
    ["https://viz.test/project/viz-lang-Plan.html", "viz-lang gallery", "https://viz.test/project/index.html"],
    ["https://viz.test/plan", "viz-lang gallery", "https://viz.test/examples"],
  ]) {
    if (address.startsWith("https:")) {
      await page.route(address, route => route.fulfill({contentType: "text/html", body: html}))
      await page.route(target, route => route.fulfill({contentType: "text/html", body: "<title>Destination</title>"}))
    }
    await page.goto(address)
    const link = page.getByRole("link", {name: label})
    assert.equal(await link.evaluate(anchor => anchor.href), target)
    await link.press("Enter")
    await page.waitForURL(target)
    if (address.startsWith("file:")) assert.equal(await page.locator("#galleryBack").count(), 1)
  }
  console.log("Plan standalone, Pages and hosted keyboard navigation passed")
} finally {
  await browser.close()
}
