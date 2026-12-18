// @vitest-environment jsdom

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { Environment } from "../../types";

const deleteEnvironment = vi.fn();
const setOpen = vi.fn();

const environment: Environment = {
  id: "env-1",
  name: "本地",
  revision: 3,
  variables: [{ id: "var-1", key: "baseUrl", value: "http://localhost:3000", enabled: true, secret: false }],
};

const state = {
  envOpen: true,
  setEnvOpen: setOpen,
  environments: [environment],
  settings: { activeEnvId: "env-1" },
  saveEnvironment: vi.fn(),
  deleteEnvironment,
  setActiveEnv: vi.fn(),
  reloadEnvironments: vi.fn(),
};

function useStore<T>(selector: (value: typeof state) => T): T {
  return selector(state);
}
useStore.getState = () => state;

vi.mock("../../store", () => ({ useAppStore: useStore }));
vi.mock("sonner", () => ({ toast: { error: vi.fn(), warning: vi.fn(), success: vi.fn() } }));

import { ConfirmProvider } from "../ConfirmDialog";
import { EnvironmentDialog } from "../EnvironmentDialog";

const actEnvironment = globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean };
actEnvironment.IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement | undefined;
let root: Root | undefined;

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "getClientRects", {
    configurable: true,
    value: () => [{ x: 0, y: 0, width: 1, height: 1, top: 0, right: 1, bottom: 1, left: 0 }] as unknown as DOMRectList,
  });
});

beforeEach(() => {
  deleteEnvironment.mockReset();
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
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

describe("EnvironmentDialog", () => {
  it("keeps the current draft when deleting the environment fails", async () => {
    deleteEnvironment.mockResolvedValue({ status: "failed", error: "数据库被占用" });
    await act(async () => {
      root?.render(
        <ConfirmProvider>
          <EnvironmentDialog />
        </ConfirmProvider>,
      );
      await Promise.resolve();
    });
    const removeButton = Array.from(document.querySelectorAll("button")).find((button) =>
      button.textContent?.includes("删除环境"),
    );
    expect(removeButton).toBeTruthy();
    await act(async () => {
      removeButton!.click();
      await Promise.resolve();
    });
    const confirmButton = document.querySelector<HTMLButtonElement>("[data-confirm-action]");
    expect(confirmButton).toBeTruthy();
    await act(async () => {
      confirmButton!.click();
      await Promise.resolve();
    });
    await act(async () => {
      await Promise.resolve();
    });
    expect(deleteEnvironment).toHaveBeenCalledWith("env-1");
    expect(document.body.textContent).toContain("环境变量");
    const nameInput = document.querySelector<HTMLInputElement>('input[placeholder="环境名称"]');
    expect(nameInput?.value).toBe("本地");
  });
});
