import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";

const CDP_URL = process.env.APILITE_CDP_URL ?? "http://127.0.0.1:9222";
const token = `runner-e2e-${Date.now()}`;
const reportSentinel = `REPORT_SENTINEL_${token}`;
const reportRoot = fs.mkdtempSync(path.join(os.tmpdir(), "apilite-runner-e2e-"));
const goodJson = path.join(reportRoot, "success.json");
const goodJunit = path.join(reportRoot, "success.xml");
const goodHtml = path.join(reportRoot, "success.html");
const existingJson = path.join(reportRoot, "existing.json");
const missingJunit = path.join(reportRoot, "missing-dir", "failure.xml");

const httpServer = http.createServer((req, res) => {
  if (req.url?.startsWith("/runner-slow")) {
    res.writeHead(200, { "content-type": "text/plain", "cache-control": "no-cache" });
    res.write("slow-");
    const timer = setInterval(() => {
      if (!res.writableEnded) res.write(".");
    }, 120);
    req.on("close", () => clearInterval(timer));
    return;
  }
  res.writeHead(200, { "content-type": "application/json" });
  res.end(JSON.stringify({ ok: true, path: req.url, sentinel: reportSentinel }));
});
await new Promise((resolve) => httpServer.listen(0, "127.0.0.1", resolve));
const port = httpServer.address().port;

let browser;
let page;
let fixtureCollectionId = null;
const fixtureRequestIds = [];
let failed = false;

async function invoke(command, args = {}) {
  return page.evaluate(
    ({ command, args }) => window.__TAURI_INTERNALS__.invoke(command, args),
    { command, args },
  );
}

async function waitForRun(runId, timeoutMs = 20000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const snapshot = await invoke("runner_poll", { runId });
    if (snapshot.phase === "completed") return snapshot;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`Runner run did not complete: ${runId}`);
}

