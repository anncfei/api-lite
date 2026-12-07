import { chromium } from "playwright-core";

const CDP = "http://127.0.0.1:9222";

async function connect() {
  const browser = await chromium.connectOverCDP(CDP);
  const context = browser.contexts()[0];
  const page = context.pages()[0] ?? (await context.newPage());
  await page.waitForLoadState("domcontentloaded");
  return { browser, page };
}

const { browser, page } = await connect();
console.log("title:", await page.title());
console.log("before:", (await page.locator("body").innerText()).slice(-120));

await page.getByTitle("设置").click();
await page.waitForTimeout(300);
await page.getByRole("button", { name: "更新", exact: true }).first().click();
await page.waitForTimeout(400);
const text = await page.locator("body").innerText();
console.log("update panel:", text.slice(-700));
await page.screenshot({ path: "shots/update-panel.png" });

const install = page.getByRole("button", { name: "下载并安装" });
if (!(await install.count())) {
  await page.getByRole("button", { name: "检查更新" }).click();
  await page.waitForTimeout(2000);
}
await page.getByRole("button", { name: "下载并安装" }).click();
console.log("install clicked");
await page.waitForTimeout(5000);
console.log("after 5s:", (await page.locator("body").innerText()).slice(-500));
await page.screenshot({ path: "shots/update-progress.png" });

try {
  await browser.close();
} catch {}
console.log("done");
