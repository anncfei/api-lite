import { useEffect, useMemo, useState } from "react";
import { Plus, Save } from "lucide-react";
import { toast } from "sonner";
import { useAppStore } from "../store";
import { backend, errorMessage } from "../lib/ipc";
import type { Environment, EnvironmentVariable } from "../types";
import { uid } from "../lib/utils";
import { validateVariables } from "../lib/variables";
import { Modal } from "./Modal";
import { VariablesEditor } from "./VariablesEditor";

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
  const variableError = draft ? validateVariables(draft.variables) : null;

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
    if (variableError) {
      toast.error(variableError);
      return;
    }
    setBusy(true);
    try {
      const savedOk = await saveEnvironment({ ...draft, id: draft.id ?? "" });
      if (!savedOk) return;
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

  if (!open) return null;

  return (
    <Modal onClose={() => setOpen(false)} title="环境变量" subtitle="环境可切换，变量优先级：运行时 > 环境 > 集合 > 全局" width="max-w-4xl">
      <div className="flex min-h-[460px] gap-4">
        <div className="w-[190px] shrink-0 border-r border-[var(--border)] pr-3">
          <div className="mb-2 flex items-center justify-between">
            <span className="text-ui-xs font-semibold uppercase tracking-wide text-[var(--text-faint)]">环境</span>
            <button className="icon-btn h-6 w-6" onClick={newEnvironment} title="新建环境">
              <Plus size={13} />
            </button>
          </div>
          <div className="space-y-0.5">
            {environments.map((environment) => (
              <button
                key={environment.id}
                className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-ui-sm ${selectedId === environment.id ? "bg-[var(--panel-3)] text-[var(--text)]" : "text-[var(--text-soft)] hover:bg-[var(--panel-2)]"}`}
                onClick={() => choose(environment)}
              >
                <span className="min-w-0 flex-1 truncate">{environment.name}</span>
                {environment.id === activeId ? <span className="rounded bg-[var(--accent)]/15 px-1 text-ui-2xs text-[var(--accent)]">当前</span> : null}
              </button>
            ))}
            {!environments.length ? <div className="px-2 py-1 text-ui-xs text-[var(--text-faint)]">暂无环境</div> : null}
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
                {selected ? <span className="text-ui-xs text-[var(--text-faint)]">{selected.variables.length} 个变量</span> : null}
              </div>

              <div className="min-h-0 flex-1 overflow-auto scroll-thin">
                <VariablesEditor
                  variables={draft.variables}
                  onChange={(variables) => setDraft({ ...draft, variables })}
                  emptyHint="还没有变量，添加一个或创建新环境。"
                />
                <div className="mt-2 text-ui-xs text-[var(--text-faint)]">变量优先级：运行时 &gt; 环境 &gt; 集合 &gt; 全局；标记为加密的变量在历史中会被脱敏。</div>
              </div>

              <div className="mt-3 flex items-center justify-between">
                <button className="btn btn-ghost h-7 text-[var(--danger)]" onClick={remove} disabled={!draft.id}>
                  删除环境
                </button>
                <div className="flex gap-2">
                  <button className="btn btn-outline h-7" onClick={() => setOpen(false)}>关闭</button>
                  <button className="btn btn-primary h-7" onClick={save} disabled={busy || Boolean(variableError)}>
                    <Save size={12} /> 保存
                  </button>
                </div>
              </div>
            </>
          ) : (
            <div className="flex flex-1 flex-col items-center justify-center gap-2 text-center">
              <div className="text-ui-sm text-[var(--text-faint)]">选择一个环境，或新建环境</div>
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
