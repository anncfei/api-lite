import { describe, expect, it, vi } from "vitest";
import { installUpdateWithBackup } from "../updateFlow";

function fakeUpdate(downloadAndInstall = vi.fn(async () => {})) {
  return { update: { downloadAndInstall }, downloadAndInstall };
}

describe("installUpdateWithBackup", () => {
  it("downloads and installs only after a successful backup", async () => {
    const { update, downloadAndInstall } = fakeUpdate();
    const onInstalled = vi.fn();
    const progress: string[] = [];
    const result = await installUpdateWithBackup(update, {
      createBackup: async () => ({ name: "backup-1" }),
      onProgress: (text) => progress.push(text),
      onInstalled,
    });
    expect(result).toEqual({ status: "installed" });
    expect(downloadAndInstall).toHaveBeenCalledTimes(1);
    expect(onInstalled).toHaveBeenCalledTimes(1);
    expect(progress[0]).toBe("准备备份…");
    expect(progress).toContain("正在下载更新…");
  });

  it("aborts before download when the backup resolves falsy", async () => {
    const { update, downloadAndInstall } = fakeUpdate();
    const onInstalled = vi.fn();
    const result = await installUpdateWithBackup(update, {
      createBackup: async () => null,
      onInstalled,
    });
    expect(result).toEqual({ status: "backup-failed" });
    expect(downloadAndInstall).not.toHaveBeenCalled();
    expect(onInstalled).not.toHaveBeenCalled();
  });

  it("aborts before download when the backup rejects", async () => {
    const { update, downloadAndInstall } = fakeUpdate();
    const onInstalled = vi.fn();
    const result = await installUpdateWithBackup(update, {
      createBackup: async () => {
        throw new Error("disk full");
      },
      onInstalled,
    });
    expect(result).toEqual({ status: "backup-failed" });
    expect(downloadAndInstall).not.toHaveBeenCalled();
    expect(onInstalled).not.toHaveBeenCalled();
  });

  it("reports progress events and does not call onInstalled when install fails", async () => {
    const downloadAndInstall = vi.fn(async (callback?: (event: { event: string; data?: { contentLength?: number; chunkLength?: number } }) => void) => {
      callback?.({ event: "Started", data: { contentLength: 100 } });
      callback?.({ event: "Progress", data: { chunkLength: 50 } });
      callback?.({ event: "Finished" });
      throw new Error("install failed");
    });
    const onInstalled = vi.fn();
    const progress: string[] = [];
    await expect(
      installUpdateWithBackup(
        { downloadAndInstall },
        {
          createBackup: async () => ({ name: "backup-1" }),
          onProgress: (text) => progress.push(text),
          onInstalled,
        },
      ),
    ).rejects.toThrow("install failed");
    expect(progress).toContain("开始下载 · 100 B");
    expect(progress).toContain("正在下载 50%");
    expect(progress).toContain("下载完成，正在安装…");
    expect(onInstalled).not.toHaveBeenCalled();
  });
});