async function openRunnerDialog() {
  await page.keyboard.press("Control+k");
  const palette = page.getByRole("dialog", { name: "命令面板" });
  await palette.waitFor({ state: "visible", timeout: 5000 });
  await palette.getByRole("option", { name: "打开 Runner（批量运行）", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Runner 批量运行" });
  await dialog.waitFor({ state: "visible", timeout: 5000 });
  return dialog;
}

async function waitForHistory(dialog, predicate, timeout = 20000) {
  const deadline = Date.now() + timeout;
  let history = [];
  while (Date.now() < deadline) {
    history = await invoke("runner_history");
    if (predicate(history)) return history;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`Runner history did not reach expected state: ${JSON.stringify(history)}`);
}

function makeRequest(name, requestToken, tests) {
  return {
    id: `runner-e2e-${requestToken}`,
    collectionId: fixtureCollectionId,
    name,
    method: "GET",
    url: `http://127.0.0.1:${port}/runner-${requestToken}`,
    params: [],
    headers: [{ key: "X-Report-Sentinel", value: reportSentinel, enabled: true }],
    body: { mode: "none", content: "", contentType: "", language: "text", fields: [], form: [], path: "", query: "", variables: "" },
    auth: { type: "none" },
    scripts: { preRequest: "", tests, enabled: true },
    settings: { timeoutMs: 30000, connectTimeoutMs: 10000, followRedirects: true, maxRedirects: 5, verifyTls: true, http2: true },
  };
}

try {
  browser = await chromium.connectOverCDP(CDP_URL);
  const context = browser.contexts()[0];
  if (!context) throw new Error("No CDP context; is the installed app running with --remote-debugging-port=9222?");
  page = context.pages()[0] ?? (await context.newPage());
  await page.waitForLoadState("domcontentloaded");
  await page.waitForFunction(() => Boolean(window.__TAURI_INTERNALS__));
  await page.waitForTimeout(500);

  const collection = await invoke("collection_save", {
    data: {
      name: `Runner Acceptance ${token}`,
      description: "temporary installed-app Runner acceptance fixture",
      variables: [],
      auth: { type: "none" },
      folders: [],
    },
  });
  fixtureCollectionId = collection.id;
  const passName = `runner-pass-${token}`;
  const failName = `runner-fail-${token}`;
  const slowName = `runner-slow-${token}`;
  const requests = [
    makeRequest(passName, "pass", 'pm.test("status is 200", function(){ pm.expect(pm.response.code).to.equal(200); });'),
    makeRequest(failName, "fail", 'pm.test("forced failure", function(){ pm.expect(pm.response.code).to.equal(599); });'),
    makeRequest(slowName, "slow", ""),
  ];
  for (const request of requests) {
    const saved = await invoke("request_save", { data: request });
    fixtureRequestIds.push(saved.id);
  }

  await page.reload();
  await page.waitForLoadState("domcontentloaded");
  await page.waitForFunction(() => Boolean(window.__TAURI_INTERNALS__));
  await page.waitForTimeout(900);

  let dialog = await openRunnerDialog();
  await dialog.getByLabel("选择集合").selectOption(fixtureCollectionId);
  await dialog.getByLabel("选择环境").selectOption("");
  await dialog.getByLabel("迭代次数").fill("2");
  await dialog.getByLabel(`选择请求 ${passName}`, { exact: true }).check();
  await dialog.getByLabel(`选择请求 ${failName}`, { exact: true }).uncheck();
  await dialog.getByLabel(`选择请求 ${slowName}`, { exact: true }).uncheck();
  await dialog.getByRole("button", { name: "开始运行", exact: true }).click();
  const historyAfterPass = await waitForHistory(
    dialog,
    (history) => history.length >= 1 && history[0].status === "passed" && history[0].exitCode === 0,
  );
  if (historyAfterPass[0].summary?.passed !== 2 || historyAfterPass[0].summary?.total !== 2) {
    throw new Error(`Unexpected passed-run summary: ${JSON.stringify(historyAfterPass[0])}`);
  }
  await dialog.getByRole("heading", { name: "终态结果", exact: true }).waitFor({ state: "visible", timeout: 5000 });
  await dialog.getByText("本次未请求报告文件；结果已通过无写盘提交边界。", { exact: true }).waitFor({ state: "visible", timeout: 5000 });
  await dialog.getByText("全部用例通过", { exact: true }).waitFor({ state: "visible", timeout: 5000 });
  const firstRunId = historyAfterPass[0].runId;
  console.log("Installed Runner UI pass run: ok");

  await dialog.getByLabel(`选择请求 ${passName}`, { exact: true }).uncheck();
  await dialog.getByLabel(`选择请求 ${failName}`, { exact: true }).check();
  await dialog.getByRole("button", { name: "重新运行", exact: true }).click();
  const historyAfterFail = await waitForHistory(
    dialog,
    (history) => history.length >= 2 && history[0].status === "failed" && history[0].exitCode === 1,
  );
  if (historyAfterFail[0].runId === firstRunId) throw new Error("Re-run reused the previous runId");
  await dialog.getByText("未通过/未完成用例（2）", { exact: true }).waitFor({ state: "visible", timeout: 5000 });
  await dialog.getByText("退出码 1", { exact: true }).first().waitFor({ state: "visible", timeout: 5000 });
  console.log("Installed Runner UI assertion failure: ok");

  await dialog.getByLabel(`选择请求 ${failName}`, { exact: true }).uncheck();
  await dialog.getByLabel(`选择请求 ${slowName}`, { exact: true }).check();
  await dialog.getByRole("button", { name: "重新运行", exact: true }).click();
  const cancelButton = dialog.getByRole("button", { name: "取消运行", exact: true });
  await cancelButton.waitFor({ state: "visible", timeout: 5000 });
  await cancelButton.click();
  const historyAfterCancel = await waitForHistory(
    dialog,
    (history) => history.length >= 3 && history[0].status === "cancelled" && history[0].exitCode === 3,
  );
  await dialog.getByRole("heading", { name: "终态结果", exact: true }).waitFor({ state: "visible", timeout: 5000 });
  await dialog.getByText("终止原因：cancelled").waitFor({ state: "visible", timeout: 5000 });
  await dialog.getByRole("heading", { name: "最近运行", exact: true }).waitFor({ state: "visible", timeout: 5000 });
  const dialogText = await dialog.innerText();
  if (!dialogText.includes(firstRunId) || !dialogText.includes("退出码 3")) {
    throw new Error("RunnerDialog did not render the recent in-memory history");
  }
  console.log("Installed Runner UI cancellation and recent history: ok");
  await dialog.getByRole("button", { name: "关闭", exact: true }).last().click();
  await dialog.waitFor({ state: "hidden", timeout: 5000 });

  const workspace = {
    globals: [],
    environments: [],
    collections: [
      {
        id: fixtureCollectionId,
        name: `Runner Acceptance ${token}`,
        variables: [],
        requests: [
          {
            id: requests[0].id,
            name: passName,
            method: "GET",
            url: requests[0].url,
            headers: [{ key: "X-Report-Sentinel", value: reportSentinel }],
            auth: { type: "none" },
            body: { mode: "none" },
            cookies: [],
            scripts: { enabled: true, preRequest: "", tests: requests[0].scripts.tests },
          },
        ],
      },
    ],
  };
  const plan = {
    collectionId: fixtureCollectionId,
    environmentId: null,
    selection: { mode: "ids", requestIds: [requests[0].id] },
    iterations: 1,
    failurePolicy: "continue",
    maxAttempts: 1,
    delayMs: 0,
    concurrency: 1,
    runTimeoutMs: 60000,
    capture: "none",
    previewBytes: 2048,
    persistScriptWrites: false,
    runtimeVariables: {},
  };

  const startedReport = await invoke("runner_start", {
    plan,
    workspace,
    reports: { jsonPath: goodJson, junitPath: goodJunit, htmlPath: goodHtml },
  });
  const reportSnapshot = await waitForRun(startedReport.runId);
  const reportResult = reportSnapshot.result;
  if (
    !reportResult ||
    reportResult.status !== "passed" ||
    reportResult.exitCode !== 0 ||
    reportResult.reportCommitted !== true ||
    reportResult.summary?.passed !== 1
  ) {
    throw new Error(`Unexpected real report success result: ${JSON.stringify(reportSnapshot)}`);
  }
  const parsedReport = JSON.parse(fs.readFileSync(goodJson, "utf8"));
  const junitText = fs.readFileSync(goodJunit, "utf8");
  const htmlText = fs.readFileSync(goodHtml, "utf8");
  if (parsedReport.runId !== startedReport.runId || parsedReport.status !== "passed" || parsedReport.cases?.length !== 1) {
    throw new Error(`Unexpected report JSON: ${JSON.stringify(parsedReport).slice(0, 800)}`);
  }
  if (!junitText.includes("<testsuites") || !junitText.includes("<testsuite") || !junitText.includes("passed")) {
    throw new Error("JUnit report did not contain the expected suite/status structure");
  }
  if (!htmlText.startsWith("<!doctype html>") || !htmlText.includes("Content-Security-Policy") || !htmlText.includes("运行 ID")) {
    throw new Error("HTML report did not contain the expected self-contained structure");
  }
  if (htmlText.toLowerCase().includes("<script")) throw new Error("HTML report contains a script element");
  for (const text of [JSON.stringify(parsedReport), junitText, htmlText]) {
    if (text.includes(reportSentinel)) throw new Error("Report files leaked the synthetic sentinel value");
  }
  const historyAfterReport = await waitForHistory(dialog, (history) => history[0]?.runId === startedReport.runId);
  if (historyAfterReport[0].status !== "passed" || historyAfterReport[0].exitCode !== 0) {
    throw new Error(`Report run missing from recent history: ${JSON.stringify(historyAfterReport[0])}`);
  }
  console.log("Installed Tauri JSON/JUnit/HTML report write and commit: ok");

  fs.writeFileSync(existingJson, `OLD_REPORT_SENTINEL_${token}`, "utf8");
  const startedFail = await invoke("runner_start", {
    plan,
    workspace,
    reports: { jsonPath: existingJson, junitPath: missingJunit, htmlPath: goodHtml },
  });
  const failSnapshot = await waitForRun(startedFail.runId);
  const failResult = failSnapshot.result;
  if (
    !failResult ||
    failResult.status !== "error" ||
    failResult.exitCode !== 4 ||
    failResult.reportCommitted !== false ||
    failResult.termination?.reason !== "report_write_failed"
  ) {
    throw new Error(`Unexpected report write failure result: ${JSON.stringify(failSnapshot)}`);
  }
  if (fs.readFileSync(existingJson, "utf8") !== `OLD_REPORT_SENTINEL_${token}`) {
    throw new Error("Failed report run modified the existing report target");
  }
  if (fs.existsSync(missingJunit)) throw new Error("Failed report run created a JUnit file in the missing directory");
  const historyAfterWriteFail = await waitForHistory(dialog, (history) => history[0]?.runId === startedFail.runId);
  if (historyAfterWriteFail[0].status !== "error" || historyAfterWriteFail[0].exitCode !== 4) {
    throw new Error(`Report write failure missing from recent history: ${JSON.stringify(historyAfterWriteFail[0])}`);
  }
  const beforeDuplicateCount = historyAfterWriteFail.length;
  let duplicateRejected = false;
  try {
    await invoke("runner_start", { plan, workspace, reports: { jsonPath: goodJson, junitPath: goodJunit, htmlPath: goodJson } });
  } catch (error) {
    duplicateRejected = String(error).includes("runner_report_path_duplicate");
  }
  if (!duplicateRejected) throw new Error("Equivalent duplicate report targets were not rejected before starting");
  await new Promise((resolve) => setTimeout(resolve, 200));
  if ((await invoke("runner_history")).length !== beforeDuplicateCount) {
    throw new Error("Rejected duplicate report target changed the recent history");
  }
  console.log("Installed Tauri report failure, rollback and duplicate-target rejection: ok");

  dialog = await openRunnerDialog();
  await dialog.getByRole("heading", { name: "最近运行", exact: true }).waitFor({ state: "visible", timeout: 5000 });
  await dialog.getByText("退出码 4", { exact: true }).first().waitFor({ state: "visible", timeout: 5000 });
  const refreshedHistoryText = await dialog.innerText();
  if (!refreshedHistoryText.includes(startedReport.runId) || !refreshedHistoryText.includes("错误")) {
    throw new Error("RunnerDialog did not show the report error entry from recent history");
  }
  await dialog.getByRole("button", { name: "关闭", exact: true }).last().click();
  await dialog.waitFor({ state: "hidden", timeout: 5000 });
  console.log("Installed RunnerDialog process-local history refresh: ok");

  if (!historyAfterCancel[0].runId || historyAfterCancel[0].runId === historyAfterFail[0].runId) {
    throw new Error("Cancellation did not produce a unique runId");
  }
  console.log("RUNNER_E2E_OK");
} catch (error) {
  failed = true;
  console.error("RUNNER_E2E_FAILED", error);
} finally {
  if (page) {
    for (const id of fixtureRequestIds) {
      try {
        await invoke("request_delete", { id });
      } catch {
        // Keep the original failure visible and best-effort clean up the fixture.
      }
    }
    if (fixtureCollectionId) {
      try {
        await invoke("collection_delete", { id: fixtureCollectionId });
      } catch {
        // See above.
      }
    }
  }
  await browser?.close();
  await new Promise((resolve) => httpServer.close(resolve));
  try {
    fs.rmSync(reportRoot, { recursive: true, force: true });
  } catch {
    // The report temp fixture is best-effort cleanup only.
  }
  process.exit(failed ? 1 : 0);
}
