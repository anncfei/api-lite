import { create } from "zustand";
import { toast } from "sonner";
import type {
  AppInfo,
  BackupInfo,
  Collection,
  Environment,
  HistoryEntry,
  HttpEvent,
  RequestDoc,
  ResponseState,
  SettingsMap,
  SidebarTab,
  WsMessage,
} from "./types";
import { backend, closeWs, connectWs, errorMessage, sendHttp, sendWs } from "./lib/ipc";
import { buildSendArgs, defaultRequest } from "./lib/request";
import { base64ToBytes, clone, uid } from "./lib/utils";
import type { WsEvent } from "./types";

const decoders = new Map<string, TextDecoder>();

export interface RequestTab {
  id: string;
  request: RequestDoc;
  dirty: boolean;
  response: ResponseState | null;
  sending: boolean;
  sendId?: string;
  runtimeVars: Record<string, string>;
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
  backups: BackupInfo[];
  ws: WsState;
  wsMessages: WsMessage[];
  init: () => Promise<void>;
  reloadAll: () => Promise<void>;
  reloadCollections: () => Promise<void>;
  reloadRequests: () => Promise<void>;
  reloadEnvironments: () => Promise<void>;
  reloadSettings: () => Promise<void>;
  reloadHistory: (search?: string) => Promise<void>;
  clearHistory: () => Promise<void>;
  setSidebarTab: (tab: SidebarTab) => void;
  setSearch: (value: string) => void;
  setCommandOpen: (open: boolean) => void;
  setSettingsOpen: (open: boolean) => void;
  setEnvOpen: (open: boolean) => void;
  setImportOpen: (open: boolean) => void;
  setCodeOpen: (open: boolean) => void;
  setWsOpen: (open: boolean) => void;
  clearWsMessages: () => void;
  openRequest: (id: string) => void;
  openHistory: (entry: HistoryEntry) => void;
  newRequest: (collectionId?: string | null) => void;
  closeTab: (id: string) => void;
  setActiveTab: (id: string) => void;
  updateActiveRequest: (updater: (request: RequestDoc) => RequestDoc) => void;
  saveActive: () => Promise<void>;
  sendActive: () => Promise<void>;
  cancelActive: () => Promise<void>;
  updateSettings: (key: string, value: unknown) => Promise<void>;
  setActiveEnv: (id: string) => Promise<void>;
  saveCollection: (collection: Collection) => Promise<void>;
  deleteCollection: (id: string) => Promise<void>;
  deleteRequest: (id: string) => Promise<void>;
  saveEnvironment: (environment: Environment) => Promise<void>;
  deleteEnvironment: (id: string) => Promise<void>;
  loadBackups: () => Promise<void>;
  createBackup: () => Promise<void>;
  restoreBackup: (path: string) => Promise<void>;
  resetData: () => Promise<void>;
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
  backups: [],
  ws: { connected: false, connecting: false, url: "", protocol: null },
  wsMessages: [],

