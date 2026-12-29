import { lazy, Suspense, useEffect } from "react";
import { Toaster, toast } from "sonner";
import { Wifi, Command, PlayCircle } from "lucide-react";
import { useAppStore } from "./store";
import { Sidebar } from "./components/Sidebar";
import { TabBar } from "./components/TabBar";
import { RequestPanel } from "./components/RequestPanel";
import { ImportDialog } from "./components/ImportDialog";
import { SettingsDialog } from "./components/SettingsDialog";
import { EnvironmentDialog } from "./components/EnvironmentDialog";
import { CodeDialog } from "./components/CodeDialog";
import { CommandPalette } from "./components/CommandPalette";
import { WsPanel } from "./components/WsPanel";
import { Modal } from "./components/Modal";
import { LegacyHistoryDialog } from "./components/LegacyHistoryDialog";
import { getDialogDepth } from "./lib/dialogStack";
import { handleAppShortcut } from "./lib/shortcuts";

const RunnerDialog = lazy(() => import("./components/RunnerDialog").then((module) => ({ default: module.RunnerDialog })));

export default function App() {
  const bootstrapped = useAppStore((state) => state.bootstrapped);
  const bootError = useAppStore((state) => state.bootError);
  const settings = useAppStore((state) => state.settings);
  const info = useAppStore((state) => state.info);
  const init = useAppStore((state) => state.init);
  const setCommandOpen = useAppStore((state) => state.setCommandOpen);
  const setSettingsOpen = useAppStore((state) => state.setSettingsOpen);
  const setWsOpen = useAppStore((state) => state.setWsOpen);
  const runnerOpen = useAppStore((state) => state.runnerOpen);
  const setRunnerOpen = useAppStore((state) => state.setRunnerOpen);
  const saveActive = useAppStore((state) => state.saveActive);
  const sendActive = useAppStore((state) => state.sendActive);
  const newRequest = useAppStore((state) => state.newRequest);
  const closeTab = useAppStore((state) => state.requestClose);
  const pendingCloseId = useAppStore((state) => state.pendingCloseId);
  const confirmClose = useAppStore((state) => state.confirmClose);
  const cancelClose = useAppStore((state) => state.cancelClose);
  const saveAndClose = useAppStore((state) => state.saveAndClose);
  const pendingCloseTab = useAppStore((state) =>
    pendingCloseId ? state.tabs.find((tab) => tab.id === pendingCloseId) : undefined,
  );
  const activeTabId = useAppStore((state) => state.activeTabId);
  const tabs = useAppStore((state) => state.tabs);
  const bootstrappedRef = useAppStore((state) => state.bootstrapped);
  const conflict = useAppStore((state) => state.conflict);
  const resolveConflict = useAppStore((state) => state.resolveConflict);

  useEffect(() => {
    void init();
  }, [init]);

  useEffect(() => {
    const theme = String(settings.theme ?? "dark");
    const media = window.matchMedia("(prefers-color-scheme: light)");
    const apply = () => {
      const light = theme === "light" || (theme === "system" && media.matches);
      document.documentElement.classList.toggle("light", light);
      document.documentElement.classList.toggle("compact", Boolean(settings.compact));
    };
    apply();
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [settings.theme, settings.compact]);

  useEffect(() => {
    const value = String(settings.fontScale ?? "large");
    const allowed = ["small", "normal", "large", "xlarge"];
    document.documentElement.dataset.fontSize = allowed.includes(value) ? value : "large";
  }, [settings.fontScale]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      handleAppShortcut(event, getDialogDepth() > 0, {
        command: () => setCommandOpen(true),
        send: () => void sendActive(),
        save: () => void saveActive(),
        newRequest: () => newRequest(),
        closeTab: () => {
          if (activeTabId) closeTab(activeTabId);
        },
      });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setCommandOpen, sendActive, saveActive, newRequest, activeTabId, closeTab]);

  useEffect(() => {
    if (!bootstrappedRef || settings.autoCheckUpdates === false) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void (async () => {
        try {
          const { check } = await import("@tauri-apps/plugin-updater");
          const update = await check();
          if (!cancelled && update) {
            toast(`发现新版本 v${update.version}`, {
              description: "可在设置 → 更新中下载安装，升级会保留本地数据。",
              duration: 8000,
              action: { label: "查看", onClick: () => setSettingsOpen(true) },
            });
          }
        } catch {
          // 开发模式或离线时静默
        }
      })();
    }, 5000);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [bootstrappedRef, settings.autoCheckUpdates, setSettingsOpen]);

  if (!bootstrapped) {
    return (
      <div className="flex h-screen w-screen flex-col items-center justify-center gap-4 bg-[var(--bg)]">
        <div className="flex h-14 w-14 items-center justify-center rounded-2xl bg-gradient-to-br from-emerald-300 to-emerald-600 text-2xl font-black text-emerald-950 shadow-[0_10px_40px_rgba(52,211,153,0.25)]">
          A
        </div>
        <div className="text-ui-base text-[var(--text-soft)]">正在加载 ApiLite…</div>
        <div className="h-0.5 w-36 overflow-hidden rounded bg-[var(--panel-3)]">
          <div className="h-full w-1/2 animate-pulse rounded bg-[var(--accent)]" />
        </div>
      </div>
    );
  }

  if (bootError) {
    return (
      <div className="flex h-screen w-screen flex-col items-center justify-center gap-3 bg-[var(--bg)] px-6 text-center">
        <div className="text-ui-base font-medium text-[var(--danger)]">ApiLite 启动失败</div>
        <div className="max-w-lg rounded-lg border border-[var(--border)] bg-[var(--panel)] px-4 py-3 font-mono text-ui-xs leading-relaxed text-[var(--text-soft)]">{bootError}</div>
        <button className="btn btn-primary" onClick={() => window.location.reload()}>
          重新加载
        </button>
        <div className="text-ui-xs text-[var(--text-faint)]">数据目录：{info?.dataDir ?? "—"}</div>
      </div>
    );
  }

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[var(--bg)] text-[var(--text)]">
      <div className="w-[276px] shrink-0 border-r border-[var(--border)]">
        <Sidebar />
      </div>
      <main className="flex min-w-0 flex-1 flex-col" data-app-main="" tabIndex={-1}>
        <TabBar />
        <div className="min-h-0 flex-1">
          <RequestPanel />
        </div>
        <div className="flex h-[24px] shrink-0 items-center gap-3 border-t border-[var(--border)] bg-[var(--panel-2)] px-3 text-ui-xs text-[var(--text-faint)]">
          <span className="flex items-center gap-1">
            <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" /> 本地模式
          </span>
          <span>v{info?.version ?? "0.1.0"}</span>
          <span className="text-[var(--border-strong)]">|</span>
          <span>{tabs.length} 个标签</span>
          <div className="ml-auto flex items-center gap-2">
            <button className="flex items-center gap-1 hover:text-[var(--text-soft)]" onClick={() => setRunnerOpen(true)}>
              <PlayCircle size={10} /> Runner
            </button>
            <button className="flex items-center gap-1 hover:text-[var(--text-soft)]" onClick={() => setWsOpen(true)}>
              <Wifi size={10} /> WebSocket
            </button>
            <button className="flex items-center gap-1 hover:text-[var(--text-soft)]" onClick={() => setCommandOpen(true)}>
              <Command size={10} /> K
            </button>
            <button className="hover:text-[var(--text-soft)]" onClick={() => setSettingsOpen(true)}>
              设置
            </button>
          </div>
        </div>
      </main>

      <ImportDialog />
      <SettingsDialog />
      <EnvironmentDialog />
      <CodeDialog />
      <WsPanel />
      {runnerOpen ? (
        <Suspense fallback={null}>
          <RunnerDialog />
        </Suspense>
      ) : null}
      <CommandPalette />
      <LegacyHistoryDialog />
      {conflict ? (
        <Modal
          title="配置版本冲突"
          subtitle="该配置已在别处被更新，保存未生效"
          onClose={() => void resolveConflict("cancel")}
          footer={
            <>
              <button className="btn" onClick={() => void resolveConflict("cancel")}>
                取消
              </button>
              <button className="btn" onClick={() => void resolveConflict("reload")}>
                重新加载最新
              </button>
              <button className="btn btn-primary" onClick={() => void resolveConflict("overwrite")}>
                保留我的修改并覆盖
              </button>
            </>
          }
        >
          <p className="text-ui-sm leading-relaxed text-[var(--text-soft)]">
            {conflict.kind === "collection" ? "集合" : "环境"}“{conflict.draft.name}”的版本已变化（最新版本 {conflict.currentRevision}）。
            重新加载会放弃当前草稿；覆盖会用你的修改替换最新版本。
          </p>
        </Modal>
      ) : null}
      {pendingCloseId ? (
        <Modal
          title="关闭未保存的标签？"
          onClose={cancelClose}
          footer={
            <>
              <button className="btn" onClick={cancelClose}>取消</button>
              <button className="btn" onClick={confirmClose}>放弃</button>
              <button className="btn btn-primary" onClick={() => void saveAndClose()}>保存并关闭</button>
            </>
          }
        >
          <p className="text-ui-sm text-[var(--text-soft)]">
            “{pendingCloseTab?.request.name || "未命名请求"}”还有未保存的修改，关闭后这些修改会丢失。
          </p>
        </Modal>
      ) : null}
      <Toaster theme="dark" position="bottom-right" closeButton toastOptions={{ className: "sonner-toast" }} />
    </div>
  );
}
