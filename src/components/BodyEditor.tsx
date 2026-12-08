import { FileUp, FolderOpen, Plus, Sparkles, Trash2 } from "lucide-react";
import type { BodyConfig, FormField, KeyValue } from "../types";
import { emptyBody } from "../lib/request";
import { pickFile } from "../lib/ipc";
import { uid } from "../lib/utils";
import { CodeEditor } from "./CodeEditor";
import { KeyValueEditor } from "./KeyValueEditor";
import { Select } from "./Select";

interface BodyEditorProps {
  body: BodyConfig;
  onChange: (body: BodyConfig) => void;
}

const modes: Array<{ value: string; label: string }> = [
  { value: "none", label: "none" },
  { value: "json", label: "JSON" },
  { value: "raw", label: "Raw" },
  { value: "xml", label: "XML" },
  { value: "html", label: "HTML" },
  { value: "urlencoded", label: "x-www-form-urlencoded" },
  { value: "formdata", label: "form-data" },
  { value: "binary", label: "binary" },
  { value: "graphql", label: "GraphQL" },
];

export function BodyEditor({ body, onChange }: BodyEditorProps) {
  const patch = (next: Partial<BodyConfig>) => onChange({ ...body, ...next });
  const mode = body.mode || "none";
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-[var(--border)] px-3 py-2">
        <div className="flex flex-wrap gap-1">
          {modes.map((item) => (
            <button
              key={item.value}
              className={`h-6 rounded-md px-2 text-ui-xs transition ${mode === item.value ? "bg-[var(--panel-3)] text-[var(--text)]" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`}
              onClick={() => {
                if (item.value === mode) return;
                const base = { ...emptyBody(), ...body, mode: item.value };
                if (item.value === "json") {
                  base.contentType = "application/json";
                  base.language = "json";
                } else if (item.value === "xml") {
                  base.contentType = "application/xml";
                  base.language = "xml";
                } else if (item.value === "html") {
                  base.contentType = "text/html";
                  base.language = "html";
                } else if (item.value === "raw") {
                  base.contentType = "text/plain";
                  base.language = "text";
                }
                onChange(base);
              }}
            >
              {item.label}
            </button>
          ))}
        </div>
        <div className="ml-auto flex items-center gap-1.5">
          {mode === "json" ? (
            <button
              className="btn h-6 px-2 text-ui-xs"
              onClick={() => {
                try {
                  patch({ content: JSON.stringify(JSON.parse(body.content), null, 2) });
                } catch {
                  // ignore invalid json
                }
              }}
              title="格式化 JSON"
            >
              <Sparkles size={11} /> 格式化
            </button>
          ) : null}
          {mode !== "none" && mode !== "urlencoded" && mode !== "formdata" && mode !== "binary" && mode !== "graphql" ? (
            <input
              value={body.contentType}
              onChange={(event) => patch({ contentType: event.target.value })}
              className="input h-6 w-48 text-ui-xs"
              placeholder="Content-Type"
            />
          ) : null}
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-hidden">
        {mode === "none" ? (
          <div className="flex h-full items-center justify-center text-ui-sm text-[var(--text-faint)]">这个请求没有 body</div>
        ) : null}

        {mode === "json" || mode === "raw" || mode === "xml" || mode === "html" ? (
          <div className="h-full p-2">
            <CodeEditor
              value={body.content}
              onChange={(value) => patch({ content: value })}
              language={mode === "json" ? "json" : mode === "xml" ? "xml" : mode === "html" ? "html" : "text"}
              placeholder={mode === "json" ? '{\n  "name": "value"\n}' : "请求 body"}
            />
          </div>
        ) : null}

        {mode === "urlencoded" ? (
          <KeyValueEditor items={body.fields ?? []} onChange={(fields) => patch({ fields, contentType: "application/x-www-form-urlencoded" })} keyPlaceholder="字段" />
        ) : null}

        {mode === "formdata" ? (
          <FormDataEditor fields={body.form ?? []} onChange={(form) => patch({ form, contentType: "multipart/form-data" })} />
        ) : null}

        {mode === "binary" ? (
          <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center">
            <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-[var(--panel-3)] text-[var(--text-soft)]">
              <FileUp size={20} />
            </div>
            <div className="text-ui-sm text-[var(--text-faint)]">选择一个文件作为原始请求体</div>
            <div className="flex w-full max-w-lg items-center gap-2">
              <input className="input font-mono text-ui-sm" value={body.path} onChange={(event) => patch({ path: event.target.value })} placeholder="C:\\path\\to\\file.bin" />
              <button
                className="btn btn-outline shrink-0"
                onClick={async () => {
                  const files = await pickFile();
                  if (files?.[0]) patch({ path: files[0] });
                }}
              >
                浏览
              </button>
            </div>
            <div className="text-ui-xs text-[var(--text-faint)]">发送时会以 application/octet-stream 流式读取，不放入内存。</div>
          </div>
        ) : null}

        {mode === "graphql" ? (
          <div className="grid h-full min-h-0 grid-cols-2 divide-x divide-[var(--border)]">
            <div className="flex min-h-0 flex-col">
              <div className="px-3 py-1.5 text-ui-xs font-medium text-[var(--text-faint)]">Query</div>
              <div className="min-h-0 flex-1 p-2">
                <CodeEditor value={body.query} onChange={(query) => patch({ query })} language="javascript" placeholder={"query {\n  viewer {\n    login\n  }\n}"} />
              </div>
            </div>
            <div className="flex min-h-0 flex-col">
              <div className="px-3 py-1.5 text-ui-xs font-medium text-[var(--text-faint)]">Variables (JSON)</div>
              <div className="min-h-0 flex-1 p-2">
                <CodeEditor value={body.variables} onChange={(variables) => patch({ variables })} language="json" placeholder="{}" />
              </div>
            </div>
          </div>
        ) : null}
      </div>
    </div>
  );
}

