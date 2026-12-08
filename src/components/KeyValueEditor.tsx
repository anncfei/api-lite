import { Plus, Trash2 } from "lucide-react";
import type { KeyValue } from "../types";
import { uid } from "../lib/utils";

interface KeyValueEditorProps {
  items: KeyValue[];
  onChange: (items: KeyValue[]) => void;
  keyPlaceholder?: string;
  valuePlaceholder?: string;
  description?: boolean;
  valueDisabled?: boolean;
}

export function KeyValueEditor({
  items,
  onChange,
  keyPlaceholder = "Key",
  valuePlaceholder = "Value",
  description = false,
  valueDisabled = false,
}: KeyValueEditorProps) {
  const update = (index: number, patch: Partial<KeyValue>) => {
    onChange(items.map((item, current) => (current === index ? { ...item, ...patch } : item)));
  };
  const remove = (index: number) => onChange(items.filter((_, current) => current !== index));
  const add = () => onChange([...items, { id: uid("kv"), key: "", value: "", enabled: true }]);
  return (
    <div className="flex min-h-0 flex-col">
      <div className="grid grid-cols-[26px_minmax(0,1fr)_minmax(0,1.4fr)_auto] items-center gap-1.5 px-2 py-1.5 text-ui-xs font-semibold tracking-wide text-[var(--text-faint)] uppercase">
        <span />
        <span>键</span>
        <span>值</span>
        <span className="w-7" />
      </div>
      <div className="min-h-0 flex-1 overflow-auto scroll-thin">
        {items.length === 0 ? (
          <div className="px-3 py-6 text-center text-ui-sm text-[var(--text-faint)]">暂无参数，点击下方添加</div>
        ) : (
          items.map((item, index) => (
            <div
              key={item.id ?? `${index}-${item.key}`}
              className="group grid grid-cols-[26px_minmax(0,1fr)_minmax(0,1.4fr)_auto] items-center gap-1.5 border-b border-[var(--border)]/60 px-2 py-1 last:border-b-0 hover:bg-[var(--panel-2)]"
            >
              <input
                type="checkbox"
                checked={item.enabled}
                onChange={(event) => update(index, { enabled: event.target.checked })}
                className="h-3.5 w-3.5 accent-[var(--accent)]"
              />
              <input
                value={item.key}
                onChange={(event) => update(index, { key: event.target.value })}
                placeholder={keyPlaceholder}
                className="h-7 min-w-0 bg-transparent px-1 font-mono text-ui-sm outline-none placeholder:text-[var(--text-faint)]"
              />
              <input
                value={item.value}
                onChange={(event) => update(index, { value: event.target.value })}
                placeholder={valuePlaceholder}
                disabled={valueDisabled}
                className="h-7 min-w-0 bg-transparent px-1 font-mono text-ui-sm outline-none placeholder:text-[var(--text-faint)] disabled:opacity-50"
              />
              <div className="flex items-center gap-0.5">
                {description ? (
                  <input
                    value={item.description ?? ""}
                    onChange={(event) => update(index, { description: event.target.value })}
                    placeholder="说明"
                    className="h-7 w-24 bg-transparent px-1 text-ui-sm outline-none placeholder:text-[var(--text-faint)]"
                  />
                ) : null}
                <button
                  type="button"
                  className="icon-btn h-6 w-6 opacity-0 group-hover:opacity-100"
                  onClick={() => remove(index)}
                  aria-label="删除"
                >
                  <Trash2 size={12} />
                </button>
              </div>
            </div>
          ))
        )}
      </div>
      <button
        type="button"
        onClick={add}
        className="flex h-8 items-center gap-1.5 border-t border-[var(--border)] px-3 text-left text-ui-sm text-[var(--text-soft)] hover:bg-[var(--panel-2)] hover:text-[var(--text)]"
      >
        <Plus size={13} /> 添加一行
      </button>
    </div>
  );
}
