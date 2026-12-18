import { useEffect, useMemo, useRef, useState } from "react";
import { AlertTriangle, Plus, Save } from "lucide-react";
import { toast } from "sonner";
import { useAppStore } from "../store";
import { errorMessage } from "../lib/ipc";
import type { Environment } from "../types";
import { uid } from "../lib/utils";
import { validateVariables } from "../lib/variables";
import {
  cloneVariableList,
  reconcileVariableDraftState,
  variableListsEqual,
} from "../lib/variableDrafts";
import { useConfirm } from "./ConfirmDialog";
import { Modal } from "./Modal";
import { VariablesEditor } from "./VariablesEditor";

const NAME_CONFLICT = "名称";

export function EnvironmentDialog() {
  const open = useAppStore((state) => state.envOpen);
  const setOpen = useAppStore((state) => state.setEnvOpen);
  const environments = useAppStore((state) => state.environments);
  const settings = useAppStore((state) => state.settings);
  const saveEnvironment = useAppStore((state) => state.saveEnvironment);
  const deleteEnvironment = useAppStore((state) => state.deleteEnvironment);
  const setActiveEnv = useAppStore((state) => state.setActiveEnv);
  const { confirm } = useConfirm();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<Environment | null>(null);
  const [base, setBase] = useState<Environment | null>(null);
  const [conflicts, setConflicts] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const activeId = String(settings.activeEnvId ?? "");

  // Refs mirror the latest editor state so store-driven reconciliation never
  // depends on the wide [open, environments, activeId] reset effect.
  const draftRef = useRef<Environment | null>(null);
  const baseRef = useRef<Environment | null>(null);
  const conflictsRef = useRef<string[]>([]);
  const loadedIdRef = useRef<string | null>(null);
  const wasOpenRef = useRef(false);
  const prevActiveRef = useRef(activeId);

  const setDraftSafe = (next: Environment | null) => {
    draftRef.current = next;
    setDraft(next);
  };
  const setBaseSafe = (next: Environment | null) => {
    baseRef.current = next;
    setBase(next);
  };
  const setConflictsSafe = (next: string[]) => {
    conflictsRef.current = next;
    setConflicts(next);
  };
  const loadEnvironment = (environment: Environment) => {
    const snapshot = structuredClone(environment);
    loadedIdRef.current = snapshot.id || null;
    setSelectedId(snapshot.id || null);
    setDraftSafe(snapshot);
    setBaseSafe(structuredClone(snapshot));
    setConflictsSafe([]);
  };

  // Initialize only on open / active environment transitions, never on every
  // store refresh (remote edits are reconciled by the effect below).
  useEffect(() => {
    if (!open) {
      wasOpenRef.current = false;
      return;
    }
    const opening = !wasOpenRef.current;
    wasOpenRef.current = true;
    const activeChanged = prevActiveRef.current !== activeId;
    prevActiveRef.current = activeId;
    if (!opening && !activeChanged) return;
    const list = useAppStore.getState().environments;
    const loadedId = loadedIdRef.current;
    if (!opening) {
      // Only follow a new active environment when it differs from the one being edited.
      if (!activeId || !loadedId || loadedId === activeId || !list.some((item) => item.id === activeId)) return;
    }
    const target = (activeId ? list.find((item) => item.id === activeId) : undefined) ?? list[0];
    if (target) {
      loadEnvironment(target);
    } else {
      loadedIdRef.current = null;
      setSelectedId(null);
      setDraftSafe(null);
      setBaseSafe(null);
      setConflictsSafe([]);
    }
  }, [open, activeId]);

  // Merge remote changes into the draft while open. Disjoint remote changes are
  // applied automatically; overlapping edits stay locally and surface conflicts.
  useEffect(() => {
    if (!open) return;
    const current = draftRef.current;
    const currentBase = baseRef.current;
    if (!current || !currentBase) return;
    const remote = environments.find((item) => item.id === current.id);
    if (!remote) {
      if (!current.id || busy) return;
      const fallback = environments.find((item) => item.id === activeId) ?? environments[0];
      toast.warning(`环境“${currentBase.name}”已被删除`);
      if (fallback) {
        loadEnvironment(fallback);
      } else {
        loadedIdRef.current = null;
        setSelectedId(null);
        setDraftSafe(null);
        setBaseSafe(null);
        setConflictsSafe([]);
      }
      return;
    }
    const remoteVarsChanged = !variableListsEqual(currentBase.variables, remote.variables);
    const remoteNameChanged = currentBase.name !== remote.name;
    if (!remoteVarsChanged && !remoteNameChanged) return;

    const previous = conflictsRef.current;
    const reconciled = reconcileVariableDraftState(
      {
        base: currentBase.variables ?? [],
        draft: current.variables,
        conflicts: previous.filter((key) => key !== NAME_CONFLICT),
      },
      remote.variables,
      remote.revision,
    );
    const nextConflicts = [...reconciled.conflicts];

    let nextName = current.name;
    if (remoteNameChanged) {
      if (current.name === currentBase.name) nextName = remote.name;
    }
    const nameConflictNow =
      remoteNameChanged && current.name !== currentBase.name && current.name !== remote.name;
    const nameConflicted =
      (previous.includes(NAME_CONFLICT) || nameConflictNow) && nextName !== remote.name;
    if (nameConflicted) nextConflicts.push(NAME_CONFLICT);

    setDraftSafe({ ...current, name: nextName, variables: reconciled.draft });
    setBaseSafe({ ...structuredClone(remote), variables: cloneVariableList(remote.variables) });
    setConflictsSafe(nextConflicts);
  }, [environments, open, activeId, busy]);

  const selected = useMemo(() => environments.find((item) => item.id === selectedId), [environments, selectedId]);
  const variableError = draft ? validateVariables(draft.variables) : null;

  const choose = (environment: Environment) => {
    const latest = useAppStore.getState().environments.find((item) => item.id === environment.id) ?? environment;
    loadEnvironment(latest);
  };

  const newEnvironment = () => {
    const environment: Environment = {
      id: "",
      name: "新环境",
      variables: [{ id: uid("env"), key: "", value: "", enabled: true, secret: false }],
    };
    loadedIdRef.current = null;
    setSelectedId(null);
    setDraftSafe(environment);
    setBaseSafe(structuredClone(environment));
    setConflictsSafe([]);
  };

  const reloadRemote = async () => {
    try {
      await useAppStore.getState().reloadEnvironments();
    } catch (error) {
      toast.error(errorMessage(error));
      return;
    }
    const remote = useAppStore
      .getState()
      .environments.find((item) => item.id === loadedIdRef.current);
    if (remote) {
      loadEnvironment(remote);
    } else {
      loadedIdRef.current = null;
      setSelectedId(null);
      setDraftSafe(null);
      setBaseSafe(null);
      setConflictsSafe([]);
    }
  };

  const save = async (force = false) => {
    const current = draftRef.current;
    if (!current) return;
    if (!current.name.trim()) {
      toast.error("环境名称不能为空");
      return;
    }
    const currentVariableError = validateVariables(current.variables);
    if (currentVariableError) {
      toast.error(currentVariableError);
      return;
    }
    if (!force && conflictsRef.current.length > 0) return;
    setBusy(true);
    try {
      const latest = useAppStore.getState().environments.find((item) => item.id === current.id);
      const revision = latest?.revision ?? baseRef.current?.revision;
      const saved = await saveEnvironment({
        ...current,
        id: current.id ?? "",
        ...(revision !== undefined ? { revision } : {}),
      });
      if (!saved) return;
      loadedIdRef.current = saved.id;
      setSelectedId(saved.id);
      setDraftSafe(structuredClone(saved));
      setBaseSafe(structuredClone(saved));
      setConflictsSafe([]);
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    const current = draftRef.current;
    if (!current?.id || busy) return;
    const confirmed = await confirm({
      title: "删除环境？",
      message: `删除环境“${current.name}”？`,
      confirmLabel: "删除",
      tone: "danger",
    });
    if (!confirmed) return;
    setBusy(true);
    try {
      const outcome = await deleteEnvironment(current.id);
      if (outcome.status !== "success") return;
      loadedIdRef.current = null;
      setDraftSafe(null);
      setSelectedId(null);
      setBaseSafe(null);
      setConflictsSafe([]);
    } finally {
      setBusy(false);
    }
  };

  if (!open) return null;

  return (
    <Modal onClose={() => setOpen(false)} title="环境变量" subtitle="环境可切换，变量优先级：运行时 > 环境 > 集合 > 全局" size="2xl">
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
              {conflicts.length > 0 ? (
                <div className="mb-3 rounded-md border border-amber-400/30 bg-amber-400/5 px-3 py-2 text-ui-xs text-amber-500">
                  <div className="flex items-start gap-2">
                    <AlertTriangle size={13} className="mt-0.5 shrink-0" />
                    <span className="min-w-0 flex-1">
                      远端已更新，以下配置与本地草稿冲突：<span className="font-mono">{conflicts.join("、")}</span>。其余远端修改已自动合并；冲突解决前无法普通保存。
                    </span>
                  </div>
                  <div className="mt-2 flex items-center justify-end gap-2">
                    <button className="btn h-6 px-2 text-ui-xs" disabled={busy} onClick={() => void reloadRemote()}>
                      重新加载远端
                    </button>
                    <button className="btn h-6 px-2 text-ui-xs" disabled={busy} onClick={() => void save(true)}>
                      保留我的（覆盖远端）
                    </button>
                  </div>
                </div>
              ) : null}

              <div className="mb-3 flex items-center gap-2">
                <input className="input max-w-[260px] font-medium" value={draft.name} onChange={(event) => setDraftSafe({ ...draft, name: event.target.value })} placeholder="环境名称" />
                <button className="btn btn-outline h-7" onClick={() => setActiveEnv(draft.id)} disabled={!draft.id}>
                  设为当前
                </button>
                {selected ? <span className="text-ui-xs text-[var(--text-faint)]">{selected.variables.length} 个变量</span> : null}
              </div>

              <div className="min-h-0 flex-1 overflow-auto scroll-thin">
                <VariablesEditor
                  variables={draft.variables}
                  onChange={(variables) => setDraftSafe({ ...draft, variables })}
                  emptyHint="还没有变量，添加一个或创建新环境。"
                />
                <div className="mt-2 text-ui-xs text-[var(--text-faint)]">变量优先级：运行时 &gt; 环境 &gt; 集合 &gt; 全局；标记为加密的变量在历史中会被脱敏。</div>
              </div>

              <div className="mt-3 flex items-center justify-between">
                <button className="btn btn-ghost h-7 text-[var(--danger)]" onClick={remove} disabled={!draft.id || busy}>
                  删除环境
                </button>
                <div className="flex gap-2">
                  <button className="btn btn-outline h-7" onClick={() => setOpen(false)}>关闭</button>
                  <button
                    className="btn btn-primary h-7"
                    onClick={() => void save()}
                    disabled={busy || Boolean(variableError) || conflicts.length > 0}
                  >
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
