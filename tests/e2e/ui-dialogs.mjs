import { chromium } from "playwright-core";

const browser = await chromium.connectOverCDP(process.env.APILITE_CDP_URL ?? "http://127.0.0.1:9222");
const page = browser.contexts()[0].pages()[0];
await page.keyboard.press("Escape");
await page.waitForTimeout(300);

// Settings dialog
await page.getByRole("button", { name: "设置", exact: true }).last().click();
await page.waitForTimeout(400);
await page.screenshot({ path: "shots/ui-settings.png" });
const settingsSelect = page.locator('[aria-label="主题"]');
await settingsSelect.click();
await page.waitForTimeout(300);
await page.screenshot({ path: "shots/ui-settings-select.png" });
await page.keyboard.press("Escape");
await page.waitForTimeout(250);
await page.keyboard.press("Escape");
await page.waitForTimeout(350);

// Auth tab
await page.getByRole("button", { name: "Auth", exact: true }).click();
await page.waitForTimeout(300);
await page.locator('[aria-label="认证类型"]').click();
await page.waitForTimeout(300);
await page.screenshot({ path: "shots/ui-auth-select.png" });
await page.keyboard.press("Escape");
await page.waitForTimeout(250);

// Body form-data
await page.getByRole("button", { name: /^Body/ }).first().click();
await page.waitForTimeout(250);
const formData = page.getByRole("button", { name: "form-data", exact: true });
if (await formData.count()) {
  await formData.click();
  await page.waitForTimeout(300);
  await page.getByRole("button", { name: /添加表单字段/ }).click();
  await page.waitForTimeout(300);
  await page.locator('[aria-label="表单字段类型"]').click();
  await page.waitForTimeout(300);
  await page.screenshot({ path: "shots/ui-formdata-select.png" });
}
console.log("DIALOG_SHOTS_OK");
await browser.close();


