import http from "node:http";
import net from "node:net";
import { WebSocketServer } from "ws";
import { chromium } from "playwright-core";

const CDP_URL = process.env.APILITE_CDP_URL ?? "http://127.0.0.1:9222";
const token = `smoke-${Date.now()}`;

const httpServer = http.createServer((req, res) => {
  if (req.url?.startsWith("/sse")) {
    res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache" });
    let count = 0;
    const timer = setInterval(() => {
      count += 1;
      res.write(`event: tick\ndata: {"n":${count},"token":"${token}"}\n\n`);
      if (count >= 5) {
        clearInterval(timer);
        res.end();
      }
    }, 80);
    req.on("close", () => clearInterval(timer));
    return;
  }
  if (req.url?.startsWith("/slow")) {
    res.writeHead(200, { "content-type": "text/plain" });
    res.write("slow-start");
    const timer = setInterval(() => res.write("."), 500);
    req.on("close", () => clearInterval(timer));
    return;
  }
  if (req.url?.startsWith("/headers-slow")) {
    const timer = setTimeout(() => {
      res.writeHead(200, { "content-type": "text/plain" });
      res.end("late");
    }, 10000);
    req.on("close", () => clearTimeout(timer));
    return;
  }
  res.writeHead(200, { "content-type": "application/json", "x-apilite-smoke": token });
  res.end(JSON.stringify({ smoke: token, method: req.method, url: req.url }));
});
await new Promise((resolve) => httpServer.listen(0, "127.0.0.1", resolve));
const httpPort = httpServer.address().port;

const wss = new WebSocketServer({ port: 0, host: "127.0.0.1" });
await new Promise((resolve) => wss.once("listening", resolve));
const wsPort = wss.address().port;
const stallServer = net.createServer((socket) => {
  socket.on("data", () => {});
});
await new Promise((resolve) => stallServer.listen(0, "127.0.0.1", resolve));
const stallPort = stallServer.address().port;
wss.on("connection", (socket) => {
  socket.send(JSON.stringify({ type: "welcome", token }));
  socket.on("message", (data) => {
    const text = data.toString();
    if (text === "flood") {
      for (let index = 0; index < 1005; index += 1) socket.send("x");
      return;
    }
    socket.send(JSON.stringify({ echo: text }));
  });
});

