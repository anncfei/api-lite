import { chromium } from "playwright-core";
const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
const inputs = await page.locator("input").evaluateAll(els => els.map(e => ({ type: e.type, placeholder: e.placeholder, value: e.value, cls: e.className })));
console.log(JSON.stringify(inputs, null, 2));
const buttons = await page.locator("button").evaluateAll(els => els.map(e => (e.innerText || e.getAttribute("aria-label") || "").trim()).filter(Boolean));
console.log(JSON.stringify(buttons, null, 2));
process.exit(0);
