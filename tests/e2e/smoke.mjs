import http from "node:http";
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
  res.writeHead(200, { "content-type": "application/json", "x-apilite-smoke": token });
  res.end(JSON.stringify({ smoke: token, method: req.method, url: req.url }));
});
await new Promise((resolve) => httpServer.listen(0, "127.0.0.1", resolve));
const httpPort = httpServer.address().port;

const wss = new WebSocketServer({ port: 0, host: "127.0.0.1" });
await new Promise((resolve) => wss.once("listening", resolve));
const wsPort = wss.address().port;
wss.on("connection", (socket) => {
  socket.send(JSON.stringify({ type: "welcome", token }));
  socket.on("message", (data) => socket.send(JSON.stringify({ echo: data.toString() })));
});

let browser;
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
  await page.locator(".cm-content").last().click();
  await page.keyboard.insertText(`pm.environment.set("e2eVar", "${token}");`);
  await page.getByRole("button", { name: "发送", exact: true }).click();
  await page.waitForFunction((needle) => document.body.innerText.includes(needle), token, { timeout: 15000 });
  await page.locator('button[title="管理环境"]').click();
  await page.waitForFunction(
    (needle) => document.body.innerText.includes("e2eVar") && document.body.innerText.includes(needle),
    token,
    { timeout: 10000 },
  );
  await page.keyboard.press("Escape");
  console.log("Variable persistence smoke: ok");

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

  await page.locator('button[title="WebSocket 调试"]').click();
  await page.locator('input[placeholder="wss://example.com/socket"]').fill(`ws://127.0.0.1:${wsPort}/ws`);
  await page.getByRole("button", { name: "连接", exact: true }).click();
  await page.waitForFunction(() => document.body.innerText.includes("已连接"), undefined, { timeout: 15000 });
  await page.locator('textarea[placeholder*="消息内容"]').fill("hello-smoke");
  await page.getByRole("button", { name: "发送", exact: true }).last().click();
  await page.waitForFunction(() => document.body.innerText.includes("hello-smoke"), undefined, { timeout: 15000 });
  console.log("WebSocket smoke: ok");

  await page.screenshot({ path: "shots/e2e-smoke.png", fullPage: false });
  console.log("E2E_OK");
} finally {
  await browser?.close();
  for (const client of wss.clients) client.terminate();
  await new Promise((resolve) => wss.close(resolve));
  await new Promise((resolve) => httpServer.close(resolve));
  process.exit(process.exitCode ?? 0);
}
