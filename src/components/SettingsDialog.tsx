import { useEffect, useRef, useState, type ReactNode } from "react";
import { CheckCircle2, Database, DownloadCloud, FolderOpen, Info, RefreshCw, Settings2, ShieldAlert, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { useAppStore } from "../store";
import { backend, errorMessage } from "../lib/ipc";
import { installUpdateWithBackup, type InstallableUpdate } from "../lib/updateFlow";
import { formatBytes, formatDateTime } from "../lib/utils";
import {
  cloneVariableList,
  reconcileVariableDraftState,
  variableList,
  variableListsEqual,
} from "../lib/variableDrafts";
import { validateVariables } from "../lib/variables";
import type { KeyValue } from "../types";
import { useConfirm } from "./ConfirmDialog";
import { Modal } from "./Modal";
import { Select } from "./Select";
import { VariablesEditor } from "./VariablesEditor";

type Section = "general" | "network" | "data" | "updates" | "about";

type AvailableUpdate = InstallableUpdate & {
  version: string;
  date?: string;
  body?: string;
};

const sections: Array<{ value: Section; label: string; icon: typeof Settings2 }> = [
  { value: "general", label: "通用", icon: Settings2 },
  { value: "network", label: "网络", icon: ShieldAlert },
  { value: "data", label: "数据", icon: Database },
  { value: "updates", label: "更新", icon: DownloadCloud },
  { value: "about", label: "关于", icon: Info },
];

export function SettingsDialog() {
  const open = useAppStore((state) => state.settingsOpen);
  const setOpen = useAppStore((state) => state.setSettingsOpen);
  const settings = useAppStore((state) => state.settings);
  const info = useAppStore((state) => state.info);
  const backups = useAppStore((state) => state.backups);
  const updateSettings = useAppStore((state) => state.updateSettings);
  const loadBackups = useAppStore((state) => state.loadBackups);
  const createBackup = useAppStore((state) => state.createBackup);
  const restoreBackup = useAppStore((state) => state.restoreBackup);
  const deleteBackup = useAppStore((state) => state.deleteBackup);
  const resetData = useAppStore((state) => state.resetData);
  const reloadSettings = useAppStore((state) => state.reloadSettings);
  const saveGlobalVariables = useAppStore((state) => state.saveGlobalVariables);
  const { confirm } = useConfirm();
  const [section, setSection] = useState<Section>("general");
  const [available, setAvailable] = useState<AvailableUpdate | null>(null);
  const [checking, setChecking] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [progress, setProgress] = useState<string>("");
  const [globalDraft, setGlobalDraft] = useState<KeyValue[]>([]);
  const [globalConflicts, setGlobalConflicts] = useState<string[]>([]);
  const [savingGlobals, setSavingGlobals] = useState(false);
  const [backupBusy, setBackupBusy] = useState<string | null>(null);
  const [resetting, setResetting] = useState(false);
  // The store's settings.globalVariablesRevision is the single source of truth
  // for the expected revision; refs mirror the live editor state for merging.
  const globalDraftRef = useRef<KeyValue[]>([]);
  const globalBaseRef = useRef<KeyValue[]>([]);
  const globalConflictsRef = useRef<string[]>([]);
  const globalReadyRef = useRef(false);

  const setGlobalDraftSafe = (next: KeyValue[]) => {
    globalDraftRef.current = next;
    setGlobalDraft(next);
  };
  const setGlobalConflictsSafe = (next: string[]) => {
    globalConflictsRef.current = next;
    setGlobalConflicts(next);
  };
  const resetGlobalEditor = (variables: KeyValue[]) => {
    const snapshot = cloneVariableList(variables);
    globalBaseRef.current = cloneVariableList(snapshot);
    globalReadyRef.current = true;
    setGlobalDraftSafe(snapshot);
    setGlobalConflictsSafe([]);
  };

  useEffect(() => {
    if (open) void loadBackups();
  }, [open, loadBackups]);

  useEffect(() => {
    if (!open) {
      globalReadyRef.current = false;
      return;
    }
    if (globalReadyRef.current) return;
    resetGlobalEditor(variableList(useAppStore.getState().settings.globalVariables));
  }, [open]);

  // Reconcile external global variable changes (scripts, other dialogs) with
  // the local draft while the settings dialog is open.
  useEffect(() => {
    if (!open || !globalReadyRef.current) return;
    const remote = variableList(settings.globalVariables);
    if (variableListsEqual(globalBaseRef.current, remote)) return;
    const reconciled = reconcileVariableDraftState(
      { base: globalBaseRef.current, draft: globalDraftRef.current, conflicts: globalConflictsRef.current },
      remote,
    );
    globalBaseRef.current = cloneVariableList(remote);
    setGlobalDraftSafe(reconciled.draft);
    setGlobalConflictsSafe(reconciled.conflicts);
  }, [open, settings.globalVariables]);

  const reloadGlobalRemote = async () => {
    try {
      await reloadSettings();
    } catch (caught) {
      toast.error(errorMessage(caught));
      return;
    }
    const remote = variableList(useAppStore.getState().settings.globalVariables);
    resetGlobalEditor(remote);
  };

  const saveGlobals = async (force = false) => {
    const draft = globalDraftRef.current;
    const validationError = validateVariables(draft);
    if (validationError) {
      toast.error(validationError);
      return;
    }
    if (!force && globalConflictsRef.current.length > 0) return;
    setSavingGlobals(true);
    try {
      const latestRevision = Number(useAppStore.getState().settings.globalVariablesRevision ?? 1) || 1;
      const saved = await saveGlobalVariables(cloneVariableList(draft), latestRevision);
      resetGlobalEditor(saved.variables);
    } catch (caught) {
      const message = errorMessage(caught);
      const match = /CONFLICT:(\d+)/.exec(message);
      if (match) {
        try {
          await reloadSettings();
        } catch (reloadError) {
          toast.error(errorMessage(reloadError));
        }
        const remote = variableList(useAppStore.getState().settings.globalVariables);
        const reconciled = reconcileVariableDraftState(
          { base: globalBaseRef.current, draft: globalDraftRef.current, conflicts: globalConflictsRef.current },
          remote,
        );
        globalBaseRef.current = cloneVariableList(remote);
        setGlobalDraftSafe(reconciled.draft);
        setGlobalConflictsSafe(reconciled.conflicts);
        if (reconciled.conflicts.length === 0) {
          // Remote changes were disjoint from local edits; retry once with the
          // refreshed revision so the merged result is saved.
          try {
            const retryRevision = Number(useAppStore.getState().settings.globalVariablesRevision ?? 1) || 1;
            const saved = await saveGlobalVariables(cloneVariableList(reconciled.draft), retryRevision);
            resetGlobalEditor(saved.variables);
          } catch (retryError) {
            const retryMessage = errorMessage(retryError);
            toast.error(
              /CONFLICT:(\d+)/.test(retryMessage) ? "全局变量已在别处更新，请处理冲突" : retryMessage,
            );
          }
        } else {
          toast.warning("全局变量已在别处更新，请处理冲突");
        }
      } else {
        toast.error(message);
      }
    } finally {
      setSavingGlobals(false);
    }
  };

  const patch = (key: string, value: unknown) => void updateSettings(key, value);

  if (!open) return null;

  return (
    <Modal onClose={() => setOpen(false)} title="设置" subtitle="本地优先，所有数据保存在你的电脑上" size="2xl">
      <div className="flex min-h-[480px] gap-4">
        <div className="w-[160px] shrink-0 border-r border-[var(--border)] pr-3">
          {sections.map((item) => {
            const Icon = item.icon;
            return (
              <button
                key={item.value}
                className={`mb-0.5 flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-ui-sm ${section === item.value ? "bg-[var(--panel-3)] text-[var(--text)]" : "text-[var(--text-soft)] hover:bg-[var(--panel-2)]"}`}
                onClick={() => setSection(item.value)}
              >
                <Icon size={13} /> {item.label}
              </button>
            );
          })}
        </div>

        <div className="min-w-0 flex-1 overflow-auto scroll-thin pr-1">
          {section === "general" ? (
            <div className="space-y-4">
              <Group title="外观">
                <Row label="主题">
                  <div className="w-40">
                    <Select
                      value={String(settings.theme ?? "dark")}
                      onChange={(value) => patch("theme", value)}
                      options={[
                        { value: "dark", label: "深色" },
                        { value: "light", label: "浅色" },
                        { value: "system", label: "跟随系统" },
                      ]}
                      ariaLabel="主题"
                    />
                  </div>
                </Row>
                <Row label="界面字体大小" hint="整体放大界面文字，代码编辑器同步缩放">
                  <div className="w-40">
                    <Select
                      value={String(settings.fontScale ?? "large")}
                      onChange={(value) => patch("fontScale", value)}
                      options={[
                        { value: "small", label: "小" },
                        { value: "normal", label: "标准" },
                        { value: "large", label: "大" },
                        { value: "xlarge", label: "特大" },
                      ]}
                      ariaLabel="界面字体大小"
                    />
                  </div>
                </Row>
                <Row label="紧凑模式">
                  <input type="checkbox" className="h-4 w-4 accent-[var(--accent)]" checked={Boolean(settings.compact)} onChange={(event) => patch("compact", event.target.checked)} />
                </Row>
              </Group>
              <Group title="启动">
                <Row label="启动时自动检查更新">
                  <input type="checkbox" className="h-4 w-4 accent-[var(--accent)]" checked={Boolean(settings.autoCheckUpdates ?? true)} onChange={(event) => patch("autoCheckUpdates", event.target.checked)} />
                </Row>
                <Row label="开机自启动">
                  <input type="checkbox" className="h-4 w-4 accent-[var(--accent)]" checked={Boolean(settings.autoStart)} onChange={(event) => patch("autoStart", event.target.checked)} />
                </Row>
              </Group>
            </div>
          ) : null}

          {section === "network" ? (
            <div className="space-y-4">
              <Group title="默认请求设置">
                <Row label="请求超时（秒）">
                  <input className="input w-32" type="number" min={1} max={600} value={Number(settings.defaultTimeoutSec ?? 30)} onChange={(event) => patch("defaultTimeoutSec", Number(event.target.value) || 30)} />
                </Row>
                <Row label="连接超时（秒）">
                  <input className="input w-32" type="number" min={1} max={120} value={Number(settings.defaultConnectTimeoutSec ?? 10)} onChange={(event) => patch("defaultConnectTimeoutSec", Number(event.target.value) || 10)} />
                </Row>
                <Row label="校验 TLS 证书">
                  <input type="checkbox" className="h-4 w-4 accent-[var(--accent)]" checked={Boolean(settings.defaultVerifyTls ?? true)} onChange={(event) => patch("defaultVerifyTls", event.target.checked)} />
                </Row>
                <Row label="默认 User-Agent">
                  <input className="input w-72 font-mono text-ui-xs" value={String(settings.userAgent ?? "")} onChange={(event) => patch("userAgent", event.target.value)} placeholder="ApiLite/0.1.0" />
                </Row>
              </Group>
              <Group title="代理">
                <Row label="HTTP / SOCKS5 代理">
                  <input className="input w-72 font-mono text-ui-xs" value={String(settings.proxy ?? "")} onChange={(event) => patch("proxy", event.target.value)} placeholder="http://127.0.0.1:7890" />
                </Row>
                <p className="px-1 text-ui-xs leading-relaxed text-[var(--text-faint)]">代理用于所有未单独覆盖的 HTTP 请求。WebSocket 代理计划在后续版本支持。</p>
              </Group>
            </div>
          ) : null}

          {section === "data" ? (
            <div className="space-y-4">
              <Group title="数据位置">
                <div className="space-y-1.5 rounded-md border border-[var(--border)] bg-[var(--panel-2)] px-3 py-2 font-mono text-ui-xs text-[var(--text-soft)]">
                  <div>数据目录：{info?.dataDir ?? "—"}</div>
                  <div>数据库：{info?.dbPath ?? "—"}</div>
                  <div>备份目录：{info?.backupsDir ?? "—"}</div>
                </div>
                <div className="flex gap-2">
                  <button className="btn btn-outline h-7" onClick={() => void backend.openFolder("data")}>
                    <FolderOpen size={12} /> 打开数据目录
                  </button>
                  <button className="btn btn-outline h-7" onClick={() => void backend.openFolder("logs")}>
                    <FolderOpen size={12} /> 打开日志目录
                  </button>
                  <button
                    className="btn btn-outline h-7"
                    onClick={() => {
                      void backend
                        .clearTemp()
                        .then((count) => toast.success(`已清理 ${count} 个临时响应文件`))
                        .catch((error) => toast.error(errorMessage(error)));
                    }}
                  >
                    <Trash2 size={12} /> 清理临时响应
                  </button>
                </div>
              </Group>

              <Group title="历史记录">
                <Row label="保存详情">
                  <select
                    className="select h-7 w-48"
                    value={String(settings.historyDetailLevel ?? "redacted")}
                    onChange={(event) => patch("historyDetailLevel", event.target.value)}
                  >
                    <option value="redacted">脱敏（推荐）</option>
                    <option value="metadata">仅元数据</option>
                  </select>
                </Row>
                <p className="px-1 text-ui-xs leading-relaxed text-[var(--text-faint)]">
                  脱敏模式会隐藏敏感请求头、URL 参数、认证信息和请求体；仅元数据只保留方法、状态码、耗时、响应大小、时间与记录 ID，不保存 URL（协议、主机、路径、查询、片段）、请求名、请求头、请求体、响应内容与断言。
                </p>
              </Group>

              <Group title="全局变量">
                <p className="mb-2 px-1 text-ui-xs leading-relaxed text-[var(--text-faint)]">
                  全局变量对所有请求可用（优先级低于环境与集合），标为加密的值会进入历史脱敏范围。
                </p>
                {globalConflicts.length > 0 ? (
                  <div className="mb-2 rounded-md border border-amber-400/30 bg-amber-400/5 px-3 py-2 text-ui-xs text-amber-500">
                    <div className="min-w-0">
                      远端全局变量已更新，以下变量与本地草稿冲突：<span className="font-mono break-all">{globalConflicts.join("、")}</span>。其余远端修改已自动合并，冲突解决前无法普通保存。
                    </div>
                    <div className="mt-2 flex items-center justify-end gap-2">
                      <button className="btn h-6 px-2 text-ui-xs" disabled={savingGlobals} onClick={() => void reloadGlobalRemote()}>
                        重新加载远端
                      </button>
                      <button className="btn h-6 px-2 text-ui-xs" disabled={savingGlobals} onClick={() => void saveGlobals(true)}>
                        保留我的（覆盖远端）
                      </button>
                    </div>
                  </div>
                ) : null}
                <VariablesEditor variables={globalDraft} onChange={setGlobalDraftSafe} emptyHint="暂无全局变量" />
                <div className="mt-2 flex justify-end">
                  <button
                    className="btn btn-primary h-7"
                    disabled={savingGlobals || Boolean(validateVariables(globalDraft)) || globalConflicts.length > 0}
                    onClick={() => void saveGlobals()}
                  >
                    保存全局变量
                  </button>
                </div>
              </Group>

              <Group title="备份">
                <p className="mb-2 px-1 text-ui-xs leading-relaxed text-[var(--text-faint)]">
                  普通备份会按数量自动轮转；恢复操作前会自动生成 pre-restore-* 安全快照；“迁移前备份”是数据库升级前的完整副本，可能包含脱敏前的历史与凭据，仅用于回滚，不会自动删除。
                </p>
                <div className="mb-2 flex items-center gap-2">
                  <button className="btn btn-outline h-7" onClick={() => void createBackup()}>
                    <Database size={12} /> 立即备份
                  </button>
                  <button className="btn btn-ghost h-7" onClick={() => void loadBackups()}>
                    <RefreshCw size={12} /> 刷新
                  </button>
                </div>
                <div className="max-h-[180px] overflow-auto scroll-thin rounded-md border border-[var(--border)]">
                  {backups.map((backup) => (
                    <div
                      key={backup.path}
                      className={`flex items-center gap-2 border-b border-[var(--border)]/60 px-2.5 py-1.5 last:border-0 ${backup.unreadable ? "opacity-60" : ""}`}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5 truncate font-mono text-ui-xs text-[var(--text-soft)]">
                          {backup.name}
                          {backup.isMigration ? (
                            <span className="rounded bg-amber-400/15 px-1 text-ui-2xs text-amber-500" title="数据库升级前自动生成，不会自动清理">
                              迁移前
                            </span>
                          ) : null}
                          {backup.isRestoreSafety ? (
                            <span
                              className="rounded bg-sky-400/15 px-1 text-ui-2xs text-sky-500"
                              title="恢复操作前自动生成的完整数据库快照，不会自动清理"
                            >
                              恢复前
                            </span>
                          ) : null}
                          {backup.containsLegacyHistory ? (
                            <span
                              className="rounded bg-rose-400/15 px-1 text-ui-2xs text-rose-500"
                              title="含旧版历史记录，可能包含明文秘密"
                            >
                              敏感
                            </span>
                          ) : null}
                          {backup.unreadable ? (
                            <span className="rounded bg-rose-400/15 px-1 text-ui-2xs text-rose-500" title="备份文件无法读取或已损坏">
                              无法读取
                            </span>
                          ) : null}
                        </div>
                        <div className="text-ui-xs text-[var(--text-faint)]">
                          {formatBytes(backup.size)} · {formatDateTime(backup.modified ?? "")}
                          {backup.isMigration &&
                          backup.modified &&
                          Date.now() - new Date(backup.modified).getTime() > 30 * 24 * 3600 * 1000 ? (
                            <span className="ml-1 text-amber-500">· 已超过 30 天，可清理</span>
                          ) : null}
                        </div>
                      </div>
                      <button
                        className="btn h-6 px-2 text-ui-xs"
                        disabled={backup.unreadable || backupBusy !== null || resetting}
                        title={backup.unreadable ? "无法读取的备份已禁用" : undefined}
                        onClick={() => {
                          void (async () => {
                            if (backup.unreadable || backupBusy !== null || resetting) return;
                            const sensitive = Boolean(
                              backup.requiresConfirmation ?? (backup.containsLegacyHistory || backup.isMigration),
                            );
                            const message = sensitive
                              ? `备份 ${backup.name} 属于迁移前备份、旧版敏感备份或包含旧版历史记录，可能包含明文秘密，需要显式确认。恢复前会自动生成当前数据库的安全快照；恢复后旧历史会再次被阻断并要求处置。确定恢复？`
                              : "恢复此备份？恢复前会自动生成当前数据库的安全快照，然后应用重启。";
                            const confirmed = await confirm({
                              title: "恢复备份？",
                              message,
                              detail: backup.name,
                              confirmLabel: "恢复",
                              tone: sensitive ? "danger" : "warning",
                            });
                            if (confirmed) {
                              setBackupBusy(`restore:${backup.name}`);
                              try {
                                await restoreBackup(backup.name, sensitive);
                              } finally {
                                setBackupBusy(null);
                              }
                            }
                          })();
                        }}
                      >
                        恢复
                      </button>
                      <button
                        className="btn h-6 px-2 text-ui-xs text-[var(--danger)]"
                        title="永久删除"
                        disabled={backup.unreadable || backupBusy !== null || resetting}
                        onClick={() => {
                          void (async () => {
                            if (backup.unreadable || backupBusy !== null || resetting) return;
                            const important = backup.isMigration || backup.containsLegacyHistory || backup.isRestoreSafety;
                            const message = important
                              ? `永久删除备份 ${backup.name}？它是升级/恢复前的完整数据库副本，可能包含脱敏前的历史与凭据，删除后无法恢复。`
                              : `永久删除备份 ${backup.name}？此操作不可撤销。`;
                            const confirmed = await confirm({
                              title: "删除备份？",
                              message,
                              detail: backup.name,
                              confirmLabel: "删除",
                              tone: "danger",
                            });
                            if (!confirmed) return;
                            if (important) {
                              const again = await confirm({
                                title: "再次确认删除重要备份？",
                                message: "再次确认：这是重要的数据库回滚副本，确定永久删除？",
                                detail: backup.name,
                                confirmLabel: "永久删除",
                                tone: "danger",
                              });
                              if (!again) return;
                            }
                            setBackupBusy(`delete:${backup.name}`);
                            try {
                              await deleteBackup(backup.name);
                            } finally {
                              setBackupBusy(null);
                            }
                          })();
                        }}
                      >
                        <Trash2 size={11} />
                      </button>
                    </div>
                  ))}
                  {!backups.length ? <div className="px-3 py-3 text-ui-xs text-[var(--text-faint)]">暂无备份</div> : null}
                </div>
              </Group>

              <Group title="危险操作">
                <div className="flex items-start justify-between gap-4 rounded-md border border-[var(--danger)]/25 bg-[var(--danger)]/5 px-3 py-2">
                  <div>
                    <div className="text-ui-sm text-[var(--text)]">清空本地数据</div>
                    <div className="mt-0.5 text-ui-xs leading-relaxed text-[var(--text-faint)]">删除数据库、备份与临时响应文件。应用会重启并恢复示例数据。</div>
                  </div>
                  <button
                    className="btn h-7 shrink-0 border border-[var(--danger)]/30 text-[var(--danger)]"
                    disabled={resetting || backupBusy !== null}
                    onClick={() => {
                      void (async () => {
                        if (resetting || backupBusy !== null) return;
                        const confirmed = await confirm({
                          title: "清空所有本地数据？",
                          message: "确定清空所有本地数据？此操作不可撤销。",
                          confirmLabel: "清空",
                          tone: "danger",
                        });
                        if (!confirmed) return;
                        setResetting(true);
                        try {
                          await resetData();
                        } finally {
                          setResetting(false);
                        }
                      })();
                    }}
                  >
                    <Trash2 size={12} /> 清空
                  </button>
                </div>
              </Group>
            </div>
          ) : null}

          {section === "updates" ? (
            <div className="space-y-4">
              <Group title="版本">
                <Row label="当前版本">
                  <span className="font-mono text-ui-sm text-[var(--text-soft)]">v{info?.version ?? "0.1.0"}</span>
                </Row>
                <Row label="自动检查">
                  <input type="checkbox" className="h-4 w-4 accent-[var(--accent)]" checked={Boolean(settings.autoCheckUpdates ?? true)} onChange={(event) => patch("autoCheckUpdates", event.target.checked)} />
                </Row>
                <div className="flex items-center gap-2 pt-1">
                  <button
                    className="btn btn-primary h-7"
                    disabled={checking || installing}
                    onClick={async () => {
                      setChecking(true);
                      try {
                        const { check } = await import("@tauri-apps/plugin-updater");
                        const update = await check();
                        if (update) {
                          setAvailable(update as unknown as AvailableUpdate);
                          toast.success(`发现新版本 v${update.version}`, {
                            description: "应用内更新会先备份数据库，备份失败将中止安装。",
                          });
                        } else {
                          setAvailable(null);
                          toast.success("已是最新版本");
                        }
                      } catch (error) {
                        toast.error("检查更新失败", { description: errorMessage(error) });
                      } finally {
                        setChecking(false);
                      }
                    }}
                  >
                    <RefreshCw size={12} className={checking ? "animate-spin" : ""} />
                    {checking ? "检查中…" : "检查更新"}
                  </button>
                  <span className="text-ui-xs text-[var(--text-faint)]">更新源在构建时配置，使用签名校验。</span>
                </div>
                {available ? (
                  <div className="mt-3 rounded-md border border-[var(--accent)]/30 bg-[var(--accent)]/5 px-3 py-3">
                    <div className="flex items-center justify-between gap-3">
                      <div>
                        <div className="text-ui-sm font-semibold text-[var(--text)]">
                          新版本 v{available.version}
                        </div>
                        <div className="mt-0.5 text-ui-xs text-[var(--text-faint)]">
                          {available.date ? `发布于 ${formatDateTime(available.date)}` : "已通过签名校验的更新包"}
                        </div>
                      </div>
                      <button
                        className="btn btn-primary h-7 shrink-0"
                        disabled={installing}
                        onClick={async () => {
                          setInstalling(true);
                          setProgress("准备备份…");
                          try {
                            const result = await installUpdateWithBackup(available, {
                              createBackup: async () => {
                                const outcome = await createBackup();
                                return outcome.status === "success" ? outcome.value : null;
                              },
                              onProgress: setProgress,
                              onInstalled: async () => {
                                toast.success("更新已安装，正在重启…");
                                const { relaunch } = await import("@tauri-apps/plugin-process");
                                await relaunch();
                              },
                            });
                            if (result.status === "backup-failed") {
                              setInstalling(false);
                              setProgress("");
                              toast.error("备份失败，已中止更新安装，请检查后重试");
                            }
                          } catch (error) {
                            setInstalling(false);
                            setProgress("");
                            toast.error("安装更新失败", { description: errorMessage(error) });
                          }
                        }}
                      >
                        <DownloadCloud size={12} /> {installing ? "安装中…" : "下载并安装"}
                      </button>
                    </div>
                    {available.body ? (
                      <pre className="mt-2 max-h-28 overflow-auto whitespace-pre-wrap break-words text-ui-xs leading-relaxed text-[var(--text-soft)]">
                        {available.body}
                      </pre>
                    ) : null}
                    {installing && progress ? (
                      <div className="mt-2 text-ui-xs text-[var(--accent)]">{progress}</div>
                    ) : null}
                  </div>
                ) : null}
              </Group>
              <Group title="安装方式">
                <div className="flex items-start gap-2 rounded-md border border-emerald-500/20 bg-emerald-500/5 px-3 py-2 text-ui-xs leading-relaxed text-[var(--text-soft)]">
                  <CheckCircle2 size={13} className="mt-0.5 shrink-0 text-emerald-400" />
                  使用 NSIS 用户级安装，无需管理员权限。升级会保留集合、环境、历史与设置。应用内“下载并安装”会先备份数据库，备份失败会中止安装；从 GitHub Releases 手动下载安装包升级不会自动备份，请先在“数据 → 备份”中手动备份。
                </div>
              </Group>
              <Group title="更新密钥">
                <p className="px-1 text-ui-xs leading-relaxed text-[var(--text-faint)]">
                  Tauri 要求更新包使用 minisign 签名。发布时由私钥签名，应用用内置公钥校验。私钥仅保存在发布机器。
                </p>
              </Group>
            </div>
          ) : null}

          {section === "about" ? (
            <div className="space-y-4">
              <div className="flex items-start gap-3 rounded-lg border border-[var(--border)] bg-[var(--panel-2)] px-4 py-3">
                <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-[var(--accent)]/15 font-mono text-ui-lg font-bold text-[var(--accent)]">A</div>
                <div>
                  <div className="text-ui-md font-semibold text-[var(--text)]">ApiLite</div>
                  <div className="text-ui-xs text-[var(--text-faint)]">本地优先的 API 调用工具 · v{info?.version ?? "0.1.0"}</div>
                  <div className="mt-1 font-mono text-ui-xs text-[var(--text-faint)]">{info?.platform} {info?.arch} · Rust + Tauri + React</div>
                </div>
              </div>
              <div className="rounded-md border border-[var(--border)] px-3 py-2 text-ui-xs leading-relaxed text-[var(--text-faint)]">
                <p>HTTP 引擎：reqwest · 脚本：QuickJS · 存储：SQLite · 更新：Tauri Updater + minisign。</p>
                <p className="mt-1">所有请求从本机直接发出；不经过任何中转服务器。敏感环境变量使用 Windows DPAPI 加密。</p>
              </div>
            </div>
          ) : null}
        </div>
      </div>
    </Modal>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section>
      <h3 className="mb-2 text-ui-xs font-semibold uppercase tracking-[0.12em] text-[var(--text-faint)]">{title}</h3>
      <div className="space-y-2">{children}</div>
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-4 rounded-md px-1 py-1">
      <div className="w-[188px] shrink-0">
        <span className="block whitespace-nowrap text-ui-sm text-[var(--text-soft)]">{label}</span>
        {hint ? <span className="mt-0.5 block text-ui-2xs leading-relaxed text-[var(--text-faint)]">{hint}</span> : null}
      </div>
      {children}
    </div>
  );
}
