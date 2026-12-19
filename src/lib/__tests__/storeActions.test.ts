import { beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  applyVariables: vi.fn(),
  saveGlobalVariables: vi.fn(),
  saveCollection: vi.fn(),
  saveEnvironment: vi.fn(),
  deleteEnvironment: vi.fn(),
  listBackups: vi.fn(),
  createBackup: vi.fn(),
  restoreBackup: vi.fn(),
  deleteBackup: vi.fn(),
  resetData: vi.fn(),
  getSettings: vi.fn(),
  listEnvironments: vi.fn(),
  listCollections: vi.fn(),
  listHistory: vi.fn(),
  clearHistory: vi.fn(),
  listRequests: vi.fn(),
  setSetting: vi.fn(),
}));

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  warning: vi.fn(),
}));

vi.mock("../ipc", () => ({
  backend: {
    appInfo: vi.fn(),
    listCollections: mocks.listCollections,
    saveCollection: mocks.saveCollection,
    deleteCollection: vi.fn(),
    listRequests: mocks.listRequests,
    saveRequest: vi.fn(),
    deleteRequest: vi.fn(),
    listEnvironments: mocks.listEnvironments,
    saveEnvironment: mocks.saveEnvironment,
    deleteEnvironment: mocks.deleteEnvironment,
    applyVariables: mocks.applyVariables,
    getSettings: mocks.getSettings,
    setSetting: mocks.setSetting,
    saveGlobalVariables: mocks.saveGlobalVariables,
    listHistory: mocks.listHistory,
    deleteHistory: vi.fn(),
    clearHistory: mocks.clearHistory,
    createBackup: mocks.createBackup,
    createSensitiveBackup: vi.fn(),
    listBackups: mocks.listBackups,
    restoreBackup: mocks.restoreBackup,
    deleteBackup: mocks.deleteBackup,
    legacyHistoryStatus: vi.fn(),
    resolveLegacyHistory: vi.fn(),
    resetData: mocks.resetData,
    openFolder: vi.fn(),
    revealFile: vi.fn(),
    restart: vi.fn(),
    quit: vi.fn(),
    focusWindow: vi.fn(),
    cancelAllHttp: vi.fn(),
    cancelHttp: vi.fn(),
    removeTemp: vi.fn(),
    clearTemp: vi.fn(),
    runScript: vi.fn(),
  },
  closeWs: vi.fn(),
  connectWs: vi.fn(),
  errorMessage: (error: unknown) => (error instanceof Error ? error.message : String(error)),
  sendHttp: vi.fn(),
  sendWs: vi.fn(),
}));

vi.mock("sonner", () => ({ toast: toastMock }));

import { enqueueVariableApply, useAppStore } from "../../store";
import { pushDialogLayer } from "../dialogStack";
import type {
  Collection,
  Environment,
  HistoryEntry,
  HttpDoneEvent,
  RequestDoc,
  VariableApplyResult,
} from "../../types";
import { defaultRequest } from "../request";

function envRow(key: string, value: string) {
  return { id: `${key}-id`, key, value, enabled: true, description: "" };
}

function request(id: string, collectionId: string | null): RequestDoc {
  return { ...defaultRequest(collectionId), id, name: id, url: "https://example.test/" + id };
}

function makeTab(id: string, requestDoc: RequestDoc) {
  return {
    id,
    request: requestDoc,
    dirty: false,
    response: null,
    sending: false,
    terminal: false,
    runtimeVars: {},
    runtimeSecrets: {},
  };
}

function doneEvent(overrides: Partial<HttpDoneEvent> = {}): HttpDoneEvent {
  return {
    type: "done",
    durationMs: 5,
    size: 10,
    truncated: false,
    tests: [],
    variables: {},
    envVars: {},
    collectionVars: {},
    globalVars: {},
    ...overrides,
  };
}

