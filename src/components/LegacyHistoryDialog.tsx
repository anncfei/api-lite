import { AlertTriangle, Database, ShieldAlert } from "lucide-react";
import { toast } from "sonner";
import { useAppStore } from "../store";
import { backend, errorMessage } from "../lib/ipc";
import { Modal } from "./Modal";

export function LegacyHistoryDialog() {
  const legacy = useAppStore((state) => state.legacyHistory);
  const resolveLegacyHistory = useAppStore((state) => state.resolveLegacyHistory);

  if (!legacy?.pending) return null;

  const backup = async () => {
    try {
      const created = await backend.createSensitiveBackup();
      toast.warning(`已创建敏感备份 ${created.name}，它包含旧版明文历史，请妥善保管。`, { duration: 10000 });
    } catch (error) {
      toast.error(errorMessage(error));
    }
  };

  return (
    <Modal
      title="检测到旧版历史记录"
      subtitle="升级前需要明确处理这些数据，应用不会静默打开或自动清理"
      onClose={() => undefined}
      width="max-w-xl"
    >
      <div className="space-y-4">
        <div className="flex gap-3 rounded-lg border border-amber-400/30 bg-amber-400/5 px-3 py-3">
          <AlertTriangle size={18} className="mt-0.5 shrink-0 text-amber-500" />
          <div className="text-ui-sm leading-relaxed text-[var(--text-soft)]">
            数据库中有 <b className="text-[var(--text)]">{legacy.count}</b> 条来自旧版本的历史记录。
            它们可能包含当年未脱敏的 URL、请求头、请求体、响应或断言内容，并可能保存为明文。
            在继续使用前请选择如何处理。
          </div>
        </div>

        <div className="space-y-2">
          <button
            className="btn btn-primary h-auto w-full items-start justify-start gap-3 py-2.5 text-left"
            onClick={() => {
              if (window.confirm("清空全部旧历史？此操作不可恢复，且会执行磁盘擦除。")) {
                void resolveLegacyHistory("clear").then(
                  () => toast.success("旧历史已清空"),
                  (error) => toast.error(errorMessage(error)),
                );
              }
            }}
          >
            <ShieldAlert size={16} className="mt-0.5 shrink-0" />
            <span>
              <span className="block font-medium">清空历史（推荐）</span>
              <span className="mt-0.5 block text-ui-xs opacity-80">删除全部旧记录并执行 VACUUM，不可恢复。</span>
            </span>
          </button>

          <button
            className="btn h-auto w-full items-start justify-start gap-3 py-2.5 text-left"
            onClick={() => {
              if (window.confirm("将旧历史降级为仅保留方法、origin、状态、耗时等元数据？此操作不可恢复。")) {
                void resolveLegacyHistory("downgrade").then(
                  () => toast.success("旧历史已降级"),
                  (error) => toast.error(errorMessage(error)),
                );
              }
            }}
          >
            <Database size={16} className="mt-0.5 shrink-0" />
            <span>
              <span className="block font-medium">降级为仅元数据</span>
              <span className="mt-0.5 block text-ui-xs opacity-80">去掉 URL 路径/查询、请求头、请求体、响应和断言，只保留方法、origin、状态与耗时。</span>
            </span>
          </button>

          <button className="btn h-auto w-full items-start justify-start gap-3 py-2.5 text-left" onClick={() => void backup()}>
            <Database size={16} className="mt-0.5 shrink-0" />
            <span>
              <span className="block font-medium">先创建敏感备份（可选）</span>
              <span className="mt-0.5 block text-ui-xs opacity-80">生成 pre-v4-sensitive-* 文件；它包含明文历史，属于敏感文件且不会自动删除。</span>
            </span>
          </button>
        </div>

        <div className="flex justify-end gap-2 border-t border-[var(--border)] pt-3">
          <button
            className="btn btn-ghost"
            onClick={() => {
              void import("@tauri-apps/api/window")
                .then(({ getCurrentWindow }) => getCurrentWindow().close())
                .catch(() => window.close());
            }}
          >
            取消并退出应用
          </button>
        </div>
      </div>
    </Modal>
  );
}
