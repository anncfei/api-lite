import { chromium } from "playwright-core";
const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
await page.getByRole("button", { name: "导入", exact: true }).last().click();
await page.waitForTimeout(1500);
console.log((await page.locator("body").innerText()).slice(-1600));
await page.screenshot({path:"shots/e2e-import.png"});
process.exit(0);
