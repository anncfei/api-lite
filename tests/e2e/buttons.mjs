import { chromium } from "playwright-core";
const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
const buttons = await page.locator("button").evaluateAll(els => els.map(e => ({text:(e.innerText||"").trim(), title:e.title, aria:e.getAttribute("aria-label"), cls:e.className})).filter(x=>x.title||x.aria));
console.log(JSON.stringify(buttons, null, 2));
process.exit(0);
