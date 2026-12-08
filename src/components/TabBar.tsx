import { Plus, X } from "lucide-react";
import { useAppStore } from "../store";
import { methodColor } from "../lib/utils";

export function TabBar() {
  const tabs = useAppStore((state) => state.tabs);
  const activeTabId = useAppStore((state) => state.activeTabId);
  const setActiveTab = useAppStore((state) => state.setActiveTab);
  const closeTab = useAppStore((state) => state.requestClose);
  const newRequest = useAppStore((state) => state.newRequest);
  if (!tabs.length) return null;
  return (
    <div className="flex h-9 shrink-0 items-stretch border-b border-[var(--border)] bg-[var(--panel-2)]/60">
      <div className="scroll-thin flex min-w-0 flex-1 items-stretch overflow-x-auto">
        {tabs.map((tab) => {
          const active = tab.id === activeTabId;
          return (
            <div
              key={tab.id}
              className={`group relative flex min-w-[125px] max-w-[230px] cursor-pointer items-center gap-2 border-r border-[var(--border)] px-3 text-ui-sm transition ${active ? "bg-[var(--bg)] text-[var(--text)]" : "text-[var(--text-soft)] hover:bg-[var(--panel-3)]/50"}`}
              onClick={() => setActiveTab(tab.id)}
            >
              {active ? <span className="absolute inset-x-0 top-0 h-px bg-[var(--accent)]" /> : null}
              <span className={`shrink-0 rounded px-1 py-0.5 font-mono text-ui-xs font-bold ${methodColor(tab.request.method)}`}>{tab.request.method.slice(0, 4)}</span>
              <span className="truncate">{tab.request.name || "未命名请求"}</span>
              {tab.dirty ? <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--accent)]" title="未保存" /> : null}
              <button
                className="ml-auto flex h-4 w-4 shrink-0 items-center justify-center rounded text-[var(--text-faint)] opacity-0 hover:bg-[var(--panel-3)] hover:text-[var(--text)] group-hover:opacity-100"
                onClick={(event) => {
                  event.stopPropagation();
                  closeTab(tab.id);
                }}
                title="关闭标签"
              >
                <X size={11} />
              </button>
            </div>
          );
        })}
      </div>
      <button className="flex w-9 shrink-0 items-center justify-center text-[var(--text-faint)] hover:bg-[var(--panel-3)] hover:text-[var(--text)]" onClick={() => newRequest()} title="新建请求（Ctrl+T）">
        <Plus size={14} />
      </button>
    </div>
  );
}