async function flushAsync() {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

function seed(overrides: {
  environments?: Environment[];
  collections?: Collection[];
  settings?: Record<string, unknown>;
  tabs?: ReturnType<typeof makeTab>[];
}) {
  useAppStore.setState({
    environments: overrides.environments ?? [],
    collections: overrides.collections ?? [],
    settings: overrides.settings ?? {},
    tabs: overrides.tabs ?? [],
    history: [],
    conflict: null,
  });
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.listHistory.mockResolvedValue([]);
  mocks.clearHistory.mockResolvedValue(undefined);
  mocks.listBackups.mockResolvedValue([]);
  mocks.listEnvironments.mockResolvedValue([]);
  mocks.listCollections.mockResolvedValue([]);
  mocks.getSettings.mockResolvedValue({});
  seed({});
});

describe("script variable apply queue", () => {
  it("serializes tasks per key and continues after a failure", async () => {
    const order: string[] = [];
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const first = enqueueVariableApply("scope-a", async () => {
      order.push("start-1");
      await gate;
      order.push("end-1");
    });
    const second = enqueueVariableApply("scope-a", async () => {
      order.push("start-2");
    });
    await flushAsync();
    expect(order).toEqual(["start-1"]);
    release();
    await Promise.all([first, second]);
    expect(order).toEqual(["start-1", "end-1", "start-2"]);

    const failing = enqueueVariableApply("scope-b", async () => {
      throw new Error("boom");
    });
    const next = enqueueVariableApply("scope-b", async () => {
      order.push("after-failure");
    });
    await Promise.all([failing, next]);
    expect(order).toContain("after-failure");
  });
});

