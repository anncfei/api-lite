import { chromium } from "playwright-core";
const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
const info = await page.getByText("无环境", { exact: true }).evaluateAll(els => els.map(e => ({ tag: e.tagName, cls: e.className, html: e.outerHTML.slice(0,500), parent: e.parentElement?.outerHTML.slice(0,500) })));
console.log(JSON.stringify(info, null, 2));
const selects = await page.locator("select").evaluateAll(els => els.map(e => ({ value: e.value, html: e.outerHTML.slice(0,600) })));
console.log(JSON.stringify(selects, null, 2));
process.exit(0);