  init: async () => {
    if (get().bootstrapped) return;
    try {
      const [info, collections, requests, environments, settings, history] = await Promise.all([
        backend.appInfo(),
        backend.listCollections(),
        backend.listRequests(),
        backend.listEnvironments(),
        backend.getSettings(),
        backend.listHistory(200, 0),
      ]);
      set({ info, collections, requests, environments, settings, history });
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

  clearHistory: async () => {
    try {
      await backend.clearHistory();
      set({ history: [] });
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  setSidebarTab: (sidebarTab) => set({ sidebarTab }),
  setSearch: (search) => set({ search }),
  setCommandOpen: (commandOpen) => set({ commandOpen }),
  setSettingsOpen: (settingsOpen) => set({ settingsOpen }),
  setEnvOpen: (envOpen) => set({ envOpen }),
  setImportOpen: (importOpen) => set({ importOpen }),
  setCodeOpen: (codeOpen) => set({ codeOpen }),
  setWsOpen: (wsOpen) => set({ wsOpen }),
  clearWsMessages: () => set({ wsMessages: [] }),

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
      runtimeVars: {},
    };
    set({ tabs: [...state.tabs, tab], activeTabId: tab.id });
  },

  openHistory: (entry) => {
    const tab: RequestTab = {
      id: uid("tab"),
      request: { ...clone(entry.request), id: "" },
      dirty: true,
      response: null,
      sending: false,
      runtimeVars: {},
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
      runtimeVars: {},
    };
    set({ tabs: [...state.tabs, tab], activeTabId: tab.id });
  },

  closeTab: (id) => {
    const state = get();
    const index = state.tabs.findIndex((tab) => tab.id === id);
    if (index < 0) return;
    const tabs = state.tabs.filter((tab) => tab.id !== id);
    let activeTabId = state.activeTabId;
    if (activeTabId === id) {
      activeTabId = tabs[Math.min(index, tabs.length - 1)]?.id ?? null;
    }
    set({ tabs, activeTabId });
  },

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

  saveActive: async () => {
    const state = get();
    const tab = state.tabs.find((item) => item.id === state.activeTabId);
    if (!tab) return;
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
    } catch (error) {
      toast.error(errorMessage(error));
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
    const sendId = tab.request.id || uid("req");
    let args;
    try {
      args = buildSendArgs({ ...tab.request, id: sendId }, {
        collection,
        environment,
        globals: state.settings.globalVariables,
        globalSettings: state.settings,
        runtime: tab.runtimeVars,
        saveHistory: true,
      });
    } catch (error) {
      toast.error(errorMessage(error));
      return;
    }
    const decoder = new TextDecoder();
    decoders.set(tab.id, decoder);
    set({
      tabs: updateTab(state.tabs, tab.id, (current) => ({
        ...current,
        sending: true,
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

  saveCollection: async (collection) => {
    try {
      const saved = await backend.saveCollection(collection);
      const collections = get().collections.some((item) => item.id === saved.id)
        ? get().collections.map((item) => (item.id === saved.id ? saved : item))
        : [...get().collections, saved];
      set({ collections });
      toast.success("集合已保存");
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  deleteCollection: async (id) => {
    try {
      await backend.deleteCollection(id);
      set({ collections: get().collections.filter((item) => item.id !== id) });
      await get().reloadRequests();
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  deleteRequest: async (id) => {
    try {
      await backend.deleteRequest(id);
      set({
        requests: get().requests.filter((item) => item.id !== id),
        tabs: get().tabs.filter((tab) => tab.request.id !== id),
      });
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  saveEnvironment: async (environment) => {
    try {
      const saved = await backend.saveEnvironment(environment);
      const environments = get().environments.some((item) => item.id === saved.id)
        ? get().environments.map((item) => (item.id === saved.id ? saved : item))
        : [...get().environments, saved];
      set({ environments });
      toast.success("环境已保存");
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  deleteEnvironment: async (id) => {
    try {
      await backend.deleteEnvironment(id);
      set({ environments: get().environments.filter((item) => item.id !== id) });
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  loadBackups: async () => {
    try {
      set({ backups: await backend.listBackups() });
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  createBackup: async () => {
    try {
      const backup = await backend.createBackup();
      toast.success(`备份完成：${backup.name}`);
      await get().loadBackups();
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  restoreBackup: async (path) => {
    try {
      await backend.restoreBackup(path);
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  resetData: async () => {
    try {
      await backend.resetData();
    } catch (error) {
      toast.error(errorMessage(error));
    }
  },

  wsConnect: async (args) => {
    const id = uid("ws");
    set({ ws: { connected: false, connecting: true, url: args.url, protocol: null, sessionId: id }, wsMessages: [] });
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
      set({ wsMessages: [...get().wsMessages, message] });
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
      const bytes = base64ToBytes(event.data);
      const decoder = decoders.get(tabId) ?? new TextDecoder();
      decoders.set(tabId, decoder);
      const text = decoder.decode(bytes, { stream: true });
      set({
        tabs: updateTab(state.tabs, tabId, (current) => {
          if (!current.response) return current;
          return {
            ...current,
            response: {
              ...current.response,
              chunks: [...current.response.chunks, bytes],
              size: current.response.size + bytes.length,
              text: current.response.text + text,
            },
          };
        }),
      });
      return;
    }
    if (event.type === "done") {
      const decoder = decoders.get(tabId);
      const tail = decoder ? decoder.decode() : "";
      decoders.delete(tabId);
      const globals = event.globalVars ?? {};
      const currentGlobals = globalVariables(state.settings);
      const mergedGlobals = currentGlobals.map((item) =>
        globals[item.key] !== undefined ? { ...item, value: globals[item.key] } : item,
      );
      for (const [key, value] of Object.entries(globals)) {
        if (!mergedGlobals.some((item) => item.key === key)) {
          mergedGlobals.push({ key, value, enabled: true });
        }
      }
      const globalsChanged =
        JSON.stringify(mergedGlobals) !== JSON.stringify(currentGlobals);
      set({
        ...(globalsChanged
          ? { settings: { ...state.settings, globalVariables: mergedGlobals } }
          : {}),
        tabs: updateTab(state.tabs, tabId, (current) => ({
          ...current,
          sending: false,
          runtimeVars: { ...current.runtimeVars, ...event.variables },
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
                text: current.response.text + tail,
              }
            : null,
        })),
      });
      if (globalsChanged) {
        void backend.setSetting("globalVariables", mergedGlobals).catch(() => undefined);
      }
      void get().reloadHistory();
      return;
    }
    if (event.type === "error") {
      decoders.delete(tabId);
      set({
        tabs: updateTab(state.tabs, tabId, (current) => ({
          ...current,
          sending: false,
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
    if (event.type === "message" || event.type === "ping" || event.type === "pong") {
      const message: WsMessage = {
        id: uid("msg"),
        direction: event.direction === "out" ? "out" : "in",
        kind: (event.kind as WsMessage["kind"]) || (event.type === "ping" ? "ping" : event.type === "pong" ? "pong" : "system"),
        data: event.data ?? event.message ?? "",
        size: event.size ?? 0,
        at: event.at ?? new Date().toISOString(),
      };
      set({ wsMessages: [...state.wsMessages, message] });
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
