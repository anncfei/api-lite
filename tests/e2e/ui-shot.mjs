import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP(process.env.APILITE_CDP_URL ?? "http://127.0.0.1:9222");
const context = browser.contexts()[0];
const page = context.pages()[0] ?? (await context.newPage());
await page.waitForLoadState("domcontentloaded");
await page.waitForTimeout(1000);

const metrics = await page.evaluate(() => ({
  fontScale: document.documentElement.dataset.fontSize,
  bodyFont: getComputedStyle(document.body).fontSize,
  nativeSelects: document.querySelectorAll("select").length,
  triggers: document.querySelectorAll(".select-trigger").length,
  statusFont: getComputedStyle(document.querySelector(".select-trigger") ?? document.body).fontSize,
  viewport: [window.innerWidth, window.innerHeight],
  dpr: window.devicePixelRatio,
}));
console.log(JSON.stringify(metrics, null, 2));

await page.screenshot({ path: "shots/ui-font-main.png" });
const trigger = page.locator(".select-trigger").first();
await trigger.click();
await page.waitForTimeout(250);
await page.screenshot({ path: "shots/ui-font-select-open.png" });
console.log("SHOT_OK");
await browser.close();
