import { useEffect, useMemo, useRef, useState } from "react";
import { AlertTriangle, Check, Copy, Download, ExternalLink, Loader2, X } from "lucide-react";
import type { RequestTab } from "../store";
import type { KeyValue, TestResult } from "../types";
import { bytesToHex, copyText, downloadText, formatBytes, formatDuration, mergeBytes, prettyJson, statusColor } from "../lib/utils";
import { revealPath } from "../lib/ipc";

type ResponseTab = "body" | "headers" | "cookies" | "tests" | "timeline";
type BodyView = "pretty" | "raw" | "preview";

export function ResponsePanel({ tab }: { tab: RequestTab }) {
  const response = tab.response;
  const [activeTab, setActiveTab] = useState<ResponseTab>("body");
  const [bodyView, setBodyView] = useState<BodyView>("pretty");
  const [tick, setTick] = useState(0);
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!response?.loading) return;
    const timer = window.setInterval(() => setTick((value) => value + 1), 100);
    return () => window.clearInterval(timer);
  }, [response?.loading]);

  const contentType = useMemo(() => {
    const header = response?.headers.find((item) => item.key.toLowerCase() === "content-type");
    return header?.value ?? "";
  }, [response?.headers]);
  const isSse = contentType.includes("text/event-stream");
  const isHtml = contentType.includes("text/html");
  const isImage = contentType.startsWith("image/");
  const isBinary = useMemo(() => {
    if (!response || !response.chunks.length) return false;
    const sample = mergeBytes(response.chunks).slice(0, 256);
    if (!contentType) return sample.includes(0);
    return /^(application\/octet-stream|application\/pdf|application\/zip|image\/|audio\/|video\/)/.test(contentType) && !isImage;
  }, [contentType, isImage, response]);

  const elapsed = response ? (response.loading ? Date.now() - response.startedAt : response.durationMs) : 0;
  const tests = response?.tests ?? [];
  const passed = tests.filter((item) => item.passed).length;
  const cookies = useMemo(() => parseCookies(response?.headers ?? []), [response?.headers]);

  useEffect(() => {
    if (isSse && scrollRef.current) {
      const element = scrollRef.current;
      element.scrollTop = element.scrollHeight;
    }
  }, [response?.text, isSse, tick]);

  if (!response) {
    return (
      <div className="flex h-[170px] shrink-0 items-center justify-center border-t border-[var(--border)] bg-[var(--panel)] text-[11px] text-[var(--text-faint)]">
        发送请求后，响应会显示在这里
      </div>
    );
  }

  return (
    <div className="flex h-[43%] min-h-[210px] shrink-0 flex-col border-t border-[var(--border)] bg-[var(--panel)]">
      <div className="flex h-9 shrink-0 items-center gap-2 border-b border-[var(--border)] px-3">
        <div className="flex items-center gap-2">
          {response.loading ? (
            <span className="flex items-center gap-1.5 text-[10.5px] text-[var(--text-soft)]">
              <Loader2 size={12} className="animate-spin" /> 请求中
            </span>
          ) : response.error ? (
            <span className="flex items-center gap-1.5 text-[10.5px] text-[var(--danger)]">
              <AlertTriangle size={12} /> {response.cancelled ? "已取消" : "请求失败"}
            </span>
          ) : (
            <span className={`rounded px-1.5 py-0.5 font-mono text-[10px] font-bold ${statusColor(response.status)}`}>
              {response.status || 0} {response.statusText}
            </span>
          )}
          {!response.error && !response.loading ? (
            <span className="text-[10px] text-[var(--text-faint)]">
              {formatDuration(elapsed)} · {formatBytes(response.size)}
              {response.truncated ? " · 已截断" : ""}
            </span>
          ) : null}
          {response.httpVersion ? <span className="chip text-[9px]">{response.httpVersion}</span> : null}
        </div>

        <div className="ml-auto flex items-center gap-0.5">
          <button
            className="icon-btn h-6 w-6"
            onClick={() => copyText(response.text)}
            title="复制响应体"
            disabled={!response.text}
          >
            <Copy size={12} />
          </button>
          <button
            className="icon-btn h-6 w-6"
            onClick={() => downloadText(fileNameFromHeaders(response.headers) || "response.txt", response.text, contentType)}
            title="下载响应体"
            disabled={!response.text}
          >
            <Download size={12} />
          </button>
          {response.tempPath ? (
            <button className="icon-btn h-6 w-6" onClick={() => revealPath(response.tempPath!)} title="在资源管理器中显示完整响应">
              <ExternalLink size={12} />
            </button>
          ) : null}
        </div>
      </div>

      <div className="flex h-8 shrink-0 items-center gap-1 border-b border-[var(--border)] px-2">
        <Tab active={activeTab === "body"} onClick={() => setActiveTab("body")} label="Body" />
        <Tab active={activeTab === "headers"} onClick={() => setActiveTab("headers")} label="Headers" count={response.headers.length} />
        <Tab active={activeTab === "cookies"} onClick={() => setActiveTab("cookies")} label="Cookies" count={cookies.length} />
        <Tab active={activeTab === "tests"} onClick={() => setActiveTab("tests")} label="Tests" count={tests.length} bad={passed < tests.length} />
        <Tab active={activeTab === "timeline"} onClick={() => setActiveTab("timeline")} label="Timeline" />
      </div>

      <div className="min-h-0 flex-1 overflow-hidden">
        {activeTab === "body" ? (
          <div className="flex h-full min-h-0 flex-col">
            <div className="flex shrink-0 items-center gap-1 px-2 py-1">
              {!isSse && !isBinary && !isImage ? (
                <>
                  <ViewButton active={bodyView === "pretty"} onClick={() => setBodyView("pretty")} label="Pretty" />
                  <ViewButton active={bodyView === "raw"} onClick={() => setBodyView("raw")} label="Raw" />
                  {isHtml ? <ViewButton active={bodyView === "preview"} onClick={() => setBodyView("preview")} label="Preview" /> : null}
                </>
              ) : null}
              <span className="ml-auto max-w-[45%] truncate font-mono text-[9px] text-[var(--text-faint)]">{contentType || "—"}</span>
            </div>
            <div ref={scrollRef} className="min-h-0 flex-1 overflow-auto scroll-thin">
              {response.error ? <ErrorBlock message={response.error} cancelled={Boolean(response.cancelled)} /> : null}
              {isSse && !response.error ? <SseView text={response.text} loading={response.loading} /> : null}
              {!isSse && isImage && !response.error ? <ImagePreview chunks={response.chunks} contentType={contentType} /> : null}
              {!isSse && !isImage && isBinary && !response.error ? <HexView chunks={response.chunks} /> : null}
              {!isSse && !isImage && !isBinary && !response.error ? (
                bodyView === "preview" && isHtml ? (
                  <iframe title="HTML 预览" sandbox="" srcDoc={response.text} className="h-full min-h-[260px] w-full bg-white" />
                ) : (
                  <pre className="response-pre whitespace-pre-wrap break-words px-3 py-2 text-[11px] leading-[1.6]">
                    {bodyView === "pretty" ? prettyJson(response.text) : response.text || (response.loading ? "等待响应数据…" : "")}
                  </pre>
                )
              ) : null}
            </div>
          </div>
        ) : null}

        {activeTab === "headers" ? <HeadersTable headers={response.headers} /> : null}
        {activeTab === "cookies" ? <CookiesTable cookies={cookies} /> : null}
        {activeTab === "tests" ? <TestsList tests={tests} /> : null}
        {activeTab === "timeline" ? <Timeline response={response} /> : null}
      </div>
    </div>
  );
}

