export type AppShortcut = "command" | "send" | "save" | "newRequest" | "closeTab";

type ShortcutEvent = Pick<
  KeyboardEvent,
  "key" | "ctrlKey" | "metaKey" | "altKey" | "isComposing" | "defaultPrevented"
>;

export function classifyAppShortcut(event: ShortcutEvent): AppShortcut | null {
  if (event.defaultPrevented || event.isComposing || event.altKey) return null;
  if (!(event.ctrlKey || event.metaKey)) return null;
  const key = event.key.toLowerCase();
  if (key === "k") return "command";
  if (event.key === "Enter") return "send";
  if (key === "s") return "save";
  if (key === "t") return "newRequest";
  if (key === "w") return "closeTab";
  return null;
}

export type AppShortcutActions = Record<AppShortcut, () => void>;

export function handleAppShortcut(
  event: ShortcutEvent & Pick<KeyboardEvent, "preventDefault">,
  blocked: boolean,
  actions: AppShortcutActions,
): AppShortcut | null {
  const shortcut = classifyAppShortcut(event);
  if (!shortcut) return null;
  event.preventDefault();
  if (blocked) return shortcut;
  actions[shortcut]();
  return shortcut;
}
