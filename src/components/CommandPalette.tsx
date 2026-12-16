import { useEffect, useRef, type ReactNode } from "react";
import { Command } from "cmdk";
import { Clock3, FolderPlus, Import, Moon, Plus, Search, Settings, SlidersHorizontal, Sun } from "lucide-react";
import { useAppStore } from "../store";
import { historySearchText, historyTitle } from "../lib/historyDisplay";

export function CommandPalette() {
  const open = useAppStore((state) => state.commandOpen);
  const setOpen = useAppStore((state) => state.setCommandOpen);
  const requests = useAppStore((state) => state.requests);
  const history = useAppStore((state) => state.history);
  const settings = useAppStore((state) => state.settings);
  const openRequest = useAppStore((state) => state.openRequest);
  const openHistory = useAppStore((state) => state.openHistory);
  const newRequest = useAppStore((state) => state.newRequest);
  const setImportOpen = useAppStore((state) => state.setImportOpen);
  const setEnvOpen = useAppStore((state) => state.setEnvOpen);
  const setSettingsOpen = useAppStore((state) => state.setSettingsOpen);
  const updateSettings = useAppStore((state) => state.updateSettings);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    const timer = window.setTimeout(() => inputRef.current?.focus(), 30);
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("keydown", onKey);
    };
  }, [open, setOpen]);

  if (!open) return null;

  const run = (action: () => void) => {
    setOpen(false);
    action();
  };

  return (
    <div className="fade-in fixed inset-0 z-[60] flex items-start justify-center bg-black/50 px-4 pt-[14vh] backdrop-blur-[2px]" onMouseDown={(event) => event.target === event.currentTarget && setOpen(false)}>
      <Command label="命令面板" className="panel slide-up w-full max-w-[560px] overflow-hidden shadow-2xl" loop>
        <div className="flex items-center gap-2 border-b border-[var(--border)] px-3.5">
          <Search size={14} className="shrink-0 text-[var(--text-faint)]" />
          <Command.Input ref={inputRef} placeholder="搜索请求或输入命令…" className="h-11 min-w-0 flex-1 bg-transparent text-ui-base text-[var(--text)] outline-none placeholder:text-[var(--text-faint)]" />
          <kbd className="kbd">Esc</kbd>
        </div>
        <Command.List className="max-h-[380px] overflow-auto scroll-thin p-1.5">
          <Command.Empty className="px-3 py-8 text-center text-ui-sm text-[var(--text-faint)]">没有匹配结果</Command.Empty>

          <Command.Group heading="操作" className="[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-ui-xs [&_[cmdk-group-heading]]:font-semibold [&_[cmdk-group-heading]]:text-[var(--text-faint)]">
            <Item onSelect={() => run(() => newRequest())} icon={<Plus size={13} />} label="新建请求" hint="Ctrl T" />
            <Item onSelect={() => run(() => setImportOpen(true))} icon={<Import size={13} />} label="导入 cURL / HAR / Postman" />
            <Item onSelect={() => run(() => setEnvOpen(true))} icon={<SlidersHorizontal size={13} />} label="管理环境变量" />
            <Item onSelect={() => run(() => setSettingsOpen(true))} icon={<Settings size={13} />} label="打开设置" />
            <Item
              onSelect={() => run(() => void updateSettings("theme", settings.theme === "light" ? "dark" : "light"))}
              icon={settings.theme === "light" ? <Moon size={13} /> : <Sun size={13} />}
              label={settings.theme === "light" ? "切换到深色主题" : "切换到浅色主题"}
            />
          </Command.Group>

          {requests.length ? (
            <Command.Group heading="请求" className="[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-ui-xs [&_[cmdk-group-heading]]:font-semibold [&_[cmdk-group-heading]]:text-[var(--text-faint)]">
              {requests.map((request) => (
                <Item key={request.id} value={`${request.method} ${request.name} ${request.url}`} onSelect={() => run(() => openRequest(request.id))} icon={<FolderPlus size={13} />} label={request.name || "未命名请求"} hint={request.method} />
              ))}
            </Command.Group>
          ) : null}

          {history.length ? (
            <Command.Group heading="最近" className="[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:py-1 [&_[cmdk-group-heading]]:text-ui-xs [&_[cmdk-group-heading]]:font-semibold [&_[cmdk-group-heading]]:text-[var(--text-faint)]">
              {history.slice(0, 6).map((entry) => (
            <Item key={entry.id} value={historySearchText(entry)} onSelect={() => run(() => openHistory(entry))} icon={<Clock3 size={13} />} label={historyTitle(entry)} hint={entry.method} />
              ))}
            </Command.Group>
          ) : null}
        </Command.List>
      </Command>
    </div>
  );
}

function Item({ onSelect, icon, label, hint, value }: { onSelect: () => void; icon: ReactNode; label: string; hint?: string; value?: string }) {
  return (
    <Command.Item
      value={value ?? label}
      onSelect={onSelect}
      className="flex cursor-pointer items-center gap-2.5 rounded-md px-2.5 py-2 text-ui-sm text-[var(--text-soft)] outline-none data-[selected=true]:bg-[var(--panel-3)] data-[selected=true]:text-[var(--text)]"
    >
      <span className="text-[var(--text-faint)]">{icon}</span>
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {hint ? <span className="font-mono text-ui-xs text-[var(--text-faint)]">{hint}</span> : null}
    </Command.Item>
  );
}