function Tab({ active, onClick, label, count, bad }: { active: boolean; onClick: () => void; label: string; count?: number; bad?: boolean }) {
  return (
    <button className={`relative flex h-8 items-center gap-1 px-2 text-[10.5px] ${active ? "text-[var(--text)]" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`} onClick={onClick}>
      {label}
      {typeof count === "number" && count > 0 ? <span className={`rounded px-1 text-[9px] ${bad ? "bg-[var(--danger)]/15 text-[var(--danger)]" : "bg-[var(--panel-3)] text-[var(--text-soft)]"}`}>{count}</span> : null}
      {active ? <span className="absolute inset-x-1 bottom-0 h-px bg-[var(--accent)]" /> : null}
    </button>
  );
}

function ViewButton({ active, onClick, label }: { active: boolean; onClick: () => void; label: string }) {
  return (
    <button className={`h-5 rounded px-1.5 text-[9.5px] ${active ? "bg-[var(--panel-3)] text-[var(--text)]" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`} onClick={onClick}>
      {label}
    </button>
  );
}

function ErrorBlock({ message, cancelled }: { message: string; cancelled: boolean }) {
  return (
    <div className="m-3 flex items-start gap-2 rounded-lg border border-[var(--danger)]/30 bg-[var(--danger)]/8 px-3 py-2 text-[11px] text-[var(--danger)]">
      <AlertTriangle size={13} className="mt-0.5 shrink-0" />
      <div>
        <div className="font-medium">{cancelled ? "请求已取消" : "请求失败"}</div>
        <div className="mt-0.5 whitespace-pre-wrap break-words font-mono text-[10px] opacity-90">{message}</div>
      </div>
    </div>
  );
}

