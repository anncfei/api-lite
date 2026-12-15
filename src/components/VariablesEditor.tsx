import { Plus, Trash2 } from "lucide-react";
import type { KeyValue } from "../types";
import { uid } from "../lib/utils";
import { isVariableRowInvalid, validateVariables } from "../lib/variables";

interface VariablesEditorProps {
  variables: KeyValue[];
  onChange: (variables: KeyValue[]) => void;
  emptyHint?: string;
}

export function VariablesEditor({ variables, onChange, emptyHint = "暂无变量" }: VariablesEditorProps) {
  const error = validateVariables(variables);
  const update = (index: number, patch: Partial<KeyValue>) => {
    onChange(variables.map((item, current) => (current === index ? { ...item, ...patch } : item)));
  };
  return (
    <div className="rounded-lg border border-[var(--border)]">
      <div className="grid grid-cols-[26px_minmax(0,1fr)_minmax(0,1.4fr)_54px_auto] gap-1 border-b border-[var(--border)] bg-[var(--panel-2)] px-2 py-1.5 text-ui-xs font-medium text-[var(--text-faint)]">
        <span />
        <span>变量</span>
        <span>值</span>
        <span>加密</span>
        <span />
      </div>
      {variables.length === 0 ? <div className="px-3 py-3 text-ui-xs text-[var(--text-faint)]">{emptyHint}</div> : null}
      {variables.map((variable, index) => {
        const invalid = isVariableRowInvalid(variables, index);
        return (
          <div
            key={variable.id ?? `${index}-${variable.key}`}
            className={`grid grid-cols-[26px_minmax(0,1fr)_minmax(0,1.4fr)_54px_auto] items-center gap-1 border-b border-[var(--border)]/60 px-2 py-1 ${invalid ? "bg-[color-mix(in_srgb,var(--danger)_8%,transparent)]" : ""}`}
          >
            <input
              type="checkbox"
              className="h-3.5 w-3.5 accent-[var(--accent)]"
              checked={variable.enabled !== false}
              onChange={(event) => update(index, { enabled: event.target.checked })}
            />
            <input
              className="h-7 min-w-0 bg-transparent px-1 font-mono text-ui-sm outline-none"
              value={variable.key}
              onChange={(event) => update(index, { key: event.target.value })}
              placeholder="name"
            />
            <input
              className="h-7 min-w-0 bg-transparent px-1 font-mono text-ui-sm outline-none"
              type={variable.secret ? "password" : "text"}
              value={variable.value}
              onChange={(event) => update(index, { value: event.target.value })}
              placeholder="value"
            />
            <input
              type="checkbox"
              className="h-3.5 w-3.5 accent-[var(--accent)]"
              checked={Boolean(variable.secret)}
              onChange={(event) => update(index, { secret: event.target.checked })}
            />
            <button
              className="icon-btn h-6 w-6"
              title="删除变量"
              onClick={() => onChange(variables.filter((_, current) => current !== index))}
            >
              <Trash2 size={12} />
            </button>
          </div>
        );
      })}
      <div className="flex items-center justify-between gap-2 px-2 py-1.5">
        <button
          className="flex items-center gap-1.5 text-ui-sm text-[var(--text-soft)] hover:text-[var(--text)]"
          onClick={() => onChange([...variables, { id: uid("var"), key: "", value: "", enabled: true, secret: false }])}
        >
          <Plus size={12} /> 添加变量
        </button>
        {error ? <span className="text-ui-xs text-[var(--danger)]">{error}</span> : null}
      </div>
    </div>
  );
}
