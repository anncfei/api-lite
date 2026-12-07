import { chromium } from "playwright-core";
const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
await page.locator('button[title^="保存"]').click();
await page.waitForTimeout(1200);
console.log((await page.locator("body").innerText()).slice(0,800));
await page.screenshot({ path: "shots/e2e-save.png" });
process.exit(0);
