import { useState } from "react";
import { ShieldCheck } from "lucide-react";
import type { RequestScripts } from "../types";
import { CodeEditor } from "./CodeEditor";

interface ScriptsEditorProps {
  scripts: RequestScripts;
  onChange: (scripts: RequestScripts) => void;
}

type ScriptTab = "pre" | "test";

const preTemplate = `// 发送前执行。可用 pm.variables / pm.environment 读写变量。
pm.variables.set("requestTime", Date.now().toString());
`;

const testTemplate = `// 响应后执行。断言结果会显示在 Tests 标签。
pm.test("状态码为 200", () => {
  pm.expect(pm.response.code).to.equal(200);
});

pm.test("响应时间是数字", () => {
  pm.expect(pm.response.responseTime).to.be.a("number");
});
`;

export function ScriptsEditor({ scripts, onChange }: ScriptsEditorProps) {
  const [tab, setTab] = useState<ScriptTab>("pre");
  const patch = (next: Partial<RequestScripts>) => onChange({ ...scripts, ...next });
  const enabled = Boolean(scripts.enabled);
  const value = tab === "pre" ? scripts.preRequest ?? "" : scripts.tests ?? "";
  const template = tab === "pre" ? preTemplate : testTemplate;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex items-center gap-2 border-b border-[var(--border)] px-3 py-2">
        <div className="flex gap-1">
          <button className={`h-6 rounded-md px-2 text-[10.5px] ${tab === "pre" ? "bg-[var(--panel-3)] text-[var(--text)]" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`} onClick={() => setTab("pre")}>
            Pre-request
          </button>
          <button className={`h-6 rounded-md px-2 text-[10.5px] ${tab === "test" ? "bg-[var(--panel-3)] text-[var(--text)]" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`} onClick={() => setTab("test")}>
            Tests
          </button>
        </div>
        <label className="ml-auto flex cursor-pointer items-center gap-1.5 text-[10.5px] text-[var(--text-soft)]">
          <input type="checkbox" className="h-3.5 w-3.5 accent-[var(--accent)]" checked={enabled} onChange={(event) => patch({ enabled: event.target.checked })} />
          启用脚本
        </label>
        <button className="btn h-6 px-2 text-[10px]" onClick={() => patch(tab === "pre" ? { preRequest: template } : { tests: template })}>
          插入示例
        </button>
      </div>
      <div className={`flex items-center gap-1.5 border-b border-[var(--border)]/60 bg-[var(--panel-2)]/50 px-3 py-1.5 text-[10px] text-[var(--text-faint)] ${enabled ? "" : "opacity-50"}`}>
        <ShieldCheck size={12} className="text-emerald-400" />
        沙箱：无 require / process / 网络访问；内存 64MB，执行上限 1.5s。
      </div>
      <div className="min-h-0 flex-1 p-2">
        <CodeEditor value={value} onChange={(next) => patch(tab === "pre" ? { preRequest: next } : { tests: next })} language="javascript" placeholder="// JavaScript（Postman pm API 子集）" />
      </div>
    </div>
  );
}
