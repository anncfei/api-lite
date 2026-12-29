import { create } from "zustand";
import { toast } from "sonner";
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
  ResponseState,
  RestoreBackupResult,
  SettingsMap,
  SidebarTab,
  WsMessage,
} from "./types";
import { backend, closeWs, connectWs, errorMessage, sendHttp, sendWs } from "./lib/ipc";
import { buildSendArgs, defaultRequest } from "./lib/request";
import { base64ToBytes, clone, uid } from "./lib/utils";
import { bumpRevision } from "./lib/variableDrafts";
import { runSingleFlight, type ActionOutcome } from "./lib/singleFlight";
import { getDialogDepth } from "./lib/dialogStack";
import type { WsEvent } from "./types";

const streams = new Map<string, StreamState>();
const variableApplyQueues = new Map<string, Promise<void>>();

async function runAction<T>(
  keys: string | readonly string[],
  task: () => Promise<T>,
  formatError: (error: unknown) => string = errorMessage,
): Promise<ActionOutcome<T>> {
  try {
    const result = await runSingleFlight(keys, task);
    return result.status === "skipped" ? { status: "skipped" } : { status: "success", value: result.value };
  } catch (error) {
    toast.error(formatError(error));
    return { status: "failed", error };
  }
}

/**
 * Serialize script variable writes per scope target so deltas produced by
 * completed requests reach the backend in the order they were generated.
 */
export function enqueueVariableApply(key: string, task: () => Promise<void>): Promise<void> {
  const previous = variableApplyQueues.get(key) ?? Promise.resolve();
  const next = previous.then(task, task).catch(() => undefined);
  variableApplyQueues.set(key, next);
  void next.finally(() => {
    if (variableApplyQueues.get(key) === next) variableApplyQueues.delete(key);
  });
  return next;
}

async function reloadScope(reload: () => Promise<void>): Promise<void> {
  try {
    await reload();
  } catch (error) {
    toast.warning(`变量数据重新加载失败：${errorMessage(error)}`);
  }
}

function bumpEntities<T extends { id: string; revision?: number }>(items: T[], id: string, revision: number): T[] {
  let changed = false;
  const next = items.map((item) => {
    if (item.id !== id) return item;
    const bumped = bumpRevision(item, revision);
    if (bumped !== item) changed = true;
    return bumped;
  });
  return changed ? next : items;
}

interface StreamState {
  decoder: TextDecoder;
  isText: boolean;
  pending: string;
  chunks: Uint8Array[];
  receivedBytes: number;
  timer: ReturnType<typeof setTimeout> | null;
}

function isTextContentType(contentType?: string): boolean {
  if (!contentType) return true;
  const value = contentType.toLowerCase();
  return (
    value.startsWith("text/") ||
    value.includes("json") ||
    value.includes("xml") ||
    value.includes("javascript") ||
    value.includes("x-www-form-urlencoded") ||
    value.includes("graphql") ||
    value.includes("yaml") ||
    value.includes("csv")
  );
}

function streamContentType(headers: KeyValue[]): string | undefined {
  return headers.find((item) => item.key.toLowerCase() === "content-type")?.value;
}

function flushStream(tabId: string): void {
  const stream = streams.get(tabId);
  if (!stream) return;
  stream.timer = null;
  const pending = stream.pending;
  stream.pending = "";
  const store = useAppStore.getState();
  useAppStore.setState({
    tabs: updateTab(store.tabs, tabId, (current) => {
      if (!current.response || current.terminal) return current;
      return {
        ...current,
        response: {
          ...current.response,
          size: stream.receivedBytes,
          chunks: stream.isText ? current.response.chunks : stream.chunks,
          text: pending ? current.response.text + pending : current.response.text,
        },
      };
    }),
  });
}

export interface RequestTab {
  id: string;
  request: RequestDoc;
  dirty: boolean;
  response: ResponseState | null;
  sending: boolean;
  terminal: boolean;
  sendId?: string;
  runtimeVars: Record<string, string>;
  runtimeSecrets: Record<string, boolean>;
}

export interface WsState {
  connected: boolean;
  connecting: boolean;
  url: string;
  protocol: string | null;
  error?: string;
  sessionId?: string;
}

