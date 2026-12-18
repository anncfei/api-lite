import { describe, expect, it, vi } from "vitest";
import { classifyAppShortcut, handleAppShortcut, type AppShortcutActions } from "../shortcuts";

function event(overrides: Partial<KeyboardEvent> = {}): KeyboardEvent & { preventDefault: ReturnType<typeof vi.fn> } {
  return {
    key: "s",
    ctrlKey: true,
    metaKey: false,
    altKey: false,
    isComposing: false,
    defaultPrevented: false,
    preventDefault: vi.fn(),
    ...overrides,
  } as unknown as KeyboardEvent & { preventDefault: ReturnType<typeof vi.fn> };
}

function actions(): AppShortcutActions {
  return {
    command: vi.fn(),
    send: vi.fn(),
    save: vi.fn(),
    newRequest: vi.fn(),
    closeTab: vi.fn(),
  };
}

describe("classifyAppShortcut", () => {
  it("maps Ctrl/Cmd shortcuts and ignores non-shortcut input", () => {
    expect(classifyAppShortcut(event({ key: "k" }))).toBe("command");
    expect(classifyAppShortcut(event({ key: "K", metaKey: true, ctrlKey: false }))).toBe("command");
    expect(classifyAppShortcut(event({ key: "Enter" }))).toBe("send");
    expect(classifyAppShortcut(event({ key: "S" }))).toBe("save");
    expect(classifyAppShortcut(event({ key: "t" }))).toBe("newRequest");
    expect(classifyAppShortcut(event({ key: "w" }))).toBe("closeTab");
    expect(classifyAppShortcut(event({ ctrlKey: false }))).toBeNull();
    expect(classifyAppShortcut(event({ altKey: true }))).toBeNull();
    expect(classifyAppShortcut(event({ isComposing: true }))).toBeNull();
    expect(classifyAppShortcut(event({ defaultPrevented: true }))).toBeNull();
  });
});

describe("handleAppShortcut", () => {
  it("dispatches shortcuts when no dialog blocks them", () => {
    const callbacks = actions();
    const keyEvent = event({ key: "t" });
    expect(handleAppShortcut(keyEvent, false, callbacks)).toBe("newRequest");
    expect(keyEvent.preventDefault).toHaveBeenCalledTimes(1);
    expect(callbacks.newRequest).toHaveBeenCalledTimes(1);
    expect(callbacks.save).not.toHaveBeenCalled();
  });

  it("prevents default but does not dispatch any app action while a dialog is blocked", () => {
    for (const key of ["k", "Enter", "s", "t", "w"]) {
      const callbacks = actions();
      const keyEvent = event({ key });
      expect(handleAppShortcut(keyEvent, true, callbacks)).not.toBeNull();
      expect(keyEvent.preventDefault).toHaveBeenCalledTimes(1);
      for (const action of Object.values(callbacks)) {
        expect(action).not.toHaveBeenCalled();
      }
    }
  });

  it("leaves unrelated keys untouched", () => {
    const callbacks = actions();
    const keyEvent = event({ key: "a" });
    expect(handleAppShortcut(keyEvent, false, callbacks)).toBeNull();
    expect(keyEvent.preventDefault).not.toHaveBeenCalled();
    for (const action of Object.values(callbacks)) {
      expect(action).not.toHaveBeenCalled();
    }
  });
});