function FormDataEditor({ fields, onChange }: { fields: FormField[]; onChange: (fields: FormField[]) => void }) {
  const update = (index: number, patch: Partial<FormField>) => onChange(fields.map((item, current) => (current === index ? { ...item, ...patch } : item)));
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="grid grid-cols-[26px_minmax(0,0.8fr)_minmax(0,1.4fr)_78px_auto] gap-1.5 px-2 py-1.5 text-ui-xs font-semibold tracking-wide text-[var(--text-faint)] uppercase">
        <span />
        <span>键</span>
        <span>值 / 文件路径</span>
        <span>类型</span>
        <span className="w-7" />
      </div>
      <div className="min-h-0 flex-1 overflow-auto scroll-thin">
        {fields.map((field, index) => (
          <div key={field.id ?? `${index}-${field.key}`} className="grid grid-cols-[26px_minmax(0,0.8fr)_minmax(0,1.4fr)_78px_auto] items-center gap-1.5 border-b border-[var(--border)]/60 px-2 py-1">
            <input type="checkbox" checked={field.enabled} onChange={(event) => update(index, { enabled: event.target.checked })} className="h-3.5 w-3.5 accent-[var(--accent)]" />
            <input className="h-7 min-w-0 bg-transparent px-1 font-mono text-ui-sm outline-none" value={field.key} onChange={(event) => update(index, { key: event.target.value })} placeholder="字段" />
            <div className="flex min-w-0 items-center gap-1">
              <input className="h-7 min-w-0 flex-1 bg-transparent px-1 font-mono text-ui-sm outline-none" value={field.value} onChange={(event) => update(index, { value: event.target.value })} placeholder={field.kind === "file" ? "文件路径" : "值"} />
              {field.kind === "file" ? (
                <button
                  className="icon-btn h-6 w-6 shrink-0"
                  onClick={async () => {
                    const files = await pickFile();
                    if (files?.[0]) update(index, { value: files[0], fileName: files[0].split(/[\\/]/).pop() });
                  }}
                  title="选择文件"
                >
                  <FolderOpen size={12} />
                </button>
              ) : null}
            </div>
            <Select
              size="sm"
              className="w-full"
              value={field.kind}
              onChange={(value) => update(index, { kind: value as FormField["kind"] })}
              options={[
                { value: "text", label: "文本" },
                { value: "file", label: "文件" },
              ]}
              ariaLabel="表单字段类型"
            />
            <button className="icon-btn h-6 w-6" onClick={() => onChange(fields.filter((_, current) => current !== index))}>
              <Trash2 size={12} />
            </button>
          </div>
        ))}
      </div>
      <button className="flex h-8 items-center gap-1.5 border-t border-[var(--border)] px-3 text-left text-ui-sm text-[var(--text-soft)] hover:bg-[var(--panel-2)]" onClick={() => onChange([...fields, { id: uid("form"), key: "", value: "", enabled: true, kind: "text" }])}>
        <Plus size={13} /> 添加表单字段
      </button>
    </div>
  );
}
