// @vitest-environment jsdom

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../lib/ipc", () => ({
  backend: { setSetting: vi.fn().mockResolvedValue(undefined) },
  closeWs: vi.fn(),
  connectWs: vi.fn(),
  errorMessage: (error: unknown) => (error instanceof Error ? error.message : String(error)),
  sendHttp: vi.fn(),
  sendWs: vi.fn(),
}));

import { defaultRequest } from "../../lib/request";
import { useAppStore } from "../../store";
import { CommandPalette } from "../CommandPalette";

const actEnvironment = globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean };
actEnvironment.IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement | undefined;
let root: Root | undefined;

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "getClientRects", {
    configurable: true,
    value: () => [{ x: 0, y: 0, width: 1, height: 1, top: 0, right: 1, bottom: 1, left: 0 }] as unknown as DOMRectList,
  });
  Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
    configurable: true,
    value: vi.fn(),
  });
  Object.defineProperty(globalThis, "ResizeObserver", {
    configurable: true,
    value: class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  });
});

beforeEach(async () => {
  useAppStore.setState({
    commandOpen: false,
    settingsOpen: false,
    envOpen: false,
    importOpen: false,
    codeOpen: false,
    wsOpen: false,
    runnerOpen: false,
    requests: [],
    history: [],
    tabs: [],
    activeTabId: null,
    settings: { theme: "dark" },
  });
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => {
    root?.render(<CommandPalette />);
    await Promise.resolve();
  });
});

afterEach(() => {
  if (root) {
    act(() => root?.unmount());
    root = undefined;
  }
  container?.remove();
  container = undefined;
  document.body.innerHTML = "";
});

async function openPalette() {
  await act(async () => {
    useAppStore.getState().setCommandOpen(true);
    await Promise.resolve();
  });
  expect(document.querySelector('[role="dialog"][aria-label="命令面板"]')).toBeTruthy();
}

async function choose(label: string) {
  const item = Array.from(document.querySelectorAll<HTMLElement>("[cmdk-item]")).find((element) =>
    element.textContent?.replace(/\s+/g, " ").trim().includes(label),
  );
  expect(item, `palette item "${label}"`).toBeTruthy();
  await act(async () => {
    item!.click();
    await Promise.resolve();
    await Promise.resolve();
  });
  expect(useAppStore.getState().commandOpen).toBe(false);
  expect(document.querySelector('[aria-label="命令面板"]')).toBeNull();
}

describe("CommandPalette", () => {
  it.each([
    ["打开设置", "settingsOpen"],
    ["管理环境变量", "envOpen"],
    ["导入 cURL / HAR / Postman", "importOpen"],
    ["打开 Runner（批量运行）", "runnerOpen"],
  ] as const)("opens %s through the real palette selection order", async (label, field) => {
    await openPalette();
    await choose(label);
    expect(useAppStore.getState()[field]).toBe(true);
  });

  it("still creates a request and opens request and history items", async () => {
    await openPalette();
    await choose("新建请求");
    expect(useAppStore.getState().tabs).toHaveLength(1);
    expect(useAppStore.getState().tabs[0].dirty).toBe(true);

    const request = { ...defaultRequest(null), id: "req-1", name: "健康检查", url: "http://127.0.0.1/health" };
    act(() => useAppStore.setState({ requests: [request] }));
    await openPalette();
    await choose("健康检查");
    expect(useAppStore.getState().tabs.at(-1)?.request.name).toBe("健康检查");
    expect(useAppStore.getState().activeTabId).toBe(useAppStore.getState().tabs.at(-1)?.id);
  });

  it("toggles the theme and closes the palette", async () => {
    await openPalette();
    await choose("切换到浅色主题");
    expect(useAppStore.getState().settings.theme).toBe("light");
  });
});
