import { afterEach, describe, expect, it, vi } from "vitest";
import {
  getDialogDepth,
  getNextDialogZIndex,
  getDialogZIndex,
  getTopDialogPanel,
  isTopDialogLayer,
  pushDialogLayer,
  subscribeDialogLayers,
} from "../dialogStack";

describe("dialogStack", () => {
  const originalDocument = Object.getOwnPropertyDescriptor(globalThis, "document");

  afterEach(() => {
    if (originalDocument) Object.defineProperty(globalThis, "document", originalDocument);
    else delete (globalThis as { document?: unknown }).document;
  });

  it("only the top layer is dismissible and depth returns to zero", () => {
    const first = Symbol("first");
    const second = Symbol("second");
    const disposeFirst = pushDialogLayer(first);
    const disposeSecond = pushDialogLayer(second);

    expect(getDialogDepth()).toBe(2);
    expect(isTopDialogLayer(first)).toBe(false);
    expect(isTopDialogLayer(second)).toBe(true);

    disposeSecond();
    expect(getDialogDepth()).toBe(1);
    expect(isTopDialogLayer(first)).toBe(true);
    disposeSecond();
    expect(getDialogDepth()).toBe(1);

    disposeFirst();
    expect(getDialogDepth()).toBe(0);
    expect(isTopDialogLayer(first)).toBe(false);
  });

  it("locks body scroll while any layer is open and restores it after the last closes", () => {
    const style = { overflow: "auto" };
    Object.defineProperty(globalThis, "document", {
      configurable: true,
      value: { body: { style } },
    });

    const first = pushDialogLayer(Symbol("first"));
    expect(style.overflow).toBe("hidden");
    const second = pushDialogLayer(Symbol("second"));
    expect(style.overflow).toBe("hidden");

    first();
    expect(style.overflow).toBe("hidden");
    second();
    expect(style.overflow).toBe("auto");
  });

  it("assigns z-index by stack order and recomputes when layers close out of order", () => {
    const first = Symbol("first");
    const second = Symbol("second");
    const third = Symbol("third");
    const panel = { id: "top-panel" } as unknown as HTMLElement;
    expect(getNextDialogZIndex()).toBe(50);
    const disposeFirst = pushDialogLayer(first);
    expect(getNextDialogZIndex()).toBe(60);
    const disposeSecond = pushDialogLayer(second);
    expect(getNextDialogZIndex()).toBe(70);
    const disposeThird = pushDialogLayer(third, panel);
    expect(getNextDialogZIndex()).toBe(80);
    expect(getDialogZIndex(first)).toBe(50);
    expect(getDialogZIndex(second)).toBe(60);
    expect(getDialogZIndex(third)).toBe(70);
    expect(getTopDialogPanel()).toBe(panel);

    disposeSecond();
    expect(getNextDialogZIndex()).toBe(70);
    expect(getDialogZIndex(first)).toBe(50);
    expect(getDialogZIndex(third)).toBe(60);
    expect(getDialogZIndex(second)).toBeNull();
    expect(getTopDialogPanel()).toBe(panel);
    disposeThird();
    expect(getNextDialogZIndex()).toBe(60);
    disposeFirst();
    expect(getDialogDepth()).toBe(0);
    expect(getNextDialogZIndex()).toBe(50);
    expect(getTopDialogPanel()).toBeNull();
  });

  it("notifies subscribers on push and dispose and supports unsubscribe", () => {
    const listener = vi.fn();
    const unsubscribe = subscribeDialogLayers(listener);
    const dispose = pushDialogLayer(Symbol("layer"));
    expect(listener).toHaveBeenCalledTimes(1);
    dispose();
    expect(listener).toHaveBeenCalledTimes(2);
    dispose();
    expect(listener).toHaveBeenCalledTimes(2);
    unsubscribe();
    const disposeAgain = pushDialogLayer(Symbol("again"));
    expect(listener).toHaveBeenCalledTimes(2);
    disposeAgain();
  });
});
