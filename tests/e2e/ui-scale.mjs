import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP(process.env.APILITE_CDP_URL ?? "http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
await page.keyboard.press("Escape");
await page.waitForTimeout(400);

await page.getByRole("button", { name: "设置", exact: true }).last().click();
await page.waitForTimeout(400);
await page.locator('[aria-label="界面字体大小"]').click();
await page.getByRole("option", { name: "特大", exact: true }).click();
await page.waitForTimeout(500);
await page.screenshot({ path: "shots/ui-settings-xlarge.png" });
await page.keyboard.press("Escape");
await page.waitForTimeout(400);
console.log("body", await page.evaluate(() => getComputedStyle(document.body).fontSize));
await page.screenshot({ path: "shots/ui-main-xlarge.png" });

// light theme check
await page.getByRole("button", { name: "设置", exact: true }).last().click();
await page.waitForTimeout(300);
await page.locator('[aria-label="主题"]').click();
await page.getByRole("option", { name: "浅色", exact: true }).click();
await page.waitForTimeout(400);
await page.keyboard.press("Escape");
await page.waitForTimeout(400);
await page.screenshot({ path: "shots/ui-main-light-xlarge.png" });

// restore defaults
await page.getByRole("button", { name: "设置", exact: true }).last().click();
await page.waitForTimeout(300);
await page.locator('[aria-label="界面字体大小"]').click();
await page.getByRole("option", { name: "大", exact: true }).click();
await page.waitForTimeout(300);
await page.locator('[aria-label="主题"]').click();
await page.getByRole("option", { name: "深色", exact: true }).click();
await page.waitForTimeout(300);
await page.keyboard.press("Escape");
console.log("SCALE_SHOTS_OK");
await browser.close();
