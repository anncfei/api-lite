import { useMemo, useState } from "react";
import { Check, Copy } from "lucide-react";
import { toast } from "sonner";
import { useAppStore, getActiveTab } from "../store";
import { codeLanguageLabels, generateCode, type CodeLanguage } from "../lib/codegen";
import { collectVariables } from "../lib/request";
import { copyText } from "../lib/utils";
import { CodeEditor } from "./CodeEditor";
import { Modal } from "./Modal";

const languages = Object.keys(codeLanguageLabels) as CodeLanguage[];

export function CodeDialog() {
  const open = useAppStore((state) => state.codeOpen);
  const setOpen = useAppStore((state) => state.setCodeOpen);
  const tab = useAppStore(() => getActiveTab());
  const collections = useAppStore((state) => state.collections);
  const environments = useAppStore((state) => state.environments);
  const settings = useAppStore((state) => state.settings);
  const [language, setLanguage] = useState<CodeLanguage>("curl");
  const [copied, setCopied] = useState(false);

  const code = useMemo(() => {
    if (!tab) return "";
    try {
      const collection = collections.find((item) => item.id === tab.request.collectionId);
      const environment = environments.find((item) => item.id === String(settings.activeEnvId ?? ""));
      const scopes = collectVariables(collection, environment, settings.globalVariables, tab.runtimeVars);
      return generateCode(language, tab.request, scopes);
    } catch (error) {
      return `// 生成失败：${error instanceof Error ? error.message : String(error)}`;
    }
  }, [tab, collections, environments, settings.activeEnvId, settings.globalVariables, language]);

  if (!open || !tab) return null;

  return (
    <Modal onClose={() => setOpen(false)} title="生成代码" subtitle="把当前请求转换为可执行的代码片段" width="max-w-3xl">
      <div className="flex min-h-[400px] flex-col">
        <div className="mb-2 flex flex-wrap items-center gap-1">
          {languages.map((item) => (
            <button key={item} className={`h-6 rounded-md px-2 text-[10px] ${language === item ? "bg-[var(--panel-3)] text-[var(--text)]" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`} onClick={() => setLanguage(item)}>
              {codeLanguageLabels[item]}
            </button>
          ))}
          <button
            className="btn btn-outline ml-auto h-6 px-2 text-[10px]"
            onClick={() => {
              void copyText(code).then(() => {
                setCopied(true);
                toast.success("代码已复制");
                window.setTimeout(() => setCopied(false), 1500);
              });
            }}
          >
            {copied ? <Check size={11} /> : <Copy size={11} />} 复制
          </button>
        </div>
        <div className="min-h-0 flex-1">
          <CodeEditor value={code} onChange={() => undefined} language={language === "fetch" ? "javascript" : "text"} readOnly />
        </div>
        <div className="mt-2 text-[9.5px] leading-relaxed text-[var(--text-faint)]">
          已解析变量并使用当前环境值。敏感变量会按原样出现，复制分享前请检查。
        </div>
      </div>
    </Modal>
  );
}
