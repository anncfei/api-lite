import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const contexts = browser.contexts();
console.log("contexts:", contexts.length);
const context = contexts[0];
const pages = context.pages();
console.log("pages:", pages.length);
const page = pages[0] ?? (await context.newPage());
await page.waitForLoadState("domcontentloaded");
await page.waitForTimeout(500);
console.log("title:", await page.title());
const text = await page.locator("body").innerText();
console.log(text.slice(0, 1200));
console.log("inputs:", await page.locator("input").count());
console.log("buttons:", await page.locator("button").count());
await page.screenshot({ path: "shots/e2e-initial.png" });
process.exit(0);
