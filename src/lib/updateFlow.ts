import { formatBytes } from "./utils";

export interface UpdateProgressEvent {
  event: string;
  data?: { contentLength?: number; chunkLength?: number };
}

export interface InstallableUpdate {
  downloadAndInstall: (callback?: (event: UpdateProgressEvent) => void) => Promise<void>;
}

export type UpdateInstallResult = { status: "installed" } | { status: "backup-failed" };

export interface InstallUpdateOptions {
  /** Must resolve to a truthy value only when the pre-install backup succeeded. */
  createBackup: () => Promise<unknown>;
  onProgress?: (text: string) => void;
  /** Invoked after downloadAndInstall resolves (e.g. success toast + relaunch). */
  onInstalled?: () => Promise<void> | void;
}

/**
 * In-app updates must never install without a successful database backup.
 * Backup failure (resolved falsy or rejected) aborts before any download starts.
 */
export async function installUpdateWithBackup(
  update: InstallableUpdate,
  options: InstallUpdateOptions,
): Promise<UpdateInstallResult> {
  options.onProgress?.("准备备份…");
  let backup: unknown = null;
  try {
    backup = await options.createBackup();
  } catch {
    backup = null;
  }
  if (!backup) return { status: "backup-failed" };

  options.onProgress?.("正在下载更新…");
  let total = 0;
  let downloaded = 0;
  await update.downloadAndInstall((event) => {
    if (event.event === "Started") {
      total = event.data?.contentLength ?? 0;
      downloaded = 0;
      options.onProgress?.(total > 0 ? `开始下载 · ${formatBytes(total)}` : "开始下载…");
    } else if (event.event === "Progress") {
      total = event.data?.contentLength || total;
      downloaded += event.data?.chunkLength ?? 0;
      options.onProgress?.(
        total > 0 ? `正在下载 ${Math.min(100, Math.round((downloaded / total) * 100))}%` : "正在下载…",
      );
    } else if (event.event === "Finished") {
      options.onProgress?.("下载完成，正在安装…");
    }
  });
  options.onProgress?.("正在重启…");
  await options.onInstalled?.();
  return { status: "installed" };
}
