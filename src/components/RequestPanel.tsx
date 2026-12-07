import { useMemo, useState } from "react";
import { Code2, Save, Send, Square } from "lucide-react";
import { useAppStore, getActiveTab } from "../store";
import { AuthEditor } from "./AuthEditor";
import { BodyEditor } from "./BodyEditor";
import { KeyValueEditor } from "./KeyValueEditor";
import { RequestSettingsEditor } from "./RequestSettingsEditor";
import { ResponsePanel } from "./ResponsePanel";
import { ScriptsEditor } from "./ScriptsEditor";
import { resolvedPreview } from "../lib/request";
import { collectVariables } from "../lib/request";
import { methodColor } from "../lib/utils";

type RequestTabKey = "params" | "auth" | "headers" | "body" | "scripts" | "settings";

const methods = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

export function RequestPanel() {
  const tab = useAppStore(() => getActiveTab());
  const collections = useAppStore((state) => state.collections);
  const settings = useAppStore((state) => state.settings);
  const environments = useAppStore((state) => state.environments);
  const updateActiveRequest = useAppStore((state) => state.updateActiveRequest);
  const sendActive = useAppStore((state) => state.sendActive);
  const cancelActive = useAppStore((state) => state.cancelActive);
  const saveActive = useAppStore((state) => state.saveActive);
  const setCodeOpen = useAppStore((state) => state.setCodeOpen);
  const newRequest = useAppStore((state) => state.newRequest);
  const [activeTab, setActiveTab] = useState<RequestTabKey>("params");

  const collection = collections.find((item) => item.id === tab?.request.collectionId);
  const environment = environments.find((item) => item.id === String(settings.activeEnvId ?? ""));
  const preview = useMemo(() => {
    if (!tab) return "";
    try {
      const variables = collectVariables(collection, environment, settings.globalVariables, tab.runtimeVars);
      return resolvedPreview(tab.request, variables).url;
    } catch {
      return tab.request.url;
    }
  }, [tab, collection, environment, settings.globalVariables]);

  if (!tab) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 bg-[var(--bg)] text-center">
        <div className="flex h-14 w-14 items-center justify-center rounded-2xl border border-[var(--border)] bg-[var(--panel)] text-[var(--text-faint)]">
          <Send size={22} />
        </div>
        <div>
          <div className="text-sm font-medium text-[var(--text)]">还没有打开的请求</div>
          <div className="mt-1 text-[11px] text-[var(--text-faint)]">从左侧选择请求，或新建一个请求开始</div>
        </div>
        <button className="btn btn-primary" onClick={() => newRequest()}>
          新建请求
        </button>
        <div className="mt-2 flex gap-3 text-[10px] text-[var(--text-faint)]">
          <span><kbd className="kbd">Ctrl</kbd> <kbd className="kbd">K</kbd> 命令面板</span>
          <span><kbd className="kbd">Ctrl</kbd> <kbd className="kbd">Enter</kbd> 发送</span>
        </div>
      </div>
    );
  }

  const request = tab.request;
  const patch = (next: Partial<typeof request>) => updateActiveRequest((current) => ({ ...current, ...next }));
  const resolvedText = preview !== request.url ? preview : "";

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="shrink-0 border-b border-[var(--border)] bg-[var(--panel)] px-3 pt-2.5">
        <div className="mb-2 flex items-center gap-2">
          <input
            className="min-w-0 flex-1 bg-transparent text-[12.5px] font-semibold text-[var(--text)] outline-none placeholder:text-[var(--text-faint)]"
            value={request.name}
            onChange={(event) => patch({ name: event.target.value })}
            placeholder="未命名请求"
          />
          {collection ? <span className="chip max-w-[170px] truncate">{collection.name}</span> : null}
          {tab.dirty ? <span className="text-[10px] text-[var(--accent)]">未保存</span> : null}
          <button className="icon-btn h-7 w-7" onClick={() => saveActive()} title="保存（Ctrl+S）">
            <Save size={13} />
          </button>
        </div>

        <div className="flex items-stretch overflow-hidden rounded-lg border border-[var(--border)] bg-[var(--panel-2)] focus-within:border-[var(--accent)]/70">
          <select
            className={`h-10 w-[104px] shrink-0 appearance-none border-r border-[var(--border)] bg-transparent px-2.5 font-mono text-[11px] font-bold outline-none ${methodColor(request.method)}`}
            value={request.method}
            onChange={(event) => patch({ method: event.target.value })}
          >
            {methods.map((method) => (
              <option key={method} value={method} className="bg-[var(--panel)] text-[var(--text)]">
                {method}
              </option>
            ))}
          </select>
          <input
            className="h-10 min-w-0 flex-1 bg-transparent px-3 font-mono text-xs text-[var(--text)] outline-none placeholder:text-[var(--text-faint)]"
            value={request.url}
            onChange={(event) => patch({ url: event.target.value })}
            placeholder="https://api.example.com/v1/users 或 {{baseUrl}}/users"
            spellCheck={false}
          />
          <div className="flex shrink-0 items-center gap-1 border-l border-[var(--border)] px-1.5">
            <button className="icon-btn h-7 w-7" onClick={() => setCodeOpen(true)} title="生成代码">
              <Code2 size={13} />
            </button>
            {tab.sending ? (
              <button className="btn h-7 gap-1 border border-[var(--danger)]/40 px-2.5 text-[var(--danger)] hover:bg-[var(--danger)]/10" onClick={() => cancelActive()}>
                <Square size={10} fill="currentColor" /> 取消
              </button>
            ) : (
              <button className="btn btn-primary h-7 gap-1 px-3" onClick={() => sendActive()} disabled={!request.url.trim()}>
                <Send size={11} /> 发送
              </button>
            )}
          </div>
        </div>

        {resolvedText ? (
          <div className="mt-1 truncate px-1 font-mono text-[9.5px] text-[var(--text-faint)]" title={resolvedText}>
            实际：{resolvedText}
          </div>
        ) : (
          <div className="mt-1 h-[13px]" />
        )}
      </div>

      <div className="flex h-9 shrink-0 items-center gap-1 border-b border-[var(--border)] bg-[var(--panel)] px-3">
        <TabButton active={activeTab === "params"} onClick={() => setActiveTab("params")} label="Params" count={request.params.filter((item) => item.enabled && item.key).length} />
        <TabButton active={activeTab === "auth"} onClick={() => setActiveTab("auth")} label="Auth" dot={request.auth.type !== "none"} />
        <TabButton active={activeTab === "headers"} onClick={() => setActiveTab("headers")} label="Headers" count={request.headers.filter((item) => item.enabled && item.key).length} />
        <TabButton active={activeTab === "body"} onClick={() => setActiveTab("body")} label="Body" dot={request.body.mode !== "none"} />
        <TabButton active={activeTab === "scripts"} onClick={() => setActiveTab("scripts")} label="Scripts" dot={request.scripts.enabled && Boolean(request.scripts.preRequest || request.scripts.tests)} />
        <TabButton active={activeTab === "settings"} onClick={() => setActiveTab("settings")} label="Settings" />
      </div>

      <div className="min-h-0 flex-1 overflow-hidden">
        {activeTab === "params" ? (
          <div className="flex h-full min-h-0 flex-col">
            <div className="min-h-0 flex-1">
              <KeyValueEditor items={request.params} onChange={(params) => patch({ params })} keyPlaceholder="参数" valuePlaceholder="值" />
            </div>
            <div className="shrink-0 border-t border-[var(--border)] bg-[var(--panel-2)]/60 px-3 py-2">
              <div className="text-[9.5px] text-[var(--text-faint)]">URL 预览</div>
              <div className="mt-0.5 truncate font-mono text-[10.5px] text-[var(--text-soft)]">{preview || "—"}</div>
            </div>
          </div>
        ) : null}
        {activeTab === "auth" ? <AuthEditor auth={request.auth} onChange={(auth) => patch({ auth })} /> : null}
        {activeTab === "headers" ? <KeyValueEditor items={request.headers} onChange={(headers) => patch({ headers })} keyPlaceholder="Header" valuePlaceholder="值" /> : null}
        {activeTab === "body" ? <BodyEditor body={request.body} onChange={(body) => patch({ body })} /> : null}
        {activeTab === "scripts" ? <ScriptsEditor scripts={request.scripts} onChange={(scripts) => patch({ scripts })} /> : null}
        {activeTab === "settings" ? <RequestSettingsEditor settings={request.settings} onChange={(requestSettings) => patch({ settings: requestSettings })} /> : null}
      </div>

      <ResponsePanel tab={tab} />
    </div>
  );
}

function TabButton({ active, onClick, label, count, dot }: { active: boolean; onClick: () => void; label: string; count?: number; dot?: boolean }) {
  return (
    <button className={`relative flex h-9 items-center gap-1.5 px-2 text-[10.5px] transition ${active ? "text-[var(--text)]" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`} onClick={onClick}>
      {label}
      {typeof count === "number" && count > 0 ? <span className="rounded bg-[var(--panel-3)] px-1 text-[9px] text-[var(--text-soft)]">{count}</span> : null}
      {dot ? <span className="h-1 w-1 rounded-full bg-[var(--accent)]" /> : null}
      {active ? <span className="absolute inset-x-1 bottom-0 h-px bg-[var(--accent)]" /> : null}
    </button>
  );
}
