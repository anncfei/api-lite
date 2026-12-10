import { useEffect, useRef, useState } from "react";
import { ArrowDownLeft, ArrowUpRight, Eraser, Plug, Send, Unplug, Wifi } from "lucide-react";
import { useAppStore } from "../store";
import type { KeyValue, WsMessage } from "../types";
import { formatBytes, formatDateTime } from "../lib/utils";
import { KeyValueEditor } from "./KeyValueEditor";
import { Modal } from "./Modal";

const WS_PREVIEW_LIMIT = 64 * 1024;

function messagePreview(message: WsMessage): string {
  if (message.data.length <= WS_PREVIEW_LIMIT) return message.data;
  return `${message.data.slice(0, WS_PREVIEW_LIMIT)}\n…（预览已截断，共 ${formatBytes(message.size)}）`;
}

export function WsPanel() {
  const open = useAppStore((state) => state.wsOpen);
  const setOpen = useAppStore((state) => state.setWsOpen);
  const ws = useAppStore((state) => state.ws);
  const messages = useAppStore((state) => state.wsMessages);
  const dropped = useAppStore((state) => state.wsDropped);
  const wsConnect = useAppStore((state) => state.wsConnect);
  const wsSend = useAppStore((state) => state.wsSend);
  const wsClose = useAppStore((state) => state.wsClose);
  const clearMessages = useAppStore((state) => state.clearWsMessages);
  const [url, setUrl] = useState("wss://echo.websocket.events");
  const [protocols, setProtocols] = useState("");
  const [headers, setHeaders] = useState<KeyValue[]>([{ id: "ws-header-1", key: "", value: "", enabled: true }]);
  const [verifyTls, setVerifyTls] = useState(true);
  const [draft, setDraft] = useState("");
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (scrollRef.current) scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [messages, open]);

  if (!open) return null;

  const connected = ws.connected;
  const connecting = ws.connecting;

  return (
    <Modal onClose={() => setOpen(false)} title="WebSocket 调试" subtitle="连接、收发消息、检查帧与连接状态" width="max-w-4xl">
      <div className="flex h-[560px] flex-col">
        <div className="flex items-center gap-1.5">
          <input className="input h-8 flex-1 font-mono text-ui-sm" value={url} onChange={(event) => setUrl(event.target.value)} placeholder="wss://example.com/socket" />
          <input className="input h-8 w-36 font-mono text-ui-xs" value={protocols} onChange={(event) => setProtocols(event.target.value)} placeholder="子协议，逗号分隔" />
          {connected || connecting ? (
            <button className="btn h-8 gap-1 border border-[var(--danger)]/35 text-[var(--danger)]" onClick={() => void wsClose()} disabled={connecting}>
              <Unplug size={12} /> 断开
            </button>
          ) : (
            <button
              className="btn btn-primary h-8 gap-1"
              onClick={() =>
                void wsConnect({
                  url,
                  headers: headers.filter((item) => item.enabled && item.key),
                  subprotocols: protocols.split(",").map((item) => item.trim()).filter(Boolean),
                  verifyTls,
                  timeoutMs: 15000,
                })
              }
              disabled={!url.trim()}
            >
              <Plug size={12} /> 连接
            </button>
          )}
        </div>

        <div className="mt-2 flex items-center gap-3 text-ui-xs text-[var(--text-faint)]">
          <span className={`flex items-center gap-1 ${connected ? "text-emerald-400" : ""}`}>
            <span className={`h-1.5 w-1.5 rounded-full ${connected ? "bg-emerald-400" : connecting ? "bg-amber-400" : "bg-[var(--text-faint)]"}`} />
            {connected ? `已连接${ws.protocol ? ` · ${ws.protocol}` : ""}` : connecting ? "连接中…" : "未连接"}
          </span>
          <label className="flex cursor-pointer items-center gap-1">
            <input type="checkbox" className="h-3.5 w-3.5 accent-[var(--accent)]" checked={verifyTls} onChange={(event) => setVerifyTls(event.target.checked)} /> 校验 TLS
          </label>
          {dropped > 0 ? (
            <span className="text-amber-400" title="为控制内存，已丢弃最早的消息">
              已丢弃 {dropped} 条
            </span>
          ) : null}
          <button className="ml-auto flex items-center gap-1 hover:text-[var(--text-soft)]" onClick={clearMessages}>
            <Eraser size={11} /> 清空
          </button>
        </div>

        {ws.error ? <div className="mt-2 rounded-md border border-[var(--danger)]/30 bg-[var(--danger)]/8 px-2.5 py-1.5 text-ui-xs text-[var(--danger)]">{ws.error}</div> : null}

        <div className="mt-2 grid min-h-0 flex-1 grid-cols-[minmax(0,1fr)_220px] gap-2">
          <div className="flex min-h-0 flex-col rounded-md border border-[var(--border)]">
            <div ref={scrollRef} className="min-h-0 flex-1 overflow-auto scroll-thin p-1.5">
              {messages.map((message) => (
                <div key={message.id} className="mb-1 rounded-md border border-[var(--border)]/60 bg-[var(--panel-2)] px-2 py-1.5">
                  <div className="flex items-center gap-1.5 text-ui-2xs text-[var(--text-faint)]">
                    {message.direction === "out" ? <ArrowUpRight size={10} className="text-[var(--accent)]" /> : <ArrowDownLeft size={10} className="text-emerald-400" />}
                    <span>{message.direction === "out" ? "发送" : "接收"}</span>
                    <span className="rounded bg-[var(--panel-3)] px-1">{message.kind}</span>
                    <span>{formatBytes(message.size)}</span>
                    <span className="ml-auto">{formatDateTime(message.at)}</span>
                  </div>
                  <pre className="mt-1 max-h-40 overflow-auto whitespace-pre-wrap break-words font-mono text-ui-xs text-[var(--text-soft)]">{messagePreview(message)}</pre>
                </div>
              ))}
              {!messages.length ? (
                <div className="flex h-full flex-col items-center justify-center gap-1.5 text-center text-ui-xs text-[var(--text-faint)]">
                  <Wifi size={18} />
                  {connected ? "已连接，发送一条消息试试" : "连接后在这里查看消息"}
                </div>
              ) : null}
            </div>
            <div className="flex items-end gap-1.5 border-t border-[var(--border)] p-1.5">
              <textarea
                className="input min-h-[54px] flex-1 resize-none font-mono text-ui-xs"
                value={draft}
                onChange={(event) => setDraft(event.target.value)}
                placeholder='消息内容，例如 {"type":"ping"}'
                onKeyDown={(event) => {
                  if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && connected && draft) {
                    event.preventDefault();
                    void wsSend("text", draft);
                    setDraft("");
                  }
                }}
              />
              <div className="flex flex-col gap-1">
                <button
                  className="btn btn-primary h-7 gap-1 px-2"
                  onClick={() => {
                    if (!draft) return;
                    void wsSend("text", draft);
                    setDraft("");
                  }}
                  disabled={!connected || !draft}
                >
                  <Send size={11} /> 发送
                </button>
                <button className="btn h-7 px-2 text-ui-xs" onClick={() => void wsSend("ping", "")} disabled={!connected}>
                  发送 Ping
                </button>
              </div>
            </div>
          </div>

          <div className="flex min-h-0 flex-col rounded-md border border-[var(--border)]">
            <div className="border-b border-[var(--border)] px-2 py-1.5 text-ui-xs font-medium text-[var(--text-soft)]">握手 Headers</div>
            <div className="min-h-0 flex-1 overflow-auto scroll-thin">
              <KeyValueEditor items={headers} onChange={setHeaders} keyPlaceholder="Header" valuePlaceholder="值" />
            </div>
          </div>
        </div>
      </div>
    </Modal>
  );
}
