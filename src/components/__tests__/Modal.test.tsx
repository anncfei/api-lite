// @vitest-environment jsdom

import { act, useLayoutEffect, useRef, useState, type ReactNode } from "react";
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

  it("restores focus to the originating button inside the parent dialog after a nested confirm closes", async () => {
    function Nested() {
      const [top, setTop] = useState(false);
      return (
        <>
          <Modal title="Parent" onClose={() => undefined}>
            <button data-autofocus id="open-top" onClick={() => setTop(true)}>
              Open confirm
            </button>
          </Modal>
          {top ? (
            <Modal title="Confirm" onClose={() => setTop(false)}>
              <button data-autofocus id="confirm-cancel" onClick={() => setTop(false)}>
                Cancel
              </button>
            </Modal>
          ) : null}
        </>
      );
    }
    await render(<Nested />);
    const trigger = document.getElementById("open-top")!;
    expect(document.activeElement).toBe(trigger);
    await act(async () => {
      trigger.click();
      await Promise.resolve();
    });
    expect(document.activeElement?.id).toBe("confirm-cancel");
    await act(async () => {
      document.getElementById("confirm-cancel")!.click();
      await Promise.resolve();
    });
    expect(document.activeElement).toBe(trigger);
    expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);
  });

  it("falls back to the remaining top dialog when the previous trigger becomes disabled or hidden", async () => {
    function Nested() {
      const [top, setTop] = useState(false);
      const [disabled, setDisabled] = useState(false);
      return (
        <>
          <Modal title="Parent" onClose={() => undefined}>
            <button
              data-autofocus
              id="open-top"
              disabled={disabled}
              onClick={() => {
                setDisabled(true);
                setTop(true);
              }}
            >
              Open confirm
            </button>
          </Modal>
          {top ? (
            <Modal title="Confirm" onClose={() => setTop(false)}>
              <button data-autofocus id="confirm-cancel" onClick={() => setTop(false)}>
                Cancel
              </button>
            </Modal>
          ) : null}
        </>
      );
    }
    await render(<Nested />);
    await act(async () => {
      document.getElementById("open-top")!.click();
      await Promise.resolve();
    });
    const parent = document.querySelectorAll<HTMLElement>('[role="dialog"]')[0];
    await act(async () => {
      document.getElementById("confirm-cancel")!.click();
      await Promise.resolve();
    });
    expect(parent.contains(document.activeElement)).toBe(true);
    expect(document.activeElement?.id).not.toBe("open-top");
  });

  it("keeps z-index in stack order, including when a later dialog opens above an earlier one", async () => {
    function Nested() {
      const [top, setTop] = useState(true);
      return (
        <>
          <Modal title="First" onClose={() => undefined}>
            <button>First</button>
          </Modal>
          {top ? (
            <Modal title="Top" onClose={() => setTop(false)}>
              <button data-autofocus>Top</button>
            </Modal>
          ) : null}
        </>
      );
    }
    await render(<Nested />);
    const backdrops = Array.from(document.querySelectorAll<HTMLElement>("[data-modal-backdrop]"));
    expect(Number(backdrops[0].style.zIndex)).toBe(50);
    expect(Number(backdrops[1].style.zIndex)).toBe(60);
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await Promise.resolve();
    });
    const remaining = document.querySelector<HTMLElement>("[data-modal-backdrop]");
    expect(Number(remaining!.style.zIndex)).toBe(50);
  });

  it("starts a later dialog at its stack z-index before effects settle", async () => {
    const seen: Array<string | undefined> = [];
    function ZProbe() {
      const ref = useRef<HTMLButtonElement>(null);
      useLayoutEffect(() => {
        seen.push(ref.current?.closest<HTMLElement>("[data-modal-backdrop]")?.style.zIndex);
      }, []);
      return <button ref={ref}>Probe</button>;
    }
    function Nested() {
      const [top, setTop] = useState(false);
      return (
        <>
          <Modal title="First" onClose={() => undefined}>
            <button data-autofocus id="open-top" onClick={() => setTop(true)}>
              Open
            </button>
          </Modal>
          {top ? (
            <Modal title="Top" onClose={() => undefined}>
              <ZProbe />
            </Modal>
          ) : null}
        </>
      );
    }
    await render(<Nested />);
    await act(async () => {
      document.getElementById("open-top")!.click();
      await Promise.resolve();
    });
    expect(seen[0]).toBe("60");
    const backdrops = Array.from(document.querySelectorAll<HTMLElement>("[data-modal-backdrop]"));
    expect(backdrops.map((backdrop) => Number(backdrop.style.zIndex))).toEqual([50, 60]);
  });

  it("falls back to the first enabled control when the preferred autofocus target is disabled", async () => {
    await render(
      <Modal title="Dialog">
        <button data-autofocus disabled>
          Unavailable
        </button>
        <button id="usable">Usable</button>
      </Modal>,
    );
    expect(document.activeElement?.id).toBe("usable");
  });

  it("falls back to the remaining dialog's enabled control when its autofocus target becomes unavailable", async () => {
    function Nested() {
      const [top, setTop] = useState(false);
      const [disabled, setDisabled] = useState(false);
      return (
        <>
          <Modal title="Parent" onClose={() => undefined} dismissible={false}>
            <button
              data-autofocus
              id="parent-open"
              disabled={disabled}
              onClick={() => {
                setDisabled(true);
                setTop(true);
              }}
            >
              Open
            </button>
            <button id="parent-fallback">Fallback</button>
          </Modal>
          {top ? (
            <Modal title="Child" onClose={() => undefined} dismissible={false}>
              <button data-autofocus id="child-close" onClick={() => setTop(false)}>
                Close
              </button>
            </Modal>
          ) : null}
        </>
      );
    }
    await render(<Nested />);
    expect(document.activeElement?.id).toBe("parent-open");
    await act(async () => {
      document.getElementById("parent-open")!.click();
      await Promise.resolve();
    });
    expect(document.activeElement?.id).toBe("child-close");
    await act(async () => {
      document.getElementById("child-close")!.click();
      await Promise.resolve();
    });
    expect(document.activeElement?.id).toBe("parent-fallback");
  });
});
