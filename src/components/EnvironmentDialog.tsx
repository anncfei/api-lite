import { useEffect, useMemo, useState } from "react";
import { Plus, Save, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { useAppStore } from "../store";
import { backend, errorMessage } from "../lib/ipc";
import type { Environment, EnvironmentVariable } from "../types";
import { uid } from "../lib/utils";
import { Modal } from "./Modal";

export function EnvironmentDialog() {
  const open = useAppStore((state) => state.envOpen);
  const setOpen = useAppStore((state) => state.setEnvOpen);
  const environments = useAppStore((state) => state.environments);
  const settings = useAppStore((state) => state.settings);
  const saveEnvironment = useAppStore((state) => state.saveEnvironment);
  const deleteEnvironment = useAppStore((state) => state.deleteEnvironment);
  const setActiveEnv = useAppStore((state) => state.setActiveEnv);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<Environment | null>(null);
  const [busy, setBusy] = useState(false);
  const activeId = String(settings.activeEnvId ?? "");

  useEffect(() => {
    if (!open) return;
    const initial = environments.find((item) => item.id === activeId) ?? environments[0];
    setSelectedId(initial?.id ?? null);
    setDraft(initial ? structuredClone(initial) : null);
  }, [open, environments, activeId]);

  const selected = useMemo(() => environments.find((item) => item.id === selectedId), [environments, selectedId]);

  const choose = (environment: Environment) => {
    setSelectedId(environment.id);
    setDraft(structuredClone(environment));
  };

  const newEnvironment = () => {
    const environment: Environment = { id: "", name: "新环境", variables: [{ id: uid("env"), key: "", value: "", enabled: true, secret: false }] };
    setSelectedId(null);
    setDraft(environment);
  };

  const save = async () => {
    if (!draft) return;
    if (!draft.name.trim()) {
      toast.error("环境名称不能为空");
      return;
    }
    setBusy(true);
    try {
      await saveEnvironment({ ...draft, id: draft.id ?? "" });
      const latest = useAppStore.getState().environments;
      const saved = latest.find((item) => item.name === draft.name) ?? latest[latest.length - 1];
      if (saved) {
        setSelectedId(saved.id);
        setDraft(structuredClone(saved));
      }
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!draft?.id) return;
    if (!window.confirm(`删除环境“${draft.name}”？`)) return;
    await deleteEnvironment(draft.id);
    setDraft(null);
    setSelectedId(null);
  };

  const updateVariable = (index: number, patch: Partial<EnvironmentVariable>) => {
    if (!draft) return;
    setDraft({ ...draft, variables: draft.variables.map((item, current) => (current === index ? { ...item, ...patch } : item)) });
  };

  if (!open) return null;

  return (
    <Modal onClose={() => setOpen(false)} title="环境变量" subtitle="环境可切换，变量优先级：运行时 > 环境 > 集合 > 全局" width="max-w-4xl">
      <div className="flex min-h-[460px] gap-4">
        <div className="w-[190px] shrink-0 border-r border-[var(--border)] pr-3">
          <div className="mb-2 flex items-center justify-between">
            <span className="text-[10px] font-semibold uppercase tracking-wide text-[var(--text-faint)]">环境</span>
            <button className="icon-btn h-6 w-6" onClick={newEnvironment} title="新建环境">
              <Plus size={13} />
            </button>
          </div>
          <div className="space-y-0.5">
            {environments.map((environment) => (
              <button
                key={environment.id}
                className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[11px] ${selectedId === environment.id ? "bg-[var(--panel-3)] text-[var(--text)]" : "text-[var(--text-soft)] hover:bg-[var(--panel-2)]"}`}
                onClick={() => choose(environment)}
              >
                <span className="min-w-0 flex-1 truncate">{environment.name}</span>
                {environment.id === activeId ? <span className="rounded bg-[var(--accent)]/15 px-1 text-[8px] text-[var(--accent)]">当前</span> : null}
              </button>
            ))}
            {!environments.length ? <div className="px-2 py-1 text-[10px] text-[var(--text-faint)]">暂无环境</div> : null}
          </div>
        </div>

        <div className="flex min-w-0 flex-1 flex-col">
          {draft ? (
            <>
              <div className="mb-3 flex items-center gap-2">
                <input className="input max-w-[260px] font-medium" value={draft.name} onChange={(event) => setDraft({ ...draft, name: event.target.value })} placeholder="环境名称" />
                <button className="btn btn-outline h-7" onClick={() => setActiveEnv(draft.id)} disabled={!draft.id}>
                  设为当前
                </button>
                {selected ? <span className="text-[9.5px] text-[var(--text-faint)]">{selected.variables.length} 个变量</span> : null}
              </div>

              <div className="min-h-0 flex-1 overflow-auto scroll-thin rounded-lg border border-[var(--border)]">
                <div className="grid grid-cols-[26px_minmax(0,1fr)_minmax(0,1.4fr)_54px_auto] gap-1 border-b border-[var(--border)] bg-[var(--panel-2)] px-2 py-1.5 text-[9.5px] font-medium text-[var(--text-faint)]">
                  <span />
                  <span>变量</span>
                  <span>值</span>
                  <span>加密</span>
                  <span />
                </div>
                {draft.variables.map((variable, index) => (
                  <div key={variable.id ?? `${index}-${variable.key}`} className="grid grid-cols-[26px_minmax(0,1fr)_minmax(0,1.4fr)_54px_auto] items-center gap-1 border-b border-[var(--border)]/60 px-2 py-1">
                    <input type="checkbox" className="h-3.5 w-3.5 accent-[var(--accent)]" checked={variable.enabled} onChange={(event) => updateVariable(index, { enabled: event.target.checked })} />
                    <input className="h-7 min-w-0 bg-transparent px-1 font-mono text-[11px] outline-none" value={variable.key} onChange={(event) => updateVariable(index, { key: event.target.value })} placeholder="baseUrl" />
                    <input className="h-7 min-w-0 bg-transparent px-1 font-mono text-[11px] outline-none" type={variable.secret ? "password" : "text"} value={variable.value} onChange={(event) => updateVariable(index, { value: event.target.value })} placeholder="{{value}}" />
                    <input type="checkbox" className="h-3.5 w-3.5 accent-[var(--accent)]" checked={Boolean(variable.secret)} onChange={(event) => updateVariable(index, { secret: event.target.checked })} />
                    <button className="icon-btn h-6 w-6" onClick={() => setDraft({ ...draft, variables: draft.variables.filter((_, current) => current !== index) })}>
                      <Trash2 size={12} />
                    </button>
                  </div>
                ))}
                <button className="flex h-8 w-full items-center gap-1.5 px-3 text-left text-[11px] text-[var(--text-soft)] hover:bg-[var(--panel-2)]" onClick={() => setDraft({ ...draft, variables: [...draft.variables, { id: uid("env"), key: "", value: "", enabled: true, secret: false }] })}>
                  <Plus size={12} /> 添加变量
                </button>
              </div>

              <div className="mt-3 flex items-center justify-between">
                <button className="btn btn-ghost h-7 text-[var(--danger)]" onClick={remove} disabled={!draft.id}>
                  删除环境
                </button>
                <div className="flex gap-2">
                  <button className="btn btn-outline h-7" onClick={() => setOpen(false)}>关闭</button>
                  <button className="btn btn-primary h-7" onClick={save} disabled={busy}>
                    <Save size={12} /> 保存
                  </button>
                </div>
              </div>
            </>
          ) : (
            <div className="flex flex-1 flex-col items-center justify-center gap-2 text-center">
              <div className="text-[11px] text-[var(--text-faint)]">选择一个环境，或新建环境</div>
              <button className="btn btn-primary h-7" onClick={newEnvironment}>
                <Plus size={12} /> 新建环境
              </button>
            </div>
          )}
        </div>
      </div>
    </Modal>
  );
}