interface AppStore {
  bootstrapped: boolean;
  bootError?: string;
  info?: AppInfo;
  collections: Collection[];
  requests: RequestDoc[];
  environments: Environment[];
  settings: SettingsMap;
  history: HistoryEntry[];
  tabs: RequestTab[];
  activeTabId: string | null;
  sidebarTab: SidebarTab;
  search: string;
  commandOpen: boolean;
  settingsOpen: boolean;
  envOpen: boolean;
  importOpen: boolean;
  codeOpen: boolean;
  wsOpen: boolean;
  runnerOpen: boolean;
  pendingCloseId: string | null;
  backups: BackupInfo[];
  legacyHistory: LegacyHistoryStatus | null;
  conflict:
    | { kind: "collection"; draft: Collection; currentRevision: number }
    | { kind: "environment"; draft: Environment; currentRevision: number }
    | null;
  ws: WsState;
  wsMessages: WsMessage[];
  wsDropped: number;
  init: () => Promise<void>;
  reloadAll: () => Promise<void>;
  reloadCollections: () => Promise<void>;
  reloadRequests: () => Promise<void>;
  reloadEnvironments: () => Promise<void>;
  reloadSettings: () => Promise<void>;
  reloadHistory: (search?: string) => Promise<void>;
  resolveLegacyHistory: (action: "clear" | "downgrade") => Promise<ActionOutcome>;
  resolveConflict: (action: "reload" | "overwrite" | "cancel") => Promise<void>;
  clearHistory: () => Promise<ActionOutcome>;
  setSidebarTab: (tab: SidebarTab) => void;
  setSearch: (value: string) => void;
  setCommandOpen: (open: boolean) => void;
  setSettingsOpen: (open: boolean) => void;
  setEnvOpen: (open: boolean) => void;
  setImportOpen: (open: boolean) => void;
  setCodeOpen: (open: boolean) => void;
  setWsOpen: (open: boolean) => void;
  setRunnerOpen: (open: boolean) => void;
  clearWsMessages: () => void;
  openRequest: (id: string) => void;
  openHistory: (entry: HistoryEntry) => void;
  newRequest: (collectionId?: string | null) => void;
  closeTab: (id: string) => void;
  requestClose: (id: string) => void;
  confirmClose: () => void;
  cancelClose: () => void;
  setActiveTab: (id: string) => void;
  updateActiveRequest: (updater: (request: RequestDoc) => RequestDoc) => void;
  saveActive: () => Promise<void>;
  saveTab: (id: string) => Promise<boolean>;
  saveAndClose: () => Promise<void>;
  sendActive: () => Promise<void>;
  cancelActive: () => Promise<void>;
  updateSettings: (key: string, value: unknown) => Promise<void>;
  setActiveEnv: (id: string) => Promise<void>;
  saveGlobalVariables: (
    variables: KeyValue[],
    expectedRevision?: number,
  ) => Promise<{ variables: KeyValue[]; revision: number }>;
  saveCollection: (collection: Collection) => Promise<Collection | null>;
  deleteCollection: (id: string) => Promise<ActionOutcome>;
  deleteRequest: (id: string) => Promise<ActionOutcome>;
  saveEnvironment: (environment: Environment) => Promise<Environment | null>;
  deleteEnvironment: (id: string) => Promise<ActionOutcome>;
  loadBackups: () => Promise<void>;
  createBackup: () => Promise<ActionOutcome<BackupInfo>>;
  restoreBackup: (name: string, acknowledgeLegacy?: boolean) => Promise<ActionOutcome<RestoreBackupResult>>;
  deleteBackup: (name: string) => Promise<ActionOutcome>;
  resetData: () => Promise<ActionOutcome>;
  wsConnect: (args: { url: string; headers: Array<{ key: string; value: string }>; subprotocols: string[]; verifyTls: boolean; timeoutMs: number }) => Promise<void>;
  wsSend: (kind: string, data: string) => Promise<void>;
  wsClose: () => Promise<void>;
  handleHttpEvent: (tabId: string, event: HttpEvent) => void;
  handleWsEvent: (id: string, event: WsEvent) => void;
}

function initialResponse(startedAt: number): ResponseState {
  return {
    loading: true,
    status: 0,
    statusText: "",
    headers: [],
    url: "",
    httpVersion: "",
    durationMs: 0,
    size: 0,
    truncated: false,
    tests: [],
    chunks: [],
    text: "",
    startedAt,
  };
}

function updateTab(tabs: RequestTab[], id: string, updater: (tab: RequestTab) => RequestTab): RequestTab[] {
  return tabs.map((tab) => (tab.id === id ? updater(tab) : tab));
}

export function globalVariables(settings: SettingsMap): Array<{ key: string; value: string; enabled: boolean }> {
  const value = settings.globalVariables;
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is { key: string; value: string; enabled: boolean } =>
    Boolean(item && typeof item === "object" && "key" in item),
  );
}

export function mergeVariables(
  current: KeyValue[] | undefined,
  update: Record<string, string> | undefined,
  removed: string[] | undefined,
  secretKeys?: Set<string>,
): KeyValue[] {
  const removedKeys = new Set(removed ?? []);
  const result = (current ?? [])
    .filter((item) => !removedKeys.has(item.key))
    .map((item) => ({ ...item }));
  for (const [key, value] of Object.entries(update ?? {})) {
    if (removedKeys.has(key)) continue;
    const existing = result.find((item) => item.key === key);
    if (existing) {
      existing.value = value;
      existing.enabled = true;
      if (secretKeys?.has(key)) existing.secret = true;
    } else {
      result.push({ key, value, enabled: true, ...(secretKeys?.has(key) ? { secret: true } : {}) });
    }
  }
  return result;
}

