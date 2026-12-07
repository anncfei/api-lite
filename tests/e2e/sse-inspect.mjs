import { chromium } from "playwright-core";
const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
await page.getByRole("button", { name: "Body" }).last().click();
await page.waitForTimeout(300);
const text = await page.locator("body").innerText();
console.log(text.slice(text.indexOf("200"), text.indexOf("本地模式")));
await page.screenshot({ path: "shots/e2e-sse-body.png" });
process.exit(0);
