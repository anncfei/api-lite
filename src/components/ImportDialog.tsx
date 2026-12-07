import { useState } from "react";
import { toast } from "sonner";
import { FileJson2, FileText, Link2, Loader2 } from "lucide-react";
import { useAppStore } from "../store";
import { backend, errorMessage } from "../lib/ipc";
import { parseCurl } from "../lib/curl";
import { parseHar } from "../lib/har";
import { parsePostman } from "../lib/postman";
import type { Collection, RequestDoc } from "../types";
import { Modal } from "./Modal";

type ImportTab = "curl" | "har" | "postman";

const tabMeta: Array<{ value: ImportTab; label: string; hint: string; placeholder: string }> = [
  {
    value: "curl",
    label: "cURL",
    hint: "支持 PowerShell / cmd / bash 格式，自动识别 URL、Header、Body、认证与文件上传。",
    placeholder: `curl "https://httpbin.org/post" ^\n  -H "Content-Type: application/json" ^\n  -d "{\\"name\\":\\"ApiLite\\"}"`,
  },
  {
    value: "har",
    label: "HAR",
    hint: "浏览器开发者工具 → Network → 右键 → Save all as HAR with content，然后粘贴 JSON。",
    placeholder: '{ "log": { "version": "1.2", "entries": [ ... ] } }',
  },
  {
    value: "postman",
    label: "Postman",
    hint: "Postman → 集合 → … → Export → Collection v2.1，粘贴导出的 JSON。",
    placeholder: '{ "info": { "name": "My API", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json" }, "item": [ ... ] }',
  },
];

export function ImportDialog() {
  const open = useAppStore((state) => state.importOpen);
  const setOpen = useAppStore((state) => state.setImportOpen);
  const reloadAll = useAppStore((state) => state.reloadAll);
  const openRequest = useAppStore((state) => state.openRequest);
  const [tab, setTab] = useState<ImportTab>("curl");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [warnings, setWarnings] = useState<string[]>([]);
  const meta = tabMeta.find((item) => item.value === tab)!;

  const close = () => {
    if (busy) return;
    setOpen(false);
    setWarnings([]);
  };

  const run = async () => {
    if (!text.trim()) {
      toast.error("请粘贴要导入的内容");
      return;
    }
    setBusy(true);
    setWarnings([]);
    try {
      let collectionName = "导入的请求";
      let collection: Collection | undefined;
      let requests: RequestDoc[] = [];
      const notes: string[] = [];
      if (tab === "curl") {
        const parsed = parseCurl(text);
        requests = [parsed.request];
        for (const warning of parsed.warnings) notes.push(warning);
        collectionName = parsed.request.name || "cURL 导入";
      } else if (tab === "har") {
        const parsed = parseHar(text);
        requests = parsed.requests;
        for (const warning of parsed.warnings) notes.push(warning);
        collectionName = "HAR 导入";
      } else {
        const parsed = parsePostman(text);
        collection = parsed.collection;
        collectionName = parsed.collection.name || "Postman 导入";
        requests = parsed.requests;
        for (const warning of parsed.warnings) notes.push(warning);
      }
      if (!requests.length) {
        setWarnings(["没有解析到任何请求。请检查输入格式。"]);
        return;
      }
      const savedCollection = await backend.saveCollection({
        id: "",
        name: collectionName,
        description: collection?.description ?? "",
        variables: collection?.variables ?? [],
        auth: collection?.auth ?? { type: "none" },
        folders: collection?.folders ?? [],
      });
      const savedRequests: RequestDoc[] = [];
      for (const request of requests) {
        const saved = await backend.saveRequest({
          ...request,
          id: "",
          collectionId: savedCollection.id,
          folderId: null,
        });
        savedRequests.push(saved);
      }
      await reloadAll();
      if (savedRequests[0]) openRequest(savedRequests[0].id);
      setOpen(false);
      setText("");
      setWarnings([]);
      toast.success(`已导入 ${savedRequests.length} 个请求`);
      if (notes.length) toast.message("部分内容已跳过", { description: notes.slice(0, 3).join("；") });
    } catch (error) {
      setWarnings([errorMessage(error)]);
      toast.error("导入失败");
    } finally {
      setBusy(false);
    }
  };

  if (!open) return null;

  return (
    <Modal onClose={close} title="导入" subtitle="从 cURL、HAR 或 Postman 集合快速迁移请求" width="max-w-3xl">
      <div className="flex min-h-[460px] flex-col">
        <div className="flex items-center gap-1 border-b border-[var(--border)] px-4 py-2">
          {tabMeta.map((item) => (
            <button
              key={item.value}
              className={`flex h-7 items-center gap-1.5 rounded-md px-2.5 text-[11px] ${tab === item.value ? "bg-[var(--panel-3)] text-[var(--text)]" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`}
              onClick={() => {
                setTab(item.value);
                setWarnings([]);
              }}
            >
              {item.value === "curl" ? <Link2 size={12} /> : item.value === "har" ? <FileText size={12} /> : <FileJson2 size={12} />}
              {item.label}
            </button>
          ))}
        </div>
        <div className="px-5 pt-3 text-[10.5px] leading-relaxed text-[var(--text-faint)]">{meta.hint}</div>
        <textarea
          className="input mx-5 mt-2 min-h-[250px] flex-1 resize-none font-mono text-[10.5px] leading-relaxed"
          value={text}
          onChange={(event) => setText(event.target.value)}
          placeholder={meta.placeholder}
          spellCheck={false}
        />
        {warnings.length ? (
          <div className="mx-5 mt-2 rounded-md border border-amber-500/25 bg-amber-500/10 px-2.5 py-1.5 text-[10px] leading-relaxed text-amber-300">
            {warnings.slice(0, 5).map((warning, index) => (
              <div key={`${warning}-${index}`}>{warning}</div>
            ))}
          </div>
        ) : null}
        <div className="mt-3 flex items-center justify-end gap-2 border-t border-[var(--border)] px-5 py-3">
          <button className="btn btn-outline" onClick={close} disabled={busy}>
            取消
          </button>
          <button className="btn btn-primary" onClick={run} disabled={busy || !text.trim()}>
            {busy ? <Loader2 size={12} className="animate-spin" /> : null}
            {busy ? "导入中…" : "导入"}
          </button>
        </div>
      </div>
    </Modal>
  );
}