export const WS_MAX_MESSAGES = 1000;
export const WS_MAX_BYTES = 8 * 1024 * 1024;

/** Bytes charged against the WS UI budget. Text is UTF-8; binary keeps base64 as the safer upper bound. */
export function wsMessageBytes(message: Pick<WsMessage, "kind" | "data" | "size">): number {
  if (message.kind === "binary") {
    return Math.max(message.size ?? 0, message.data.length);
  }
  return new TextEncoder().encode(message.data).length;
}

/** Append inbound/outbound messages and drop the oldest to stay inside the UI budget. */
export function appendWsMessages(
  current: WsMessage[],
  incoming: WsMessage[],
  maxMessages = WS_MAX_MESSAGES,
  maxBytes = WS_MAX_BYTES,
): { messages: WsMessage[]; dropped: number } {
  const messages = [...current, ...incoming];
  let bytes = messages.reduce((total, message) => total + wsMessageBytes(message), 0);
  let dropped = 0;
  while (messages.length > maxMessages || (bytes > maxBytes && messages.length > 0)) {
    const removed = messages.shift();
    if (!removed) break;
    bytes -= wsMessageBytes(removed);
    dropped += 1;
  }
  return { messages, dropped };
}

export const useAppStore = create<AppStore>((set, get) => ({
  bootstrapped: false,
  collections: [],
  requests: [],
  environments: [],
  settings: {},
  history: [],
  tabs: [],
  activeTabId: null,
  sidebarTab: "collections",
  search: "",
  commandOpen: false,
  settingsOpen: false,
  envOpen: false,
  importOpen: false,
  codeOpen: false,
  wsOpen: false,
  runnerOpen: false,
  pendingCloseId: null,
  backups: [],
  legacyHistory: null,
  conflict: null,
  ws: { connected: false, connecting: false, url: "", protocol: null },
  wsMessages: [],
  wsDropped: 0,

  init: async () => {
    if (get().bootstrapped) return;
    try {
      const [info, collections, requests, environments, settings, history, legacyHistory] = await Promise.all([
        backend.appInfo(),
        backend.listCollections(),
        backend.listRequests(),
        backend.listEnvironments(),
        backend.getSettings(),
        backend.listHistory(200, 0),
        backend.legacyHistoryStatus(),
      ]);
      set({ info, collections, requests, environments, settings, history, legacyHistory });
      const first = requests[0];
      if (first) {
        get().openRequest(first.id);
      } else {
        get().newRequest(collections[0]?.id ?? null);
      }
      set({ bootstrapped: true });
    } catch (error) {
      set({ bootError: errorMessage(error), bootstrapped: true });
    }
  },

  reloadAll: async () => {
    const [collections, requests, environments, settings] = await Promise.all([
      backend.listCollections(),
      backend.listRequests(),
      backend.listEnvironments(),
      backend.getSettings(),
    ]);
    set({ collections, requests, environments, settings });
  },
  reloadCollections: async () => set({ collections: await backend.listCollections() }),
  reloadRequests: async () => set({ requests: await backend.listRequests() }),
  reloadEnvironments: async () => set({ environments: await backend.listEnvironments() }),
  reloadSettings: async () => set({ settings: await backend.getSettings() }),
  reloadHistory: async (search) => set({ history: await backend.listHistory(200, 0, search) }),

  clearHistory: async () =>
    runAction(["history"], async () => {
      await backend.clearHistory();
      set({ history: [] });
    }),

  resolveLegacyHistory: async (action) =>
    runAction(["history"], async () => {
      await backend.resolveLegacyHistory(action);
      set({ legacyHistory: { pending: false, count: 0 } });
      await get().reloadHistory();
    }),

  resolveConflict: async (action) => {
    const conflict = get().conflict;
    if (!conflict) return;
    if (action === "cancel") {
      set({ conflict: null });
      return;
    }
    if (action === "reload") {
      if (conflict.kind === "collection") await get().reloadCollections();
      else await get().reloadEnvironments();
      set({ conflict: null });
      return;
    }
    try {
      if (conflict.kind === "collection") {
        const saved = await backend.saveCollection({ ...conflict.draft, revision: conflict.currentRevision });
        const collections = get().collections.some((item) => item.id === saved.id)
          ? get().collections.map((item) => (item.id === saved.id ? saved : item))
          : [...get().collections, saved];
        set({ collections, conflict: null });
        toast.success("集合已覆盖保存");
      } else {
        const saved = await backend.saveEnvironment({ ...conflict.draft, revision: conflict.currentRevision });
        const environments = get().environments.some((item) => item.id === saved.id)
          ? get().environments.map((item) => (item.id === saved.id ? saved : item))
          : [...get().environments, saved];
        set({ environments, conflict: null });
        toast.success("环境已覆盖保存");
      }
    } catch (error) {
      const match = /CONFLICT:(\d+)/.exec(errorMessage(error));
      if (match) {
        set({ conflict: { ...conflict, currentRevision: Number(match[1]) } });
        toast.error("配置再次发生冲突，请重新选择");
      } else {
        toast.error(errorMessage(error));
      }
    }
  },

  setSidebarTab: (sidebarTab) => set({ sidebarTab }),
  setSearch: (search) => set({ search }),
  setCommandOpen: (commandOpen) => {
    if (commandOpen && getDialogDepth() > 0) return;
    set({ commandOpen });
  },
  setSettingsOpen: (settingsOpen) => {
    if (!settingsOpen) return set({ settingsOpen: false });
    if (getDialogDepth() > 0) {
      if (!get().commandOpen) return;
      return set({ commandOpen: false, settingsOpen: true });
    }
    set({ settingsOpen: true });
  },
  setEnvOpen: (envOpen) => {
    if (!envOpen) return set({ envOpen: false });
    if (getDialogDepth() > 0) {
      if (!get().commandOpen) return;
      return set({ commandOpen: false, envOpen: true });
    }
    set({ envOpen: true });
  },
  setImportOpen: (importOpen) => {
    if (!importOpen) return set({ importOpen: false });
    if (getDialogDepth() > 0) {
      if (!get().commandOpen) return;
      return set({ commandOpen: false, importOpen: true });
    }
    set({ importOpen: true });
  },
  setCodeOpen: (codeOpen) => {
    if (!codeOpen) return set({ codeOpen: false });
    if (getDialogDepth() > 0) {
      if (!get().commandOpen) return;
      return set({ commandOpen: false, codeOpen: true });
    }
    set({ codeOpen: true });
  },
  setWsOpen: (wsOpen) => {
    if (!wsOpen) return set({ wsOpen: false });
    if (getDialogDepth() > 0) {
      if (!get().commandOpen) return;
      return set({ commandOpen: false, wsOpen: true });
    }
    set({ wsOpen: true });
  },
  setRunnerOpen: (runnerOpen) => {
    if (!runnerOpen) return set({ runnerOpen: false });
    if (getDialogDepth() > 0) {
      if (!get().commandOpen) return;
      return set({ commandOpen: false, runnerOpen: true });
    }
    set({ runnerOpen: true });
  },
  clearWsMessages: () => set({ wsMessages: [], wsDropped: 0 }),

  openRequest: (id) => {
    const state = get();
    const existing = state.tabs.find((tab) => tab.request.id === id);
    if (existing) {
      set({ activeTabId: existing.id });
      return;
    }
    const request = state.requests.find((item) => item.id === id);
    if (!request) return;
    const tab: RequestTab = {
      id: uid("tab"),
      request: clone(request),
      dirty: false,
      response: null,
      sending: false,
      terminal: false,
      runtimeVars: {},
      runtimeSecrets: {},
    };
    set({ tabs: [...state.tabs, tab], activeTabId: tab.id });
  },

  openHistory: (entry) => {
    const base = entry.request ? clone(entry.request) : defaultRequest();
    const url = entry.url ?? (entry.request ? entry.request.url : "");
    const name =
      entry.name ??
      entry.url ??
      (entry.detailLevel === "metadata" ? "仅元数据记录" : entry.request?.name || "新建请求");
    const tab: RequestTab = {
      id: uid("tab"),
      request: {
        ...base,
        id: "",
        method: entry.method || base.method,
        url,
        name,
      },
      dirty: true,
      response: null,
      sending: false,
      terminal: false,
      runtimeVars: {},
      runtimeSecrets: {},
    };
    set({ tabs: [...get().tabs, tab], activeTabId: tab.id });
  },

  newRequest: (collectionId) => {
    const state = get();
    const request = defaultRequest(collectionId ?? null);
    const tab: RequestTab = {
      id: uid("tab"),
      request,
      dirty: true,
      response: null,
      sending: false,
      terminal: false,
      runtimeVars: {},
      runtimeSecrets: {},
    };
    set({ tabs: [...state.tabs, tab], activeTabId: tab.id });
  },

  closeTab: (id) => {
    const state = get();
    const index = state.tabs.findIndex((tab) => tab.id === id);
    if (index < 0) return;
    const closing = state.tabs[index];
    const stream = streams.get(id);
    if (stream?.timer) clearTimeout(stream.timer);
    streams.delete(id);
    if (closing.response?.tempPath && closing.sendId) {
      void backend.removeTemp(closing.sendId).catch(() => undefined);
    }
    if (closing.sending && closing.sendId) {
      void backend.cancelHttp(closing.sendId).catch(() => undefined);
    }
    const tabs = state.tabs.filter((tab) => tab.id !== id);
    let activeTabId = state.activeTabId;
    if (activeTabId === id) {
      activeTabId = tabs[Math.min(index, tabs.length - 1)]?.id ?? null;
    }
    set({ tabs, activeTabId });
  },

  requestClose: (id) => {
    const tab = get().tabs.find((item) => item.id === id);
    if (!tab) return;
    if (tab.dirty) {
      set({ pendingCloseId: id });
      return;
    }
    get().closeTab(id);
  },

  confirmClose: () => {
    const id = get().pendingCloseId;
    set({ pendingCloseId: null });
    if (id) get().closeTab(id);
  },

  cancelClose: () => set({ pendingCloseId: null }),

  setActiveTab: (activeTabId) => set({ activeTabId }),

  updateActiveRequest: (updater) => {
    const state = get();
    if (!state.activeTabId) return;
    set({
      tabs: updateTab(state.tabs, state.activeTabId, (tab) => ({
        ...tab,
        request: updater(tab.request),
        dirty: true,
      })),
    });
  },

  saveTab: async (id) => {
    const state = get();
    const tab = state.tabs.find((item) => item.id === id);
    if (!tab) return false;
    try {
      const saved = await backend.saveRequest(tab.request);
      set({
        tabs: updateTab(get().tabs, tab.id, (current) => ({
          ...current,
          request: saved,
          dirty: false,
        })),
        requests: await backend.listRequests(),
      });
      toast.success("请求已保存");
      return true;
    } catch (error) {
      toast.error(errorMessage(error));
      return false;
    }
  },

  saveActive: async () => {
    const id = get().activeTabId;
    if (id) await get().saveTab(id);
  },

  saveAndClose: async () => {
    const id = get().pendingCloseId;
    if (!id) return;
    if (await get().saveTab(id)) {
      set({ pendingCloseId: null });
      get().closeTab(id);
    }
  },

  sendActive: async () => {
    const state = get();
    const tab = state.tabs.find((item) => item.id === state.activeTabId);
    if (!tab || tab.sending) return;
    if (!tab.request.url.trim()) {
      toast.error("请输入请求 URL");
      return;
    }
    const collection = state.collections.find((item) => item.id === tab.request.collectionId);
    const environment = state.environments.find((item) => item.id === String(state.settings.activeEnvId ?? ""));
    const previousSendId = tab.sendId;
    if (tab.response?.tempPath && previousSendId) {
      void backend.removeTemp(previousSendId).catch(() => undefined);
    }
    const sendId = uid("req");
    let args;
    try {
      args = buildSendArgs({ ...tab.request, id: sendId }, {
        collection,
        environment,
        globals: state.settings.globalVariables,
        globalSettings: state.settings,
        runtime: tab.runtimeVars,
        runtimeSecrets: tab.runtimeSecrets,
        saveHistory: true,
      });
    } catch (error) {
      toast.error(errorMessage(error));
      return;
    }
    const decoder = new TextDecoder();
    streams.set(tab.id, {
      decoder,
      isText: true,
      pending: "",
      chunks: [],
      receivedBytes: 0,
      timer: null,
    });
    set({
      tabs: updateTab(state.tabs, tab.id, (current) => ({
        ...current,
        sending: true,
        terminal: false,
        sendId,
        response: initialResponse(Date.now()),
      })),
    });
    try {
      await sendHttp(args, (event: HttpEvent) => {
        get().handleHttpEvent(tab.id, event);
      });
    } catch (error) {
      get().handleHttpEvent(tab.id, { type: "error", message: errorMessage(error), cancelled: false });
    }
  },

  cancelActive: async () => {
    const state = get();
    const tab = state.tabs.find((item) => item.id === state.activeTabId);
    if (!tab?.sendId) return;
    try {
      await backend.cancelHttp(tab.sendId);
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  updateSettings: async (key, value) => {
    set({ settings: { ...get().settings, [key]: value } });
    try {
      await backend.setSetting(key, value);
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  setActiveEnv: async (id) => {
    await get().updateSettings("activeEnvId", id);
  },

  saveGlobalVariables: async (variables, expectedRevision) => {
    const saved = await backend.saveGlobalVariables(variables, expectedRevision);
    const current = get().settings;
    const currentRevision = Number(current.globalVariablesRevision ?? 1) || 1;
    set({
      settings: {
        ...get().settings,
        globalVariables: saved.variables,
        globalVariablesRevision: Math.max(currentRevision, saved.revision),
      },
    });
    toast.success("全局变量已保存");
    return saved;
  },

  saveCollection: async (collection) => {
    try {
      const saved = await backend.saveCollection(collection);
      const collections = get().collections.some((item) => item.id === saved.id)
        ? get().collections.map((item) => (item.id === saved.id ? saved : item))
        : [...get().collections, saved];
      set({ collections });
      toast.success("集合已保存");
      return saved;
    } catch (error) {
      const match = /CONFLICT:(\d+)/.exec(errorMessage(error));
      if (match) {
        set({ conflict: { kind: "collection", draft: collection, currentRevision: Number(match[1]) } });
        return null;
      }
      toast.error(errorMessage(error));
      return null;
    }
  },

  deleteCollection: async (id) =>
    runAction(["entities"], async () => {
      await backend.deleteCollection(id);
      for (const tab of get().tabs.filter((item) => item.request.collectionId === id)) {
        get().closeTab(tab.id);
      }
      set({ collections: get().collections.filter((item) => item.id !== id) });
      await get().reloadRequests();
    }),

  deleteRequest: async (id) =>
    runAction(["entities"], async () => {
      await backend.deleteRequest(id);
      for (const tab of get().tabs.filter((item) => item.request.id === id)) {
        get().closeTab(tab.id);
      }
      set({ requests: get().requests.filter((item) => item.id !== id) });
    }),

  saveEnvironment: async (environment) => {
    try {
      const saved = await backend.saveEnvironment(environment);
      const environments = get().environments.some((item) => item.id === saved.id)
        ? get().environments.map((item) => (item.id === saved.id ? saved : item))
        : [...get().environments, saved];
      set({ environments });
      toast.success("环境已保存");
      return saved;
    } catch (error) {
      const match = /CONFLICT:(\d+)/.exec(errorMessage(error));
      if (match) {
        set({ conflict: { kind: "environment", draft: environment, currentRevision: Number(match[1]) } });
        return null;
      }
      toast.error(errorMessage(error));
      return null;
    }
  },

  deleteEnvironment: async (id) =>
    runAction(["entities"], async () => {
      await backend.deleteEnvironment(id);
      set({ environments: get().environments.filter((item) => item.id !== id) });
    }),

  loadBackups: async () => {
    try {
      set({ backups: await backend.listBackups() });
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  createBackup: async () =>
    runAction(["backups"], async () => {
      const backup = await backend.createBackup();
      toast.success(`备份完成：${backup.name}`);
      await get().loadBackups();
      return backup;
    }),

  restoreBackup: async (name, acknowledgeLegacy = false) =>
    runAction(
      ["backups"],
      async () => {
        const result = await backend.restoreBackup(name, acknowledgeLegacy);
        toast.success(
          `已安排恢复备份 ${result.backup}，应用重启后生效。恢复前已自动保存当前数据库：${result.preRestoreBackup}`,
          { duration: 8000 },
        );
        await get().loadBackups();
        return result;
      },
      (error) => errorMessage(error).replace(/^RESTORE_CONFIRM:\s*/, ""),
    ),

  deleteBackup: async (name) =>
    runAction(["backups"], async () => {
      await backend.deleteBackup(name);
      toast.success("备份已删除");
      await get().loadBackups();
    }),

  resetData: async () =>
    runAction(["entities", "history", "backups"], async () => {
      await backend.resetData();
    }),

  wsConnect: async (args) => {
    const id = uid("ws");
    set({ ws: { connected: false, connecting: true, url: args.url, protocol: null, sessionId: id }, wsMessages: [], wsDropped: 0 });
    try {
      await connectWs(
        {
          id,
          url: args.url,
          headers: args.headers,
          protocols: args.subprotocols,
        },
        (event: WsEvent) => get().handleWsEvent(id, event),
      );
    } catch (error) {
      set({ ws: { ...get().ws, connecting: false, error: errorMessage(error) } });
    }
  },

  wsSend: async (kind, data) => {
    const sessionId = get().ws.sessionId;
    if (!sessionId) return;
    try {
      await sendWs(sessionId, kind, data);
      const message: WsMessage = {
        id: uid("msg"),
        direction: "out",
        kind: kind === "ping" ? "ping" : "text",
        data,
        size: new TextEncoder().encode(data).length,
        at: new Date().toISOString(),
      };
      const appended = appendWsMessages(get().wsMessages, [message]);
      set({
        wsMessages: appended.messages,
        wsDropped: get().wsDropped + appended.dropped,
      });
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  wsClose: async () => {
    const sessionId = get().ws.sessionId;
    if (!sessionId) return;
    try {
      await closeWs(sessionId);
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  handleHttpEvent: (tabId, event) => {
    const state = get();
    const tab = state.tabs.find((item) => item.id === tabId);
    if (!tab) return;
    if (event.type === "started") {
      const stream = streams.get(tabId);
      if (stream) {
        stream.isText = isTextContentType(streamContentType(event.headers));
      }
      set({
        tabs: updateTab(state.tabs, tabId, (current) => ({
          ...current,
          response: current.response
            ? {
                ...current.response,
                status: event.status,
                statusText: event.statusText,
                headers: event.headers,
                url: event.url,
                httpVersion: event.httpVersion,
              }
            : null,
        })),
      });
      return;
    }
    if (event.type === "chunk") {
      if (tab.terminal) return;
      const stream = streams.get(tabId);
      if (!stream) return;
      const bytes = base64ToBytes(event.data);
      stream.receivedBytes += bytes.length;
      if (stream.isText) {
        stream.pending += stream.decoder.decode(bytes, { stream: true });
      } else {
        stream.chunks.push(bytes);
      }
      if (!stream.timer) {
        stream.timer = setTimeout(() => flushStream(tabId), 50);
      }
      return;
    }
    if (event.type === "done") {
      if (tab.terminal) return;
      const stream = streams.get(tabId);
      if (stream?.timer) clearTimeout(stream.timer);
      const pending = stream?.pending ?? "";
      const tail = stream ? stream.decoder.decode() : "";
      const chunks = stream?.chunks ?? [];
      streams.delete(tabId);
      const globals = event.globalVars ?? {};
      const secretUpdates = new Set(event.variableSecretUpdates ?? []);
      const currentGlobals = globalVariables(state.settings);
      const mergedGlobals = mergeVariables(currentGlobals, globals, event.removedGlobals, secretUpdates);
      const globalsChanged =
        JSON.stringify(mergedGlobals) !== JSON.stringify(currentGlobals);
      const environmentId = event.environmentId ?? null;
      const environment = environmentId
        ? state.environments.find((item) => item.id === environmentId)
        : undefined;
      const collection = state.collections.find((item) => item.id === tab.request.collectionId);
      const envVars = event.envVars ?? {};
      const removedEnvVars = event.removedEnvVars ?? [];
      const collectionVars = event.collectionVars ?? {};
      const removedCollectionVars = event.removedCollectionVars ?? [];
      const mergedEnvironment = environment
        ? mergeVariables(environment.variables, envVars, removedEnvVars, secretUpdates)
        : environment;
      const environmentChanged = Boolean(
        environment &&
          mergedEnvironment &&
          JSON.stringify(mergedEnvironment) !== JSON.stringify(environment.variables),
      );
      const mergedCollection = collection
        ? mergeVariables(collection.variables, collectionVars, removedCollectionVars, secretUpdates)
        : undefined;
      const collectionChanged = Boolean(
        collection && mergedCollection && JSON.stringify(mergedCollection) !== JSON.stringify(collection.variables),
      );
      const runtimeVars = {
        ...tab.runtimeVars,
        ...(event.variables ?? {}),
      };
      for (const key of event.removedVariables ?? []) delete runtimeVars[key];
      const runtimeSecrets = { ...tab.runtimeSecrets };
      for (const key of event.removedVariables ?? []) delete runtimeSecrets[key];
      for (const key of secretUpdates) {
        if (Object.prototype.hasOwnProperty.call(runtimeVars, key)) runtimeSecrets[key] = true;
      }
      if (!environment) {
        Object.assign(runtimeVars, envVars);
        for (const key of removedEnvVars) delete runtimeVars[key];
        for (const key of removedEnvVars) delete runtimeSecrets[key];
        for (const key of secretUpdates) {
          if (Object.prototype.hasOwnProperty.call(runtimeVars, key)) runtimeSecrets[key] = true;
          else delete runtimeSecrets[key];
        }
      }
      const warnings = [...(event.warnings ?? [])];
      const envChanges = Object.keys(envVars).length > 0 || removedEnvVars.length > 0;
      if (!environment && envChanges) {
        warnings.push(
          environmentId
            ? "发送时的环境已被删除，环境变量修改已降级为当前标签的运行时变量"
            : "没有激活环境，环境变量修改已降级为当前标签的运行时变量",
        );
      }
      set({
        ...(globalsChanged
          ? { settings: { ...state.settings, globalVariables: mergedGlobals } }
          : {}),
        ...(environmentChanged && mergedEnvironment
          ? {
              environments: state.environments.map((item) =>
                item.id === environment?.id ? { ...item, variables: mergedEnvironment } : item,
              ),
            }
          : {}),
        ...(collectionChanged && mergedCollection
          ? {
              collections: state.collections.map((item) =>
                item.id === collection?.id ? { ...item, variables: mergedCollection } : item,
              ),
            }
          : {}),
        tabs: updateTab(state.tabs, tabId, (current) => ({
          ...current,
          sending: false,
          terminal: true,
          runtimeVars,
          runtimeSecrets,
          response: current.response
            ? {
                ...current.response,
                loading: false,
                durationMs: event.durationMs,
                size: event.size,
                truncated: event.truncated,
                tempPath: event.tempPath,
                historyId: event.historyId,
                tests: event.tests,
                chunks: current.response.chunks.length ? current.response.chunks : chunks,
                text: current.response.text + pending + tail,
              }
            : null,
        })),
      });
      if (globalsChanged) {
        const removedGlobals = event.removedGlobals ?? [];
        const secretList = [...secretUpdates];
        void enqueueVariableApply("global", async () => {
          try {
            const result = await backend.applyVariables("global", null, globals, removedGlobals, secretList);
            if (!result.applied || result.revision == null) {
              toast.warning("脚本变量未保存：全局变量作用域不可用，已重新加载");
              await reloadScope(() => get().reloadSettings());
              return;
            }
            const currentRevision = Number(get().settings.globalVariablesRevision ?? 1) || 1;
            set({
              settings: {
                ...get().settings,
                globalVariablesRevision: Math.max(currentRevision, result.revision),
              },
            });
          } catch (error) {
            toast.warning(`脚本变量未保存：全局变量保存失败（${errorMessage(error)}）`);
            await reloadScope(() => get().reloadSettings());
          }
        });
      }
      if (environment && environmentChanged) {
        const envId = environment.id;
        const secretList = [...secretUpdates];
        void enqueueVariableApply(`environment:${envId}`, async () => {
          try {
            const result = await backend.applyVariables("environment", envId, envVars, removedEnvVars, secretList);
            if (!result.applied || result.revision == null) {
              toast.warning("脚本变量未保存：发送时的环境已被删除，已重新加载环境");
              await reloadScope(() => get().reloadEnvironments());
              return;
            }
            set({ environments: bumpEntities(get().environments, envId, result.revision) });
          } catch (error) {
            toast.warning(`脚本变量未保存：环境变量保存失败（${errorMessage(error)}）`);
            await reloadScope(() => get().reloadEnvironments());
          }
        });
      }
      if (collection && collectionChanged) {
        const collectionId = collection.id;
        const secretList = [...secretUpdates];
        void enqueueVariableApply(`collection:${collectionId}`, async () => {
          try {
            const result = await backend.applyVariables(
              "collection",
              collectionId,
              collectionVars,
              removedCollectionVars,
              secretList,
            );
            if (!result.applied || result.revision == null) {
              toast.warning("脚本变量未保存：请求所属集合已被删除，已重新加载集合");
              await reloadScope(() => get().reloadCollections());
              return;
            }
            set({ collections: bumpEntities(get().collections, collectionId, result.revision) });
          } catch (error) {
            toast.warning(`脚本变量未保存：集合变量保存失败（${errorMessage(error)}）`);
            await reloadScope(() => get().reloadCollections());
          }
        });
      }
      if (warnings.length) toast.warning(warnings.join("；"));
      if (event.historyError) toast.warning(event.historyError);
      void get().reloadHistory();
      return;
    }
    if (event.type === "error") {
      if (tab.terminal) return;
      const stream = streams.get(tabId);
      if (stream?.timer) clearTimeout(stream.timer);
      streams.delete(tabId);
      set({
        tabs: updateTab(state.tabs, tabId, (current) => ({
          ...current,
          sending: false,
          terminal: true,
          response: current.response
            ? {
                ...current.response,
                loading: false,
                error: event.message,
                cancelled: event.cancelled,
              }
            : null,
        })),
      });
      if (!event.cancelled) toast.error(event.message);
    }
  },

  handleWsEvent: (id, event) => {
    const state = get();
    if (state.ws.sessionId !== id) return;
    if (event.type === "connected") {
      set({ ws: { ...state.ws, connected: true, connecting: false, protocol: event.protocol ?? null } });
      return;
    }
    if (event.type === "closed") {
      set({ ws: { ...state.ws, connected: false, connecting: false } });
      return;
    }
    if (event.type === "error") {
      set({ ws: { ...state.ws, connected: false, connecting: false, error: event.message } });
      return;
    }
    if (event.type === "message" || event.type === "messages" || event.type === "ping" || event.type === "pong") {
      const raw =
        event.type === "messages"
          ? (event.messages ?? []).map((item) => ({
              direction: item.direction === "out" ? ("out" as const) : ("in" as const),
              kind: (item.kind as WsMessage["kind"]) || "system",
              data: item.data,
              size: item.size,
              at: item.at,
            }))
          : [
              {
                direction: event.direction === "out" ? ("out" as const) : ("in" as const),
                kind:
                  (event.kind as WsMessage["kind"]) ||
                  (event.type === "ping" ? "ping" : event.type === "pong" ? "pong" : "system"),
                data: event.data ?? event.message ?? "",
                size: event.size ?? 0,
                at: event.at ?? new Date().toISOString(),
              },
            ];
      const incoming: WsMessage[] = raw.map((item) => ({
        id: uid("msg"),
        ...item,
      }));
      const appended = appendWsMessages(state.wsMessages, incoming);
      if (appended.dropped > 0 || incoming.length > 0) {
        set({
          wsMessages: appended.messages,
          wsDropped: state.wsDropped + appended.dropped,
        });
      }
    }
  },
}));

export function getActiveEnvironment(): Environment | undefined {
  const state = useAppStore.getState();
  return state.environments.find((item) => item.id === String(state.settings.activeEnvId ?? ""));
}

export function getActiveTab(): RequestTab | undefined {
  const state = useAppStore.getState();
  return state.tabs.find((tab) => tab.id === state.activeTabId);
}
