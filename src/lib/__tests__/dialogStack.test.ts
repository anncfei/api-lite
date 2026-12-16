import { afterEach, describe, expect, it } from "vitest";
import { getDialogDepth, isTopDialogLayer, pushDialogLayer } from "../dialogStack";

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
});
