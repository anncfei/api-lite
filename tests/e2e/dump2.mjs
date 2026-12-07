import { chromium } from "playwright-core";
const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
console.log((await page.locator("body").innerText()).slice(-2500));
process.exit(0);