describe("HTTP done variable sync", () => {
  it("applies revisions without re-merging or lowering a newer local revision", async () => {
    const requestDoc = request("r1", "c1");
    seed({
      environments: [
        { id: "e1", name: "Env", revision: 2, variables: [envRow("ek", "base-env")] },
      ],
      collections: [
        { id: "c1", name: "Col", revision: 1, variables: [envRow("ck", "base-col")] },
      ],
      settings: {
        globalVariables: [envRow("gk", "base-global")],
        globalVariablesRevision: 5,
      },
      tabs: [makeTab("t1", requestDoc)],
    });
    mocks.applyVariables.mockImplementation(async (scope: string) => {
      if (scope === "global") return { applied: true, revision: 4 };
      if (scope === "environment") return { applied: true, revision: 7 };
      return { applied: true, revision: 3 };
    });

    useAppStore.getState().handleHttpEvent(
      "t1",
      doneEvent({
        environmentId: "e1",
        globalVars: { gk: "new-global" },
        envVars: { ek: "new-env" },
        collectionVars: { ck: "new-col" },
      }),
    );
    await vi.waitFor(() => expect(mocks.applyVariables).toHaveBeenCalledTimes(3));
    await flushAsync();

    const state = useAppStore.getState();
    expect(state.settings.globalVariablesRevision).toBe(5);
    expect((state.settings.globalVariables as Array<{ value: string }>)[0].value).toBe("new-global");
    expect(state.environments[0].revision).toBe(7);
    expect(state.environments[0].variables[0].value).toBe("new-env");
    expect(state.collections[0].revision).toBe(3);
    expect(state.collections[0].variables?.[0]?.value).toBe("new-col");
    expect(mocks.listEnvironments).not.toHaveBeenCalled();
    expect(mocks.listCollections).not.toHaveBeenCalled();
    expect(mocks.getSettings).not.toHaveBeenCalled();
    expect(mocks.applyVariables).toHaveBeenCalledWith("global", null, { gk: "new-global" }, [], []);
    expect(mocks.applyVariables).toHaveBeenCalledWith("environment", "e1", { ek: "new-env" }, [], []);
    expect(mocks.applyVariables).toHaveBeenCalledWith("collection", "c1", { ck: "new-col" }, [], []);
  });

  it("queues applies per scope so responses cannot overtake each other", async () => {
    let resolveFirst!: (value: VariableApplyResult) => void;
    const firstResult = new Promise<VariableApplyResult>((resolve) => {
      resolveFirst = resolve;
    });
    mocks.applyVariables
      .mockReturnValueOnce(firstResult)
      .mockResolvedValueOnce({ applied: true, revision: 4 });
    const tab1 = makeTab("t1", request("r1", null));
    const tab2 = makeTab("t2", request("r2", null));
    seed({
      environments: [{ id: "e1", name: "Env", revision: 2, variables: [envRow("ek", "base")] }],
      tabs: [tab1, tab2],
    });

    useAppStore.getState().handleHttpEvent("t1", doneEvent({ environmentId: "e1", envVars: { ek: "first" } }));
    await vi.waitFor(() => expect(mocks.applyVariables).toHaveBeenCalledTimes(1));
    useAppStore.getState().handleHttpEvent("t2", doneEvent({ environmentId: "e1", envVars: { ek: "second" } }));
    await flushAsync();
    expect(mocks.applyVariables).toHaveBeenCalledTimes(1);

    resolveFirst({ applied: true, revision: 9 });
    await vi.waitFor(() => expect(mocks.applyVariables).toHaveBeenCalledTimes(2));
    await flushAsync();

    const state = useAppStore.getState();
    expect(state.environments[0].revision).toBe(9);
    expect(state.environments[0].variables[0].value).toBe("second");
  });

  it("reloads the affected scope and warns when applied is false", async () => {
    const requestDoc = request("r1", null);
    seed({
      environments: [{ id: "e1", name: "Env", revision: 2, variables: [envRow("ek", "base")] }],
      tabs: [makeTab("t1", requestDoc)],
    });
    mocks.applyVariables.mockResolvedValue({ applied: false, revision: null });
    const remoteEnv: Environment = {
      id: "e1",
      name: "Env remote",
      revision: 11,
      variables: [envRow("ek", "server-value")],
    };
    mocks.listEnvironments.mockResolvedValue([remoteEnv]);

    useAppStore.getState().handleHttpEvent("t1", doneEvent({ environmentId: "e1", envVars: { ek: "stale" } }));
    await vi.waitFor(() => expect(mocks.listEnvironments).toHaveBeenCalledTimes(1));
    await flushAsync();

    const state = useAppStore.getState();
    expect(state.environments).toEqual([remoteEnv]);
    expect(state.environments[0].variables[0].value).toBe("server-value");
    expect(state.environments[0].revision).toBe(11);
    expect(toastMock.warning).toHaveBeenCalledWith(expect.stringContaining("脚本变量未保存"));
  });

  it("reloads the affected scope and warns when the apply IPC rejects", async () => {
    const requestDoc = request("r1", null);
    seed({
      environments: [{ id: "e1", name: "Env", revision: 2, variables: [envRow("ek", "base")] }],
      tabs: [makeTab("t1", requestDoc)],
    });
    mocks.applyVariables.mockRejectedValue(new Error("disk error"));
    const remoteEnv: Environment = {
      id: "e1",
      name: "Env remote",
      revision: 12,
      variables: [envRow("ek", "server-value")],
    };
    mocks.listEnvironments.mockResolvedValue([remoteEnv]);

    useAppStore.getState().handleHttpEvent("t1", doneEvent({ environmentId: "e1", envVars: { ek: "stale" } }));
    await vi.waitFor(() => expect(mocks.listEnvironments).toHaveBeenCalledTimes(1));
    await flushAsync();

    expect(useAppStore.getState().environments).toEqual([remoteEnv]);
    expect(toastMock.warning).toHaveBeenCalledWith(expect.stringContaining("disk error"));
    expect(toastMock.warning).toHaveBeenCalledWith(expect.stringContaining("脚本变量未保存"));
  });

  it("reloads collections and settings on failed applies for those scopes", async () => {
    const requestDoc = request("r1", "c1");
    seed({
      collections: [{ id: "c1", name: "Col", revision: 1, variables: [envRow("ck", "base")] }],
      settings: { globalVariables: [envRow("gk", "base")], globalVariablesRevision: 1 },
      tabs: [makeTab("t1", requestDoc)],
    });
    mocks.applyVariables
      .mockResolvedValueOnce({ applied: false, revision: null })
      .mockRejectedValueOnce(new Error("global failed"));
    const remoteCollection: Collection = {
      id: "c1",
      name: "Col remote",
      revision: 6,
      variables: [envRow("ck", "remote-col")],
    };
    const remoteSettings = {
      globalVariables: [envRow("gk", "remote-global")],
      globalVariablesRevision: 9,
    };
    mocks.listCollections.mockResolvedValue([remoteCollection]);
    mocks.getSettings.mockResolvedValue(remoteSettings);

    useAppStore.getState().handleHttpEvent(
      "t1",
      doneEvent({
        collectionVars: { ck: "local-col" },
        globalVars: { gk: "local-global" },
      }),
    );
    await vi.waitFor(() => expect(mocks.listCollections).toHaveBeenCalledTimes(1));
    await vi.waitFor(() => expect(mocks.getSettings).toHaveBeenCalledTimes(1));
    await flushAsync();

    const state = useAppStore.getState();
    expect(state.collections).toEqual([remoteCollection]);
    expect(state.settings.globalVariablesRevision).toBe(9);
    expect((state.settings.globalVariables as Array<{ value: string }>)[0].value).toBe("remote-global");
  });
});

