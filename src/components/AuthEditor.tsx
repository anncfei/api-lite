import type { ReactNode } from "react";
import type { AuthConfig } from "../types";
import { Select } from "./Select";

interface AuthEditorProps {
  auth: AuthConfig;
  onChange: (auth: AuthConfig) => void;
}

const authTypes: Array<{ value: AuthConfig["type"]; label: string }> = [
  { value: "none", label: "无认证" },
  { value: "basic", label: "Basic Auth" },
  { value: "bearer", label: "Bearer Token" },
  { value: "apikey", label: "API Key" },
  { value: "oauth2", label: "OAuth 2.0" },
];

export function AuthEditor({ auth, onChange }: AuthEditorProps) {
  return (
    <div className="flex h-full flex-col overflow-auto scroll-thin p-4">
      <div className="mb-3 max-w-xs">
        <label className="mb-1 block text-ui-sm text-[var(--text-soft)]">认证类型</label>
        <Select
          className="w-full"
          value={auth.type}
          onChange={(value) => onChange({ ...auth, type: value as AuthConfig["type"] })}
          options={authTypes}
          ariaLabel="认证类型"
        />
      </div>

      {auth.type === "none" ? (
        <div className="max-w-xl rounded-lg border border-[var(--border)] bg-[var(--panel-2)] px-4 py-3 text-ui-sm leading-relaxed text-[var(--text-faint)]">
          不添加认证信息。请求头中手动填写的 Authorization 仍会保留。
        </div>
      ) : null}

      {auth.type === "basic" ? (
        <div className="grid max-w-xl grid-cols-1 gap-3">
          <Field label="用户名">
            <input className="input" value={auth.username ?? ""} onChange={(event) => onChange({ ...auth, username: event.target.value })} placeholder="username" />
          </Field>
          <Field label="密码">
            <input className="input" type="password" value={auth.password ?? ""} onChange={(event) => onChange({ ...auth, password: event.target.value })} placeholder="password" />
          </Field>
        </div>
      ) : null}

      {auth.type === "bearer" ? (
        <div className="max-w-xl">
          <Field label="Token">
            <textarea className="input min-h-[90px] font-mono" value={auth.token ?? ""} onChange={(event) => onChange({ ...auth, token: event.target.value })} placeholder="eyJhbGciOi… 或 {{token}}" />
          </Field>
          <p className="mt-2 text-ui-xs text-[var(--text-faint)]">会自动添加 Authorization: Bearer &lt;token&gt;。支持 {"{{变量}}"}。</p>
        </div>
      ) : null}

      {auth.type === "apikey" ? (
        <div className="grid max-w-xl grid-cols-2 gap-3">
          <Field label="Key">
            <input className="input" value={auth.key ?? ""} onChange={(event) => onChange({ ...auth, key: event.target.value })} placeholder="X-API-Key" />
          </Field>
          <Field label="Value">
            <input className="input" value={auth.value ?? ""} onChange={(event) => onChange({ ...auth, value: event.target.value })} placeholder="{{apiKey}}" />
          </Field>
          <Field label="添加到">
            <Select
              className="w-full"
              value={auth.addTo ?? "header"}
              onChange={(value) => onChange({ ...auth, addTo: value as "header" | "query" })}
              options={[
                { value: "header", label: "请求头" },
                { value: "query", label: "URL 查询参数" },
              ]}
              ariaLabel="API Key 添加位置"
            />
          </Field>
        </div>
      ) : null}

      {auth.type === "oauth2" ? (
        <div className="max-w-xl space-y-3">
          <div className="rounded-lg border border-amber-500/25 bg-amber-500/10 px-3 py-2 text-ui-xs leading-relaxed text-amber-300">
            OAuth 2.0 客户端凭证流程计划在 v0.2 提供。当前可先手动获取 token 并使用 Bearer Token。
          </div>
          <div className="grid grid-cols-2 gap-3 opacity-60">
            <Field label="Token URL">
              <input className="input" value={auth.tokenUrl ?? ""} onChange={(event) => onChange({ ...auth, tokenUrl: event.target.value })} placeholder="https://auth.example.com/token" />
            </Field>
            <Field label="Scope">
              <input className="input" value={auth.scope ?? ""} onChange={(event) => onChange({ ...auth, scope: event.target.value })} placeholder="read:users" />
            </Field>
            <Field label="Client ID">
              <input className="input" value={auth.clientId ?? ""} onChange={(event) => onChange({ ...auth, clientId: event.target.value })} />
            </Field>
            <Field label="Client Secret">
              <input className="input" type="password" value={auth.clientSecret ?? ""} onChange={(event) => onChange({ ...auth, clientSecret: event.target.value })} />
            </Field>
          </div>
        </div>
      ) : null}
    </div>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1 block text-ui-sm text-[var(--text-soft)]">{label}</span>
      {children}
    </label>
  );
}
