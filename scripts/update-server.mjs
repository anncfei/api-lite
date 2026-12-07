import http from "node:http";
import { createReadStream, existsSync, statSync } from "node:fs";
import { extname, join, normalize, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(
  process.env.APILITE_FEED_DIR ??
    join(fileURLToPath(new URL(".", import.meta.url)), "..", "release", "feed"),
);
const port = Number(process.env.APILITE_UPDATE_PORT ?? 5900);
const host = process.env.APILITE_UPDATE_HOST ?? "127.0.0.1";

const types = {
  ".json": "application/json; charset=utf-8",
  ".exe": "application/vnd.microsoft.portable-executable",
  ".sig": "text/plain; charset=utf-8",
  ".zip": "application/zip",
  ".txt": "text/plain; charset=utf-8",
};

function safePath(urlPath) {
  const decoded = decodeURIComponent(urlPath.split("?")[0]);
  const clean = normalize(decoded).replace(/^([/\\])+/, "");
  if (clean.includes("..")) return null;
  const full = resolve(root, clean);
  if (!full.startsWith(root)) return null;
  return full;
}

const server = http.createServer((req, res) => {
  const pathname = (req.url ?? "/").split("?")[0];
  const file = safePath(pathname === "/" ? "/latest.json" : pathname);
  if (!file || !existsSync(file) || !statSync(file).isFile()) {
    res.writeHead(404, { "content-type": "text/plain" });
    res.end("not found");
    return;
  }

  const stat = statSync(file);
  const type = types[extname(file).toLowerCase()] ?? "application/octet-stream";
  const headers = {
    "content-type": type,
    "accept-ranges": "bytes",
    "cache-control": "no-cache",
    "access-control-allow-origin": "*",
  };

  const range = req.headers.range;
  if (range?.startsWith("bytes=")) {
    const [startText, endText] = range.slice(6).split("-");
    const start = Number(startText);
    const end = endText ? Number(endText) : stat.size - 1;
    if (Number.isFinite(start) && start <= end && start < stat.size) {
      headers["content-range"] = `bytes ${start}-${end}/${stat.size}`;
      headers["content-length"] = String(end - start + 1);
      res.writeHead(206, headers);
      createReadStream(file, { start, end }).pipe(res);
      return;
    }
  }

  headers["content-length"] = String(stat.size);
  res.writeHead(200, headers);
  createReadStream(file).pipe(res);
});

server.listen(port, host, () => {
  console.log(`ApiLite update feed: http://${host}:${port}/latest.json`);
  console.log(`Serving: ${root}`);
  console.log("Press Ctrl+C to stop.");
});