describe("backup and save actions", () => {
  it("saveGlobalVariables returns the saved object and keeps the newer revision", async () => {
    seed({ settings: { globalVariables: [], globalVariablesRevision: 5 } });
    const saved = { variables: [{ key: "g", value: "v", enabled: true }], revision: 4 };
    mocks.saveGlobalVariables.mockResolvedValue(saved);
    const result = await useAppStore.getState().saveGlobalVariables(saved.variables, 5);
    expect(result).toEqual(saved);
    expect(mocks.saveGlobalVariables).toHaveBeenCalledWith(saved.variables, 5);
    const state = useAppStore.getState();
    expect(state.settings.globalVariables).toEqual(saved.variables);
    expect(state.settings.globalVariablesRevision).toBe(5);

    mocks.saveGlobalVariables.mockResolvedValue({ ...saved, revision: 8 });
    const newer = await useAppStore.getState().saveGlobalVariables(saved.variables, 5);
    expect(newer.revision).toBe(8);
    expect(useAppStore.getState().settings.globalVariablesRevision).toBe(8);
  });

  it("saveCollection and saveEnvironment return saved entities or report conflicts", async () => {
    const collection: Collection = { id: "c1", name: "Col", variables: [], revision: 1 };
    const savedCollection: Collection = { ...collection, name: "Saved", revision: 2 };
    mocks.saveCollection.mockResolvedValue(savedCollection);
    const result = await useAppStore.getState().saveCollection(collection);
    expect(result).toEqual(savedCollection);
    expect(useAppStore.getState().collections).toEqual([savedCollection]);

    mocks.saveCollection.mockRejectedValue(new Error("CONFLICT:9"));
    const conflict = await useAppStore.getState().saveCollection({ ...savedCollection, revision: 2 });
    expect(conflict).toBeNull();
    expect(useAppStore.getState().conflict).toEqual({
      kind: "collection",
      draft: { ...savedCollection, revision: 2 },
      currentRevision: 9,
    });

    const environment: Environment = { id: "e1", name: "Env", variables: [], revision: 1 };
    const savedEnvironment: Environment = { ...environment, name: "Saved", revision: 3 };
    mocks.saveEnvironment.mockResolvedValue(savedEnvironment);
    const savedEnv = await useAppStore.getState().saveEnvironment(environment);
    expect(savedEnv).toEqual(savedEnvironment);
    expect(useAppStore.getState().environments).toEqual([savedEnvironment]);
  });

  it("createBackup returns null on failure and returns the backup on success", async () => {
    mocks.createBackup.mockRejectedValueOnce(new Error("disk full"));
    await expect(useAppStore.getState().createBackup()).resolves.toEqual({
      status: "failed",
      error: expect.any(Error),
    });
    expect(toastMock.error).toHaveBeenCalledWith(expect.stringContaining("disk full"));

    const backup = { name: "b1", path: "/b1.db", size: 10 };
    mocks.createBackup.mockResolvedValueOnce(backup);
    await expect(useAppStore.getState().createBackup()).resolves.toEqual({
      status: "success",
      value: backup,
    });
    expect(mocks.listBackups).toHaveBeenCalled();
  });

  it("restoreBackup shows the pre-restore snapshot and strips the confirmation prefix on errors", async () => {
    const result = { backup: "old.db", preRestoreBackup: "pre-restore-123.db" };
    mocks.restoreBackup.mockResolvedValueOnce(result);
    await expect(useAppStore.getState().restoreBackup("old.db", true)).resolves.toEqual({
      status: "success",
      value: result,
    });
    expect(mocks.restoreBackup).toHaveBeenCalledWith("old.db", true);
    expect(toastMock.success).toHaveBeenCalledWith(
      expect.stringContaining("pre-restore-123.db"),
      expect.anything(),
    );
    expect(mocks.listBackups).toHaveBeenCalled();

    mocks.restoreBackup.mockRejectedValueOnce(new Error("RESTORE_CONFIRM: legacy rows need acknowledgement"));
    await expect(useAppStore.getState().restoreBackup("old.db", false)).resolves.toEqual({
      status: "failed",
      error: expect.any(Error),
    });
    expect(toastMock.error).toHaveBeenCalledWith("legacy rows need acknowledgement");
  });

  it("openHistory handles metadata entries without inventing a URL", () => {
    const entry: HistoryEntry = {
      id: "h1",
      method: "GET",
      status: 200,
      durationMs: 5,
      size: 10,
      createdAt: "2026-01-01T00:00:00.000Z",
      detailLevel: "metadata",
    };
    seed({});
    useAppStore.getState().openHistory(entry);
    const tab = useAppStore.getState().tabs[0];
    expect(tab.request.url).toBe("");
    expect(tab.request.name).toBe("仅元数据记录");
    expect(tab.request.method).toBe("GET");
  });
});

