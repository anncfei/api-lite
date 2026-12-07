import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP("http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];

await page.locator("input").nth(2).fill("http://127.0.0.1:5901/echo?x=1");
await page.getByRole("button", { name: "发送" }).click();

await page.waitForFunction(
  () => !document.body.innerText.includes("发送请求后，响应会显示在这里"),
  undefined,
  { timeout: 20000 },
);

const body = await page.locator("body").innerText();
console.log(body.slice(0, 3000));
await page.screenshot({ path: "shots/e2e-http.png" });

const failed = await page.locator("text=请求失败").count();
if (failed) {
  console.error("REQUEST FAILED");
  process.exit(2);
}
console.log("HTTP_E2E_OK");
process.exit(0);
