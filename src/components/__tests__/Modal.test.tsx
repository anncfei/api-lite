// @vitest-environment jsdom

import { act, useState, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { Modal } from "../Modal";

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

async function render(element: ReactNode) {
  await act(async () => {
    root?.render(element);
    await Promise.resolve();
  });
}

function makeTrigger(id = "trigger") {
  const trigger = document.createElement("button");
  trigger.id = id;
  trigger.textContent = "trigger";
  document.body.appendChild(trigger);
  trigger.focus();
  return trigger;
}

describe("Modal", () => {
  it("traps Tab focus, autofocuses, and closes on Escape when dismissible", async () => {
    const onClose = vi.fn();
    makeTrigger();
    await render(
      <Modal title="Dialog" onClose={onClose}>
        <button data-autofocus>First</button>
        <button id="last">Last</button>
      </Modal>,
    );
    const first = document.querySelector<HTMLButtonElement>("button[data-autofocus]")!;
    const last = document.getElementById("last") as HTMLButtonElement;
    const closeButton = document.querySelector<HTMLButtonElement>("[data-modal-close]")!;
    expect(document.activeElement).toBe(first);

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true }));
    });
    expect(document.activeElement).toBe(first);

    last.focus();
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", bubbles: true }));
    });
    expect(document.activeElement).toBe(closeButton);

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", shiftKey: true, bubbles: true }));
    });
    expect(document.activeElement).toBe(last);

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("closes only on backdrop itself and ignores undismissible dialogs", async () => {
    const onClose = vi.fn();
    await render(
      <Modal title="Dialog" onClose={onClose}>
        <button id="inner">Inner</button>
      </Modal>,
    );
    const backdrop = document.querySelector<HTMLElement>("[data-modal-backdrop]")!;
    const inner = document.getElementById("inner")!;
    await act(async () => {
      inner.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    });
    expect(onClose).not.toHaveBeenCalled();
    await act(async () => {
      backdrop.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    });
    expect(onClose).toHaveBeenCalledTimes(1);

    await render(
      <Modal title="Locked" onClose={onClose} dismissible={false}>
        <button>Inner</button>
      </Modal>,
    );
    onClose.mockClear();
    const lockedBackdrop = document.querySelector<HTMLElement>("[data-modal-backdrop]")!;
    expect(document.querySelector("[data-modal-close]")).toBeNull();
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      lockedBackdrop.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    });
    expect(onClose).not.toHaveBeenCalled();
  });

  it("restores focus only when valid, falling back to the main area", async () => {
    makeTrigger();
    await render(
      <Modal title="Dialog">
        <button data-autofocus>Inside</button>
      </Modal>,
    );
    await act(async () => {
      root?.unmount();
      root = undefined;
    });
    expect(document.activeElement?.id).toBe("trigger");

    container?.remove();
    container = document.createElement("div");
    document.body.appendChild(container);
    root = createRoot(container);
    const main = document.createElement("main");
    main.tabIndex = -1;
    main.setAttribute("data-app-main", "");
    document.body.appendChild(main);
    const trigger = makeTrigger("trigger-2");
    await render(
      <Modal title="Dialog">
        <button data-autofocus>Inside</button>
      </Modal>,
    );
    trigger.disabled = true;
    await act(async () => {
      root?.unmount();
      root = undefined;
    });
    expect(document.activeElement).toBe(main);
  });

  it("Escape closes only the top layer and restores its previous focus", async () => {
    const onFirstClose = vi.fn();
    const onTopClose = vi.fn();
    function Nested() {
      const [top, setTop] = useState(true);
      return (
        <>
          <Modal title="First" onClose={onFirstClose}>
            <button data-autofocus id="first-trigger">
              First
            </button>
          </Modal>
          {top ? (
            <Modal
              title="Top"
              onClose={() => {
                onTopClose();
                setTop(false);
              }}
            >
              <button data-autofocus id="top-trigger">
                Top
              </button>
            </Modal>
          ) : null}
        </>
      );
    }
    await render(<Nested />);
    expect(document.activeElement?.id).toBe("top-trigger");
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await Promise.resolve();
    });
    expect(onTopClose).toHaveBeenCalledTimes(1);
    expect(onFirstClose).not.toHaveBeenCalled();
    expect(document.activeElement?.id).toBe("first-trigger");

    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(onFirstClose).toHaveBeenCalledTimes(1);
  });
});
