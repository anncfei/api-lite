import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { openPath, openUrl } from "@tauri-apps/plugin-opener";
import type {
  AppInfo,
  BackupInfo,
  Collection,
  Environment,
  HistoryEntry,
  HttpEvent,
  KeyValue,
  LegacyHistoryStatus,
  RequestDoc,
  RestoreBackupResult,
  RunnerCancelled,
  RunnerRecentSummary,
  RunnerReportOptions,
  RunnerRunPlan,
  RunnerSnapshot,
  RunnerStarted,
  RunnerWorkspace,
  ScriptOutcome,
  SendArgs,
  SettingsMap,
  VariableApplyResult,
  VariableScope,
  WsConnectArgs,
  WsEvent,
} from "../types";

export { isTauri };

export function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

export async function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}

export async function getAppVersion(): Promise<string> {
  try {
    return await getVersion();
  } catch {
    return "0.1.0";
  }
}

export const backend = {
  appInfo,
  listCollections: () => invoke<Collection[]>("collections_list"),
  saveCollection: (collection: Collection) => invoke<Collection>("collection_save", { data: collection }),
  deleteCollection: (id: string) => invoke<void>("collection_delete", { id }),
  listRequests: () => invoke<RequestDoc[]>("requests_list"),
  saveRequest: (request: RequestDoc) => invoke<RequestDoc>("request_save", { data: request }),
  deleteRequest: (id: string) => invoke<void>("request_delete", { id }),
  listEnvironments: () => invoke<Environment[]>("environments_list"),
  saveEnvironment: (environment: Environment) => invoke<Environment>("environment_save", { data: environment }),
  deleteEnvironment: (id: string) => invoke<void>("environment_delete", { id }),
  applyVariables: (
    scope: VariableScope,
    id: string | null,
    set: Record<string, string>,
    removed: string[],
    secretUpdates: string[] = [],
  ) => invoke<VariableApplyResult>("variables_apply", { scope, id, set, removed, secretUpdates }),
  getSettings: () => invoke<SettingsMap>("settings_get"),
  setSetting: (key: string, value: unknown) =>
    invoke<SettingsMap>("settings_set", { patch: { [key]: value } }),
  saveGlobalVariables: (variables: KeyValue[], expectedRevision?: number) =>
    invoke<{ variables: KeyValue[]; revision: number }>("save_global_variables", {
      variables,
      expectedRevision: expectedRevision ?? null,
    }),
  listHistory: (limit = 200, offset = 0, search?: string) =>
    invoke<HistoryEntry[]>("history_list", { limit, offset, query: search ?? null }),
  deleteHistory: (id: string) => invoke<void>("history_delete", { id }),
  clearHistory: () => invoke<void>("history_clear"),
  createBackup: () => invoke<BackupInfo>("backup_create"),
  createSensitiveBackup: () => invoke<{ path: string; name: string }>("backup_create_sensitive"),
  listBackups: () => invoke<BackupInfo[]>("backup_list"),
  deleteBackup: (name: string) => invoke<void>("backup_delete", { name }),
  restoreBackup: (name: string, acknowledgeLegacy = false) =>
    invoke<RestoreBackupResult>("backup_restore", { name, acknowledgeLegacy }),
  legacyHistoryStatus: () => invoke<LegacyHistoryStatus>("legacy_history_status"),
  resolveLegacyHistory: (action: "clear" | "downgrade") =>
    invoke<void>("resolve_legacy_history", { action }),
  resetData: () => invoke<void>("data_reset"),
  openFolder: (kind: "data" | "logs" | "backups" | "temp") => invoke<void>("open_folder", { kind }),
  revealFile: (path: string) => invoke<void>("reveal_file", { path }),
  restart: () => invoke<void>("app_restart"),
  quit: () => invoke<void>("app_quit"),
  focusWindow: () => invoke<void>("window_focus"),
  cancelAllHttp: () => invoke<void>("http_cancel_all"),
  cancelHttp: (id: string) => invoke<void>("http_cancel", { id }),
  removeTemp: (id: string) => invoke<void>("temp_delete", { id }),
  clearTemp: () => invoke<number>("temp_clear"),
  runnerStart: (
    plan: RunnerRunPlan,
    workspace: RunnerWorkspace,
    reports: RunnerReportOptions = { jsonPath: null, junitPath: null, htmlPath: null },
  ) => invoke<RunnerStarted>("runner_start", { plan, workspace, reports }),
  runnerPoll: (runId: string) => invoke<RunnerSnapshot>("runner_poll", { runId }),
  runnerCancel: (runId: string) => invoke<RunnerCancelled>("runner_cancel", { runId }),
  runnerHistory: () => invoke<RunnerRecentSummary[]>("runner_history"),
  runScript: (args: {
    mode: string;
    code: string;
    request: RequestDoc;
    response?: {
      status: number;
      statusText: string;
      headers: Array<{ key: string; value: string }>;
      body: string;
    } | null;
    variables: Record<string, string>;
    envVars: Record<string, string>;
    collectionVars: Record<string, string>;
  }) => invoke<ScriptOutcome>("script_run", { args }),
};

export async function sendHttp(
  args: SendArgs,
  onEvent: (event: HttpEvent) => void,
): Promise<void> {
  const channel = new Channel<HttpEvent>();
  channel.onmessage = onEvent;
  await invoke<void>("http_send", { args, channel });
}

export async function connectWs(
  args: WsConnectArgs,
  onEvent: (event: WsEvent) => void,
): Promise<void> {
  const channel = new Channel<WsEvent>();
  channel.onmessage = onEvent;
  await invoke<void>("ws_connect", { args, channel });
}

export async function sendWs(id: string, kind: string, data: string): Promise<void> {
  await invoke<void>("ws_send", { id, kind, data });
}

export async function closeWs(id: string): Promise<void> {
  await invoke<void>("ws_close", { id });
}

export async function pickFile(options?: {
  multiple?: boolean;
  directory?: boolean;
  filters?: Array<{ name: string; extensions: string[] }>;
}): Promise<string[] | null> {
  if (!isTauri()) return null;
  const result = await openDialog({
    multiple: options?.multiple ?? false,
    directory: options?.directory ?? false,
    filters: options?.filters,
  });
  if (result == null) return null;
  return Array.isArray(result) ? result : [result];
}

export async function pickSavePath(options: {
  defaultPath?: string;
  filters?: Array<{ name: string; extensions: string[] }>;
}): Promise<string | null> {
  if (!isTauri()) return null;
  const result = await saveDialog({
    defaultPath: options.defaultPath,
    filters: options.filters,
  });
  return result ?? null;
}

export async function openExternal(url: string): Promise<void> {
  if (isTauri()) {
    await openUrl(url);
  } else {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

export async function revealPath(path: string): Promise<void> {
  if (isTauri()) {
    await openPath(path);
  }
}
