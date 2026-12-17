// @vitest-environment jsdom

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";
import {
  CONFIRM_ARM_MS,
  ConfirmProvider,
  useConfirm,
  type DialogController,
} from "../ConfirmDialog";

const actEnvironment = globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean };
actEnvironment.IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement | undefined;
let root: Root | undefined;
let controller: DialogController;

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "getClientRects", {
    configurable: true,
    value: () => [{ x: 0, y: 0, width: 1, height: 1, top: 0, right: 1, bottom: 1, left: 0 }] as unknown as DOMRectList,
  });
});

beforeEach(() => {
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

function Harness() {
  controller = useConfirm();
  return <button id="trigger">open</button>;
}

async function mountProvider() {
  await act(async () => {
    root?.render(
      <ConfirmProvider>
        <Harness />
      </ConfirmProvider>,
    );
    await Promise.resolve();
  });
}

function actionButton() {
  return document.querySelector<HTMLButtonElement>("[data-confirm-action]")!;
}

function cancelButton() {
  return document.querySelector<HTMLButtonElement>("[data-confirm-cancel]")!;
}

describe("ConfirmProvider", () => {
  it("queues dialogs, focuses cancel, and resolves each request once", async () => {
    await mountProvider();
    document.getElementById("trigger")?.focus();
    let first!: Promise<boolean>;
    let second!: Promise<boolean>;
    await act(async () => {
      first = controller.confirm({ title: "First", message: "one" });
      second = controller.confirm({ title: "Second", message: "two" });
      await Promise.resolve();
    });
    expect(document.body.textContent).toContain("First");
    expect(document.activeElement).toBe(cancelButton());
    await act(async () => {
      cancelButton().click();
      await Promise.resolve();
    });
    await expect(first).resolves.toBe(false);
    expect(document.body.textContent).toContain("Second");
    expect(document.activeElement).toBe(cancelButton());
    await act(async () => {
      cancelButton().click();
      await Promise.resolve();
    });
    await expect(second).resolves.toBe(false);
    expect(document.querySelector("[data-confirm-action]")).toBeNull();
  });

  it("arms the next primary action for 300ms and ignores double clicks", async () => {
    await mountProvider();
    let first!: Promise<boolean>;
    let second!: Promise<boolean>;
    await act(async () => {
      first = controller.confirm({ title: "First", message: "one" });
      second = controller.confirm({ title: "Second", message: "two" });
      await Promise.resolve();
    });
    const firstAction = actionButton();
    expect(firstAction.disabled).toBe(false);
    await act(async () => {
      firstAction.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 2 }));
      await Promise.resolve();
    });
    let firstSettled = false;
    void first.then(() => {
      firstSettled = true;
    });
    await Promise.resolve();
    expect(firstSettled).toBe(false);

    await act(async () => {
      firstAction.click();
      await Promise.resolve();
    });
    await expect(first).resolves.toBe(true);
    expect(document.body.textContent).toContain("Second");
    const secondAction = actionButton();
    expect(secondAction.disabled).toBe(true);
    await act(async () => {
      secondAction.click();
      await Promise.resolve();
    });
    let secondSettled = false;
    void second.then(() => {
      secondSettled = true;
    });
    await Promise.resolve();
    expect(secondSettled).toBe(false);

    await act(async () => {
      await new Promise((resolve) => window.setTimeout(resolve, CONFIRM_ARM_MS + 40));
    });
    expect(actionButton().disabled).toBe(false);
    await act(async () => {
      actionButton().click();
      await Promise.resolve();
    });
    await expect(second).resolves.toBe(true);
  });

  it("supports notify dialogs and stable controller identity", async () => {
    await mountProvider();
    const firstController = controller;
    let notice!: Promise<void>;
    await act(async () => {
      notice = controller.notify({ title: "Notice", message: "hello" });
      await Promise.resolve();
    });
    expect(controller).toBe(firstController);
    expect(document.querySelector("[data-confirm-cancel]")).toBeNull();
    expect(actionButton().disabled).toBe(false);
    await act(async () => {
      actionButton().click();
      await Promise.resolve();
    });
    await expect(notice).resolves.toBeUndefined();
  });

  it("resolves pending dialogs when the provider unmounts", async () => {
    await mountProvider();
    let first!: Promise<boolean>;
    let notice!: Promise<void>;
    await act(async () => {
      first = controller.confirm({ title: "One", message: "one" });
      notice = controller.notify({ title: "Two", message: "two" });
      await Promise.resolve();
    });
    await act(async () => {
      root?.unmount();
      root = undefined;
      await Promise.resolve();
    });
    await expect(first).resolves.toBe(false);
    await expect(notice).resolves.toBeUndefined();
  });
});
