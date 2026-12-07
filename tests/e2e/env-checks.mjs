import { chromium } from "playwright-core";
const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
const checks = await page.locator('input[type="checkbox"]').evaluateAll(els=>els.map((e,i)=>({i,checked:e.checked,parent:e.parentElement?.parentElement?.innerText?.slice(0,80)})));
console.log(checks);
process.exit(0);