function HeadersTable({ headers }: { headers: KeyValue[] }) {
  return (
    <div className="h-full overflow-auto scroll-thin">
      <table className="w-full border-collapse text-[10.5px]">
        <tbody>
          {headers.map((header, index) => (
            <tr key={`${header.key}-${index}`} className="border-b border-[var(--border)]/60">
              <td className="w-[30%] px-3 py-1.5 align-top font-mono text-[var(--text-soft)]">{header.key}</td>
              <td className="px-3 py-1.5 font-mono text-[var(--text)] break-all">{header.value}</td>
            </tr>
          ))}
          {!headers.length ? (
            <tr>
              <td className="px-3 py-4 text-[var(--text-faint)]">无响应头</td>
            </tr>
          ) : null}
        </tbody>
      </table>
    </div>
  );
}

function CookiesTable({ cookies }: { cookies: Array<{ name: string; value: string; path: string; domain: string; expires: string; secure: boolean; httpOnly: boolean }> }) {
  if (!cookies.length) return <div className="px-3 py-4 text-[11px] text-[var(--text-faint)]">没有 Set-Cookie 响应头</div>;
  return (
    <div className="h-full overflow-auto scroll-thin">
      <table className="w-full border-collapse text-[10.5px]">
        <thead className="sticky top-0 bg-[var(--panel)] text-[9px] text-[var(--text-faint)]">
          <tr>
            <th className="px-3 py-1.5 text-left font-medium">名称</th>
            <th className="px-3 py-1.5 text-left font-medium">值</th>
            <th className="px-3 py-1.5 text-left font-medium">Domain</th>
            <th className="px-3 py-1.5 text-left font-medium">Path</th>
            <th className="px-3 py-1.5 text-left font-medium">Flags</th>
          </tr>
        </thead>
        <tbody>
          {cookies.map((cookie, index) => (
            <tr key={`${cookie.name}-${index}`} className="border-b border-[var(--border)]/60">
              <td className="px-3 py-1.5 font-mono text-[var(--text)]">{cookie.name}</td>
              <td className="max-w-[300px] truncate px-3 py-1.5 font-mono text-[var(--text-soft)]" title={cookie.value}>{cookie.value}</td>
              <td className="px-3 py-1.5 font-mono text-[var(--text-faint)]">{cookie.domain || "—"}</td>
              <td className="px-3 py-1.5 font-mono text-[var(--text-faint)]">{cookie.path || "/"}</td>
              <td className="px-3 py-1.5 text-[9px] text-[var(--text-faint)]">{cookie.secure ? "Secure " : ""}{cookie.httpOnly ? "HttpOnly " : ""}{cookie.expires ? `Expires ${cookie.expires}` : ""}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function TestsList({ tests }: { tests: TestResult[] }) {
  if (!tests.length) {
    return <div className="px-3 py-4 text-[11px] text-[var(--text-faint)]">没有测试结果。在 Scripts → Tests 中编写 pm.test 断言。</div>;
  }
  return (
    <div className="h-full overflow-auto scroll-thin p-2">
      {tests.map((test, index) => (
        <div key={`${test.name}-${index}`} className="mb-1 flex items-start gap-2 rounded-md border border-[var(--border)]/70 px-2.5 py-1.5">
          <span className={`mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-full ${test.passed ? "bg-emerald-500/15 text-emerald-400" : "bg-[var(--danger)]/15 text-[var(--danger)]"}`}>
            {test.passed ? <Check size={10} /> : <X size={10} />}
          </span>
          <div className="min-w-0">
            <div className="text-[10.5px] text-[var(--text)]">{test.name || "未命名测试"}</div>
            {test.error ? <div className="mt-0.5 whitespace-pre-wrap break-words font-mono text-[9.5px] text-[var(--danger)]">{test.error}</div> : null}
          </div>
        </div>
      ))}
    </div>
  );
}

function Timeline({ response }: { response: NonNullable<RequestTab["response"]> }) {
  const rows = [
    { label: "请求已发送", time: response.startedAt, detail: "" },
    { label: response.loading ? "等待响应" : "响应完成", time: response.startedAt + response.durationMs, detail: response.loading ? "" : formatDuration(response.durationMs) },
  ];
  return (
    <div className="h-full overflow-auto scroll-thin p-3">
      <div className="relative border-l border-[var(--border)] pl-4">
        {rows.map((row) => (
          <div key={row.label} className="relative mb-4">
            <span className="absolute -left-[21px] top-1 h-2 w-2 rounded-full border border-[var(--accent)] bg-[var(--panel)]" />
            <div className="text-[10.5px] text-[var(--text)]">{row.label}</div>
            <div className="mt-0.5 text-[9.5px] text-[var(--text-faint)]">
              {new Date(row.time).toLocaleTimeString()} {row.detail}
            </div>
          </div>
        ))}
      </div>
      <div className="mt-4 grid grid-cols-3 gap-2">
        <Metric label="耗时" value={response.loading ? "—" : formatDuration(response.durationMs)} />
        <Metric label="大小" value={formatBytes(response.size)} />
        <Metric label="HTTP" value={response.httpVersion || "—"} />
      </div>
    </div>
  );
}

function Metric({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-md border border-[var(--border)] px-2.5 py-1.5">
      <div className="text-[9px] text-[var(--text-faint)]">{label}</div>
      <div className="mt-0.5 font-mono text-[10.5px] text-[var(--text-soft)]">{value}</div>
    </div>
  );
}

function SseView({ text, loading }: { text: string; loading: boolean }) {
  const events = parseSse(text);
  return (
    <div className="p-2">
      {events.map((event, index) => (
        <div key={`${event.id}-${index}`} className="mb-1.5 rounded-md border border-[var(--border)] bg-[var(--panel-2)] px-2.5 py-1.5">
          <div className="flex items-center gap-2 text-[9px] text-[var(--text-faint)]">
            <span className="rounded bg-[var(--accent)]/10 px-1 py-0.5 font-mono text-[var(--accent)]">{event.event || "message"}</span>
            {event.id ? <span>id: {event.id}</span> : null}
            <span className="ml-auto">{event.retry ? `retry ${event.retry}ms` : ""}</span>
          </div>
          <pre className="mt-1 whitespace-pre-wrap break-words font-mono text-[10px] text-[var(--text-soft)]">{event.data}</pre>
        </div>
      ))}
      {!events.length ? <div className="px-2 py-3 text-[10.5px] text-[var(--text-faint)]">{loading ? "等待 SSE 事件…" : "未解析到事件"}</div> : null}
      {loading ? <div className="px-2 py-1 text-[9px] text-[var(--text-faint)]">流式接收中…</div> : null}
    </div>
  );
}

function parseSse(text: string): Array<{ event: string; data: string; id: string; retry: string }> {
  const events: Array<{ event: string; data: string; id: string; retry: string }> = [];
  for (const block of text.split(/\r?\n\r?\n/)) {
    if (!block.trim()) continue;
    const event = { event: "", data: "", id: "", retry: "" };
    const data: string[] = [];
    for (const line of block.split(/\r?\n/)) {
      if (!line || line.startsWith(":")) continue;
      const index = line.indexOf(":");
      const field = index < 0 ? line : line.slice(0, index);
      const value = index < 0 ? "" : line.slice(index + 1).replace(/^ /, "");
      if (field === "data") data.push(value);
      else if (field === "event") event.event = value;
      else if (field === "id") event.id = value;
      else if (field === "retry") event.retry = value;
    }
    if (!data.length) continue;
    event.data = data.join("\n");
    events.push(event);
  }
  return events;
}

function ImagePreview({ chunks, contentType }: { chunks: Uint8Array[]; contentType: string }) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    const bytes = mergeBytes(chunks);
    const blob = new Blob([bytes as unknown as BlobPart], { type: contentType || "image/png" });
    const next = URL.createObjectURL(blob);
    setUrl(next);
    return () => URL.revokeObjectURL(next);
  }, [chunks, contentType]);
  return (
    <div className="flex h-full items-center justify-center p-4">
      {url ? <img src={url} alt="响应图片" className="max-h-full max-w-full rounded border border-[var(--border)] object-contain" /> : null}
    </div>
  );
}

function HexView({ chunks }: { chunks: Uint8Array[] }) {
  const bytes = useMemo(() => mergeBytes(chunks), [chunks]);
  return (
    <div className="p-2">
      <pre className="response-pre whitespace-pre-wrap break-all px-2 py-1 text-[10px] leading-[1.7]">{bytesToHex(bytes.slice(0, 4096))}{bytes.length > 4096 ? "\n\n… 仅显示前 4KB，可下载完整响应" : ""}</pre>
    </div>
  );
}

function parseCookies(headers: KeyValue[]) {
  const cookies: Array<{ name: string; value: string; path: string; domain: string; expires: string; secure: boolean; httpOnly: boolean }> = [];
  for (const header of headers) {
    if (header.key.toLowerCase() !== "set-cookie") continue;
    for (const line of header.value.split(/\n/)) {
      const [pair, ...attributes] = line.split(";");
      const index = pair.indexOf("=");
      if (index < 0) continue;
      const cookie = {
        name: pair.slice(0, index).trim(),
        value: pair.slice(index + 1).trim(),
        path: "",
        domain: "",
        expires: "",
        secure: false,
        httpOnly: false,
      };
      for (const attribute of attributes) {
        const [rawKey, ...rawValue] = attribute.trim().split("=");
        const key = rawKey.toLowerCase();
        const value = rawValue.join("=");
        if (key === "path") cookie.path = value;
        else if (key === "domain") cookie.domain = value;
        else if (key === "expires") cookie.expires = value;
        else if (key === "secure") cookie.secure = true;
        else if (key === "httponly") cookie.httpOnly = true;
      }
      cookies.push(cookie);
    }
  }
  return cookies;
}

function fileNameFromHeaders(headers: KeyValue[]): string {
  const disposition = headers.find((item) => item.key.toLowerCase() === "content-disposition")?.value ?? "";
  const match = disposition.match(/filename\*?=(?:UTF-8''|")?([^";]+)/i);
  return match ? decodeURIComponent(match[1].replace(/"/g, "")) : "";
}