let browser;
let failed = false;
try {
  browser = await chromium.connectOverCDP(CDP_URL);
  const context = browser.contexts()[0];
  if (!context) throw new Error("No CDP context; is the app running with --remote-debugging-port=9222?");
  const page = context.pages()[0] ?? (await context.newPage());
  await page.waitForLoadState("domcontentloaded");
  await page.reload();
  await page.waitForTimeout(800);

  const title = await page.title();
  if (!title.includes("ApiLite")) throw new Error(`Unexpected title: ${title}`);
  await page.waitForTimeout(1200);
  const legacyButton = page.getByRole("button", { name: /清空历史（推荐）/ });
  if (await legacyButton.isVisible().catch(() => false)) {
    await legacyButton.click();
    const legacyConfirm = page.getByRole("dialog", { name: "清空全部旧版历史？" });
    await legacyConfirm.getByRole("button", { name: "清空", exact: true }).click();
    await legacyButton.waitFor({ state: "hidden", timeout: 10000 });
  }

  const newRequest = async (url) => {
    await page.keyboard.press("Control+t");
    await page.waitForTimeout(200);
    await page.locator('input[placeholder*="api.example.com"]').fill(url);
  };

  await newRequest(`http://127.0.0.1:${httpPort}/smoke?e2e=1`);
  await page.getByRole("button", { name: "发送", exact: true }).click();
  await page.waitForFunction((needle) => document.body.innerText.includes(needle), token, { timeout: 15000 });
  console.log("HTTP smoke: ok");

  await newRequest(`http://127.0.0.1:${httpPort}/set-var`);
  await page.getByRole("button", { name: "Scripts", exact: true }).click();
  await page.getByLabel("启用脚本").check();
  await page.locator(".cm-content:visible").last().click();
  await page.keyboard.type(`pm.environment.set("e2eVar", "${token}");`, { delay: 1 });
  await page.waitForTimeout(300);
  await page.getByRole("button", { name: "发送", exact: true }).click();
  await page.waitForTimeout(2000);
  await page.waitForFunction(
    async (needle) => {
      const environments = await window.__TAURI_INTERNALS__.invoke("environments_list");
      return environments.some((environment) =>
        (environment.variables ?? []).some((variable) => variable.key === "e2eVar" && variable.value === needle),
      );
    },
    token,
    { timeout: 15000 },
  );
  await page.locator('button[title="管理环境"]').click();
  const envModal = page.getByRole("dialog", { name: "环境变量" });
  await envModal.waitFor({ state: "visible", timeout: 10000 });
  await page.waitForFunction(
    (needle) => {
      const modal = document.querySelector('[role="dialog"]');
      if (!modal) return false;
      const names = [...modal.querySelectorAll('input[placeholder="name"]')].map((input) => input.value);
      const values = [...modal.querySelectorAll('input[placeholder="value"]')].map((input) => input.value);
      return names.includes("e2eVar") && values.includes(needle);
    },
    token,
  );
  await envModal.getByRole("button", { name: "添加变量" }).click();
  const savedKey = `e2eSaved-${Date.now()}`;
  await envModal.locator('input[placeholder="name"]').last().fill(savedKey);
  await envModal.locator('input[placeholder="value"]').last().fill(`saved-${token}`);
  await envModal.getByRole("button", { name: "保存", exact: true }).click();
  await page.waitForFunction(
    async () => {
      if (document.body.innerText.includes("远端已更新，以下配置与本地草稿冲突")) return false;
      const environments = await window.__TAURI_INTERNALS__.invoke("environments_list");
      return environments.some((environment) =>
        (environment.variables ?? []).some((variable) => variable.key.startsWith("e2eSaved-")),
      );
    },
    undefined,
    { timeout: 15000 },
  );
  if (await page.getByText("远端已更新，以下配置与本地草稿冲突").isVisible().catch(() => false)) {
    throw new Error("Environment save surfaced a spurious conflict after script variable sync");
  }
  await page.keyboard.press("Escape");
  console.log("Variable persistence and draft conflict smoke: ok");

  await page.locator('button[title="管理环境"]').click();
  const modal = page.getByRole("dialog", { name: "环境变量" });
  await modal.getByRole("button", { name: "添加变量" }).click();
  await modal.locator('input[placeholder="name"]').last().fill("baseUrl");
  await modal.getByText("变量名重复：baseUrl").waitFor({ state: "visible", timeout: 10000 });
  await modal.locator("[data-modal-close]").click();
  await modal.waitFor({ state: "hidden", timeout: 10000 });
  await page.locator('button[title="管理环境"]').click();
  const backdropModal = page.getByRole("dialog", { name: "环境变量" });
  await backdropModal.waitFor({ state: "visible", timeout: 10000 });
  await page.locator("[data-modal-backdrop]").last().click({ position: { x: 4, y: 4 } });
  await backdropModal.waitFor({ state: "hidden", timeout: 10000 });
  console.log("Variable validation and dialog close smoke: ok");

  const redactSecret = `redact-${token}`;
  await newRequest(`http://127.0.0.1:${httpPort}/redact?api_key=${redactSecret}`);
  await page.getByRole("button", { name: "发送", exact: true }).click();
  await page.waitForFunction((needle) => document.body.innerText.includes(needle), token, { timeout: 15000 });
  const historyUrl = await page.evaluate(async () => {
    const rows = await window.__TAURI_INTERNALS__.invoke("history_list", {
      limit: 10,
      offset: 0,
      query: null,
    });
    const row = rows.find((item) => String(item.request?.url ?? item.url ?? "").includes("/redact"));
    return row?.request?.url ?? row?.url ?? "";
  });
  if (historyUrl.includes(redactSecret) || !historyUrl.includes("REDACTED")) {
    throw new Error(`History URL was not redacted: ${historyUrl}`);
  }
  console.log("History redaction smoke: ok");

  await page.locator('button[title="设置"]').click();
  const settingsModal = page.getByRole("dialog", { name: "设置" });
  await settingsModal.getByRole("button", { name: "数据", exact: true }).click();
  await settingsModal.locator('select:has(option[value="metadata"])').selectOption("metadata");
  await page.waitForFunction(async () => {
    const settings = await window.__TAURI_INTERNALS__.invoke("settings_get");
    return settings.historyDetailLevel === "metadata";
  });
  await page.waitForTimeout(200);
  await page.keyboard.press("Escape");
  const metaSecret = `meta-${token}`;
  await newRequest(`http://127.0.0.1:${httpPort}/metadata?api_key=${metaSecret}#frag-${token}`);
  await page.getByRole("button", { name: "发送", exact: true }).click();
  await page.waitForFunction((needle) => document.body.innerText.includes(needle), token, { timeout: 15000 });
  const metadataRow = await page.evaluate(async () => {
    const rows = await window.__TAURI_INTERNALS__.invoke("history_list", {
      limit: 5,
      offset: 0,
      query: null,
    });
    return rows.find((item) => item.detailLevel === "metadata") ?? null;
  });
  if (!metadataRow) throw new Error("Metadata history row was not found");
  const metadataJson = JSON.stringify(metadataRow);
  if (
    "url" in metadataRow ||
    "name" in metadataRow ||
    "response" in metadataRow ||
    "tests" in metadataRow ||
    metadataRow.request?.url !== undefined ||
    metadataRow.request?.name !== undefined ||
    metadataJson.includes(metaSecret) ||
    metadataJson.includes("/metadata") ||
    metadataJson.includes("frag-")
  ) {
    throw new Error(`Metadata history leaked free-form fields: ${metadataJson}`);
  }
  console.log("Metadata privacy smoke: ok");

  await page.locator('button[title="设置"]').click();
  const settingsAgain = page.getByRole("dialog", { name: "设置" });
  await settingsAgain.getByRole("button", { name: "数据", exact: true }).click();
  await settingsAgain.locator('select:has(option[value="metadata"])').selectOption("redacted");
  await page.waitForTimeout(350);
  await settingsAgain.getByRole("button", { name: "立即备份", exact: true }).click();
  await page.waitForFunction(() => document.body.innerText.includes("备份完成"), undefined, { timeout: 15000 });
  await page.keyboard.press("Control+k");
  await page.waitForTimeout(120);
  if (await page.getByRole("dialog", { name: "命令面板" }).count()) {
    throw new Error("Global Ctrl+K opened the command palette behind a dialog");
  }
  const tabsBeforeBlockedShortcut = await page.locator('button[title="关闭标签"]').count();
  await page.keyboard.press("Control+t");
  await page.waitForTimeout(120);
  const tabsAfterBlockedShortcut = await page.locator('button[title="关闭标签"]').count();
  if (tabsAfterBlockedShortcut !== tabsBeforeBlockedShortcut) {
    throw new Error("Global Ctrl+T changed tabs behind a dialog");
  }
  if (!(await settingsAgain.isVisible())) throw new Error("Dialog shortcut guard closed the dialog");
  console.log("Dialog shortcut guard smoke: ok");
  // 重要备份二次确认不可被双击穿透：第一次确认后 300ms 内点击同一位置不能删除。
  const sensitiveBackup = await page.evaluate(async () => {
    const created = await window.__TAURI_INTERNALS__.invoke("backup_create_sensitive");
    return created?.name ?? null;
  });
  if (!sensitiveBackup) throw new Error("Sensitive backup creation did not return a name");
  await settingsAgain.getByRole("button", { name: "刷新", exact: true }).click();
  const backupRow = settingsAgain
    .locator("div")
    .filter({ has: page.getByText(sensitiveBackup, { exact: false }) })
    .filter({ has: page.getByTitle("永久删除") })
    .last();
  await backupRow.getByTitle("永久删除").click();
  const firstConfirm = page.getByRole("dialog", { name: "删除备份？" });
  await firstConfirm.waitFor({ state: "visible", timeout: 10000 });
  const firstAction = firstConfirm.getByRole("button", { name: "删除", exact: true });
  const actionBox = await firstAction.boundingBox();
  if (!actionBox) throw new Error("Delete confirmation button has no bounding box");
  await page.mouse.click(actionBox.x + actionBox.width / 2, actionBox.y + actionBox.height / 2);
  const secondConfirm = page.getByRole("dialog", { name: "再次确认删除重要备份？" });
  await secondConfirm.waitFor({ state: "visible", timeout: 5000 });
  const secondAction = secondConfirm.getByRole("button", { name: "永久删除", exact: true });
  const secondActionBox = await secondAction.boundingBox();
  if (!secondActionBox) throw new Error("Second delete confirmation button has no bounding box");
  await page.mouse.click(
    secondActionBox.x + secondActionBox.width / 2,
    secondActionBox.y + secondActionBox.height / 2,
  );
  await page.waitForTimeout(120);
  if (!(await secondConfirm.isVisible())) throw new Error("Double click bypassed the second backup confirmation");
  const stillExists = await page.evaluate(async (name) => {
    const list = await window.__TAURI_INTERNALS__.invoke("backup_list");
    return list.some((backup) => backup.name === name);
  }, sensitiveBackup);
  if (!stillExists) throw new Error("Double click deleted the backup before confirmation settled");
  await secondConfirm.getByRole("button", { name: "取消", exact: true }).click();
  await secondConfirm.waitFor({ state: "hidden", timeout: 10000 });
  // 嵌套确认弹窗：Escape 只关闭最上层，设置弹窗仍保留。
  await backupRow.getByTitle("永久删除").click();
  const nestedConfirm = page.getByRole("dialog", { name: "删除备份？" });
  await nestedConfirm.waitFor({ state: "visible", timeout: 10000 });
  const dialogZIndexes = await page.evaluate(() =>
    Array.from(document.querySelectorAll("[data-modal-backdrop]")).map((element) =>
      Number(element.style.zIndex),
    ),
  );
  if (dialogZIndexes.length < 2 || dialogZIndexes[dialogZIndexes.length - 1] <= dialogZIndexes[0]) {
    throw new Error(`Nested dialog z-index is not stacked dynamically: ${dialogZIndexes.join(",")}`);
  }
  await page.keyboard.press("Escape");
  await nestedConfirm.waitFor({ state: "hidden", timeout: 10000 });
  if (!(await settingsAgain.isVisible())) throw new Error("Escaping a confirm dialog closed the settings dialog behind it");
  const nestedFocusRestored = await page.evaluate(
    () => document.activeElement?.getAttribute("title") === "永久删除",
  );
  if (!nestedFocusRestored) throw new Error("Closing the nested dialog did not restore focus to its trigger");
  await page.keyboard.press("Escape");
  await settingsAgain.waitFor({ state: "hidden", timeout: 10000 });
  const settingsFocusRestored = await page.evaluate(() => document.activeElement?.getAttribute("title") === "设置");
  if (!settingsFocusRestored) throw new Error("Closing the settings dialog did not restore focus to its trigger");
  console.log("Dialog stack, double-click guard, and focus smoke: ok");
  console.log("Backup creation smoke: ok");

  // 命令面板通过键盘选择时，替换弹窗必须真正打开目标并把初始焦点放进目标弹窗。
  const paletteCommands = [
    { label: "打开设置", dialog: "设置" },
    { label: "管理环境变量", dialog: "环境变量" },
    { label: "导入 cURL / HAR / Postman", dialog: "导入" },
  ];
  for (const { label, dialog } of paletteCommands) {
    await page.keyboard.press("Control+k");
    const palette = page.getByRole("dialog", { name: "命令面板" });
    await palette.waitFor({ state: "visible", timeout: 5000 });
    await palette.getByRole("option", { name: label, exact: true }).click();
    const targetDialog = page.getByRole("dialog", { name: dialog, exact: true });
    await targetDialog.waitFor({ state: "visible", timeout: 3000 });
    await palette.waitFor({ state: "hidden", timeout: 3000 });
    const focusInside = await targetDialog.evaluate((element) => element.contains(document.activeElement));
    if (!focusInside) throw new Error(`Command palette entry "${label}" did not focus the "${dialog}" dialog`);
    await page.keyboard.press("Escape");
    await targetDialog.waitFor({ state: "hidden", timeout: 5000 });
  }
  console.log("Command palette commands smoke: ok");

  await newRequest(`http://127.0.0.1:${httpPort}/sse`);
  await page.getByRole("button", { name: "发送", exact: true }).click();
  await page.waitForFunction((needle) => document.body.innerText.includes(needle), `"n":5`, { timeout: 15000 });
  console.log("SSE smoke: ok");

  await newRequest(`http://127.0.0.1:${httpPort}/slow`);
  await page.getByRole("button", { name: "发送", exact: true }).click();
  const cancel = page.getByRole("button", { name: "取消", exact: true });
  await cancel.waitFor({ state: "visible", timeout: 10000 });
  await cancel.click();
  await page.waitForFunction(() => /请求已取消|已取消/.test(document.body.innerText), undefined, { timeout: 15000 });
  console.log("Cancel smoke: ok");

  await newRequest(`http://127.0.0.1:${httpPort}/headers-slow`);
  const startedAt = Date.now();
  await page.getByRole("button", { name: "发送", exact: true }).click();
  const headerCancel = page.getByRole("button", { name: "取消", exact: true });
  await headerCancel.waitFor({ state: "visible", timeout: 10000 });
  await headerCancel.click();
  await page.waitForFunction(() => /请求已取消|已取消/.test(document.body.innerText), undefined, { timeout: 15000 });
  if (Date.now() - startedAt > 5000) throw new Error("Cancelling headers took too long");
  console.log("Header cancel smoke: ok");

  await page.locator('button[title="WebSocket 调试"]').click();
  await page.locator('input[placeholder="wss://example.com/socket"]').fill(`ws://127.0.0.1:${wsPort}/ws`);
  await page.getByRole("button", { name: "连接", exact: true }).click();
  await page.waitForFunction(() => document.body.innerText.includes("已连接"), undefined, { timeout: 15000 });
  await page.locator('textarea[placeholder*="消息内容"]').fill("hello-smoke");
  await page.getByRole("button", { name: "发送", exact: true }).last().click();
  await page.waitForFunction(() => document.body.innerText.includes("hello-smoke"), undefined, { timeout: 15000 });
  console.log("WebSocket smoke: ok");

  await page.locator('textarea[placeholder*="消息内容"]').fill("flood");
  await page.getByRole("button", { name: "发送", exact: true }).last().click();
  await page.waitForFunction(() => document.body.innerText.includes("入站预算超限"), undefined, { timeout: 15000 });
  console.log("WebSocket budget smoke: ok");

  await page.locator('input[placeholder="wss://example.com/socket"]').fill(`ws://127.0.0.1:${stallPort}/ws`);
  await page.getByRole("button", { name: "连接", exact: true }).click();
  await page.waitForFunction(() => document.body.innerText.includes("连接中"), undefined, { timeout: 5000 });
  await page.getByRole("button", { name: "断开", exact: true }).click();
  await page.waitForFunction(() => document.body.innerText.includes("未连接"), undefined, { timeout: 10000 });
  await page.keyboard.press("Escape");
  await page.getByRole("dialog", { name: "WebSocket 调试" }).waitFor({ state: "hidden", timeout: 10000 });
  console.log("WebSocket handshake cancel smoke: ok");

  // 历史清空必须先确认；取消、X、Escape 都不能提前清空。
  await page.getByRole("button", { name: "历史", exact: true }).click();
  await page.locator('button:has-text("清空")').filter({ hasText: /^清空$/ }).first().click();
  const clearConfirm = page.getByRole("dialog", { name: "清空历史记录？" });
  await clearConfirm.waitFor({ state: "visible", timeout: 10000 });
  const countBefore = await page.evaluate(async () =>
    (await window.__TAURI_INTERNALS__.invoke("history_list", { limit: 100, offset: 0, query: null })).length,
  );
  await page.waitForTimeout(300);
  const countWhileOpen = await page.evaluate(async () =>
    (await window.__TAURI_INTERNALS__.invoke("history_list", { limit: 100, offset: 0, query: null })).length,
  );
  if (countBefore === 0 || countWhileOpen !== countBefore) {
    throw new Error(`History cleared before confirmation: before=${countBefore} whileOpen=${countWhileOpen}`);
  }
  await clearConfirm.getByRole("button", { name: "取消", exact: true }).click();
  await clearConfirm.waitFor({ state: "hidden", timeout: 10000 });
  const countAfterCancel = await page.evaluate(async () =>
    (await window.__TAURI_INTERNALS__.invoke("history_list", { limit: 100, offset: 0, query: null })).length,
  );
  if (countAfterCancel !== countBefore) throw new Error(`Cancelling history clear still changed history: ${countBefore} -> ${countAfterCancel}`);
  await page.locator('button:has-text("清空")').filter({ hasText: /^清空$/ }).first().click();
  const clearConfirmAgain = page.getByRole("dialog", { name: "清空历史记录？" });
  await clearConfirmAgain.getByRole("button", { name: "清空", exact: true }).click();
  await page.waitForFunction(
    async () => (await window.__TAURI_INTERNALS__.invoke("history_list", { limit: 100, offset: 0, query: null })).length === 0,
    undefined,
    { timeout: 15000 },
  );
  console.log("History clear confirmation smoke: ok");

  await page.screenshot({ path: "shots/e2e-smoke.png", fullPage: false });
  console.log("E2E_OK");
} catch (error) {
  failed = true;
  console.error("E2E_FAILED", error);
} finally {
  await browser?.close();
  for (const client of wss.clients) client.terminate();
  await new Promise((resolve) => wss.close(resolve));
  await new Promise((resolve) => stallServer.close(resolve));
  await new Promise((resolve) => httpServer.close(resolve));
  process.exit(failed ? 1 : 0);
}