describe("single-flight destructive actions and dialog guard", () => {
  it("deduplicates clearHistory while the first call is pending", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    mocks.clearHistory.mockReturnValueOnce(gate);
    const first = useAppStore.getState().clearHistory();
    await expect(useAppStore.getState().clearHistory()).resolves.toEqual({ status: "skipped" });
    expect(mocks.clearHistory).toHaveBeenCalledTimes(1);
    release();
    await expect(first).resolves.toEqual({ status: "success", value: undefined });
    await useAppStore.getState().clearHistory();
    expect(mocks.clearHistory).toHaveBeenCalledTimes(2);
  });

  it("returns skipped for a duplicate restore and reloads backups after success", async () => {
    const result = { backup: "dup.db", preRestoreBackup: "pre-restore-dup.db" };
    let release!: (value: typeof result) => void;
    const gate = new Promise<typeof result>((resolve) => {
      release = resolve;
    });
    mocks.restoreBackup.mockReturnValueOnce(gate);
    const first = useAppStore.getState().restoreBackup("dup.db", true);
    await expect(useAppStore.getState().restoreBackup("dup.db", true)).resolves.toEqual({
      status: "skipped",
    });
    expect(mocks.restoreBackup).toHaveBeenCalledTimes(1);
    release(result);
    await expect(first).resolves.toEqual({ status: "success", value: result });
    expect(mocks.listBackups).toHaveBeenCalled();
  });

  it("blocks opening the command palette while a dialog layer is active", () => {
    useAppStore.setState({ commandOpen: false });
    const remove = pushDialogLayer(Symbol("test-dialog"));
    try {
      useAppStore.getState().setCommandOpen(true);
      expect(useAppStore.getState().commandOpen).toBe(false);
      useAppStore.getState().setCommandOpen(false);
      expect(useAppStore.getState().commandOpen).toBe(false);
    } finally {
      remove();
    }
    useAppStore.getState().setCommandOpen(true);
    expect(useAppStore.getState().commandOpen).toBe(true);
    useAppStore.getState().setCommandOpen(false);
  });

  it("blocks other modal entries while a layer is active, but allows closing and command-palette replacement", () => {
    useAppStore.setState({
      commandOpen: false,
      settingsOpen: false,
      envOpen: false,
      importOpen: false,
      codeOpen: false,
      wsOpen: false,
    });
    const remove = pushDialogLayer(Symbol("test-dialog"));
    try {
      useAppStore.getState().setSettingsOpen(true);
      useAppStore.getState().setEnvOpen(true);
      useAppStore.getState().setImportOpen(true);
      useAppStore.getState().setCodeOpen(true);
      useAppStore.getState().setWsOpen(true);
      const blocked = useAppStore.getState();
      expect(blocked.settingsOpen).toBe(false);
      expect(blocked.envOpen).toBe(false);
      expect(blocked.importOpen).toBe(false);
      expect(blocked.codeOpen).toBe(false);
      expect(blocked.wsOpen).toBe(false);

      useAppStore.setState({ commandOpen: true });
      useAppStore.getState().setSettingsOpen(true);
      expect(useAppStore.getState().commandOpen).toBe(false);
      expect(useAppStore.getState().settingsOpen).toBe(true);
      useAppStore.getState().setSettingsOpen(false);
      expect(useAppStore.getState().settingsOpen).toBe(false);
    } finally {
      remove();
    }
  });

  it("keeps command palette modal targets open after the palette closes in the real run order", () => {
    const targets = [
      ["setSettingsOpen", "settingsOpen"],
      ["setEnvOpen", "envOpen"],
      ["setImportOpen", "importOpen"],
      ["setCodeOpen", "codeOpen"],
      ["setWsOpen", "wsOpen"],
    ] as const;
    useAppStore.setState({
      commandOpen: false,
      settingsOpen: false,
      envOpen: false,
      importOpen: false,
      codeOpen: false,
      wsOpen: false,
    });
    const remove = pushDialogLayer(Symbol("command-palette"));
    try {
      for (const [setter, field] of targets) {
        useAppStore.setState({ commandOpen: true });
        useAppStore.getState()[setter](true);
        expect(useAppStore.getState().commandOpen).toBe(false);
        expect(useAppStore.getState()[field]).toBe(true);
        // CommandPalette.run() 在 action 返回后的 finally 中仍会关闭一次面板层。
        useAppStore.getState().setCommandOpen(false);
        expect(useAppStore.getState().commandOpen).toBe(false);
        expect(useAppStore.getState()[field]).toBe(true);
        useAppStore.getState()[setter](false);
      }
    } finally {
      remove();
      useAppStore.setState({ commandOpen: false, settingsOpen: false, envOpen: false, importOpen: false, codeOpen: false, wsOpen: false });
    }
  });

  it("serializes all backup operations globally and blocks reset while they are pending", async () => {
    mocks.listBackups.mockResolvedValue([]);
    const result = { backup: "a.db", preRestoreBackup: "pre-restore-a.db" };
    let release!: (value: typeof result) => void;
    mocks.restoreBackup.mockReturnValueOnce(
      new Promise<typeof result>((resolve) => {
        release = resolve;
      }),
    );
    const first = useAppStore.getState().restoreBackup("a.db", true);
    await expect(useAppStore.getState().restoreBackup("b.db", true)).resolves.toEqual({ status: "skipped" });
    await expect(useAppStore.getState().deleteBackup("a.db")).resolves.toEqual({ status: "skipped" });
    await expect(useAppStore.getState().resetData()).resolves.toEqual({ status: "skipped" });
    expect(mocks.restoreBackup).toHaveBeenCalledTimes(1);
    expect(mocks.deleteBackup).not.toHaveBeenCalled();
    expect(mocks.resetData).not.toHaveBeenCalled();
    release(result);
    await expect(first).resolves.toEqual({ status: "success", value: result });
    mocks.deleteBackup.mockResolvedValueOnce(undefined);
    await expect(useAppStore.getState().deleteBackup("a.db")).resolves.toEqual({
      status: "success",
      value: undefined,
    });
  });

  it("keeps destructive state intact when an action fails or is already pending", async () => {
    const environment: Environment = { id: "e1", name: "Env", variables: [], revision: 1 };
    seed({ environments: [environment] });
    mocks.deleteEnvironment.mockRejectedValueOnce(new Error("db locked"));
    await expect(useAppStore.getState().deleteEnvironment("e1")).resolves.toEqual({
      status: "failed",
      error: expect.any(Error),
    });
    expect(useAppStore.getState().environments).toEqual([environment]);
    expect(toastMock.error).toHaveBeenCalledWith(expect.stringContaining("db locked"));

    mocks.deleteEnvironment.mockResolvedValueOnce(undefined);
    await expect(useAppStore.getState().deleteEnvironment("e1")).resolves.toEqual({
      status: "success",
      value: undefined,
    });
    expect(useAppStore.getState().environments).toEqual([]);
  });
});
