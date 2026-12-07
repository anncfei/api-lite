import type { ReactNode } from "react";
import type { RequestSettings } from "../types";

interface RequestSettingsEditorProps {
  settings: RequestSettings;
  onChange: (settings: RequestSettings) => void;
}

export function RequestSettingsEditor({ settings, onChange }: RequestSettingsEditorProps) {
  const patch = (next: Partial<RequestSettings>) => onChange({ ...settings, ...next });
  return (
    <div className="h-full overflow-auto scroll-thin p-4">
      <div className="grid max-w-2xl grid-cols-2 gap-x-4 gap-y-3">
        <Field label="请求超时（秒）">
          <input className="input" type="number" min={1} max={600} value={Math.round(settings.timeoutMs / 1000)} onChange={(event) => patch({ timeoutMs: (Number(event.target.value) || 30) * 1000 })} />
        </Field>
        <Field label="连接超时（秒）">
          <input className="input" type="number" min={1} max={120} value={Math.round(settings.connectTimeoutMs / 1000)} onChange={(event) => patch({ connectTimeoutMs: (Number(event.target.value) || 10) * 1000 })} />
        </Field>
        <Field label="最大重定向次数">
          <input className="input" type="number" min={0} max={30} value={settings.maxRedirects} onChange={(event) => patch({ maxRedirects: Number(event.target.value) || 0 })} />
        </Field>
        <Field label="代理">
          <input className="input font-mono text-[11px]" value={settings.proxy ?? ""} onChange={(event) => patch({ proxy: event.target.value })} placeholder="http://127.0.0.1:7890 或 socks5://…" />
        </Field>
      </div>

      <div className="mt-5 grid max-w-2xl gap-2.5">
        <Toggle checked={settings.followRedirects} onChange={(value) => patch({ followRedirects: value })} label="自动跟随重定向" hint="关闭后会直接展示 3xx 响应" />
        <Toggle checked={settings.verifyTls} onChange={(value) => patch({ verifyTls: value })} label="校验 TLS 证书" hint="仅调试自签名服务时关闭，关闭后请求可能不安全" />
        <Toggle checked={settings.http2} onChange={(value) => patch({ http2: value })} label="优先使用 HTTP/2" hint="服务端不支持时自动回退 HTTP/1.1" />
      </div>

      <div className="mt-5 max-w-2xl rounded-lg border border-[var(--border)] bg-[var(--panel-2)] px-3 py-2.5 text-[10.5px] leading-relaxed text-[var(--text-faint)]">
        每个请求可单独覆盖这些设置。代理也会应用于此请求中的 WebSocket 连接（v0.1 仅 HTTP 代理）。
      </div>
    </div>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1 block text-[11px] text-[var(--text-soft)]">{label}</span>
      {children}
    </label>
  );
}

function Toggle({ checked, onChange, label, hint }: { checked: boolean; onChange: (value: boolean) => void; label: string; hint?: string }) {
  return (
    <label className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-transparent px-1 py-1 hover:border-[var(--border)]">
      <input type="checkbox" className="mt-0.5 h-3.5 w-3.5 accent-[var(--accent)]" checked={checked} onChange={(event) => onChange(event.target.checked)} />
      <span>
        <span className="block text-[11px] text-[var(--text)]">{label}</span>
        {hint ? <span className="mt-0.5 block text-[10px] text-[var(--text-faint)]">{hint}</span> : null}
      </span>
    </label>
  );
}
