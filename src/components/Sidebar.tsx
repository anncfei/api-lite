import { useEffect, useMemo, useState } from "react";
import {
  Braces,
  ChevronDown,
  ChevronRight,
  Clock3,
  Folder,
  FolderOpen,
  Globe2,
  History,
  Layers,
  Plus,
  Search,
  Settings2,
  Trash2,
  Upload,
  Wifi,
  X,
} from "lucide-react";
import { useAppStore } from "../store";
import type { Collection, KeyValue, RequestDoc } from "../types";
import { formatDuration, methodColor, timeAgo, truncate } from "../lib/utils";
import { validateVariables } from "../lib/variables";
import { Modal } from "./Modal";
import { Select } from "./Select";
import { VariablesEditor } from "./VariablesEditor";

interface CollectionWithRequests extends Collection {
  requests?: RequestDoc[];
}

export function Sidebar() {
  const collections = useAppStore((state) => state.collections);
  const requests = useAppStore((state) => state.requests);
  const environments = useAppStore((state) => state.environments);
  const settings = useAppStore((state) => state.settings);
  const activeTabId = useAppStore((state) => state.activeTabId);
  const tabs = useAppStore((state) => state.tabs);
  const sidebarTab = useAppStore((state) => state.sidebarTab);
  const search = useAppStore((state) => state.search);
  const history = useAppStore((state) => state.history);
  const setSidebarTab = useAppStore((state) => state.setSidebarTab);
  const setSearch = useAppStore((state) => state.setSearch);
  const openRequest = useAppStore((state) => state.openRequest);
  const openHistory = useAppStore((state) => state.openHistory);
  const newRequest = useAppStore((state) => state.newRequest);
  const deleteCollection = useAppStore((state) => state.deleteCollection);
  const saveCollection = useAppStore((state) => state.saveCollection);
  const deleteRequest = useAppStore((state) => state.deleteRequest);
  const setActiveEnv = useAppStore((state) => state.setActiveEnv);
  const setEnvOpen = useAppStore((state) => state.setEnvOpen);
  const setSettingsOpen = useAppStore((state) => state.setSettingsOpen);
  const setImportOpen = useAppStore((state) => state.setImportOpen);
  const setWsOpen = useAppStore((state) => state.setWsOpen);
  const clearHistory = useAppStore((state) => state.clearHistory);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [collectionModal, setCollectionModal] = useState(false);
  const [collectionName, setCollectionName] = useState("");
  const [collectionDescription, setCollectionDescription] = useState("");
  const [collectionVariables, setCollectionVariables] = useState<KeyValue[]>([]);
  const [variablesTarget, setVariablesTarget] = useState<Collection | null>(null);
  const [variablesDraft, setVariablesDraft] = useState<KeyValue[]>([]);
  const [historySearch, setHistorySearch] = useState("");

  useEffect(() => {
    setExpanded((current) => {
      const next = new Set(current);
      for (const collection of collections) next.add(collection.id);
      return next;
    });
  }, [collections]);

  const activeRequest = useMemo(() => {
    const tab = tabs.find((item) => item.id === activeTabId);
    return tab?.request;
  }, [activeTabId, tabs]);

  const query = search.trim().toLowerCase();
  const filteredCollections = useMemo<CollectionWithRequests[]>(() => {
    return collections
      .map((collection) => ({
        ...collection,
        requests: requests.filter(
          (request) =>
            request.collectionId === collection.id &&
            (!query || request.name.toLowerCase().includes(query) || request.url.toLowerCase().includes(query)),
        ),
      }))
      .filter((collection) => !query || collection.name.toLowerCase().includes(query) || (collection.requests?.length ?? 0) > 0);
  }, [collections, requests, query]);

  const toggle = (id: string) => {
    setExpanded((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const submitCollection = async () => {
    const name = collectionName.trim();
    if (!name) return;
    const variableError = validateVariables(collectionVariables);
    if (variableError) {
      window.alert(variableError);
      return;
    }
    await saveCollection({
      id: "",
      name,
      description: collectionDescription.trim(),
      variables: collectionVariables,
      folders: [],
    });
    setCollectionName("");
    setCollectionDescription("");
    setCollectionVariables([]);
    setCollectionModal(false);
  };

  const openCollectionVariables = (collection: Collection) => {
    setVariablesTarget(collection);
    setVariablesDraft(structuredClone(collection.variables ?? []));
  };

  const submitCollectionVariables = async () => {
    if (!variablesTarget) return;
    const variableError = validateVariables(variablesDraft);
    if (variableError) {
      window.alert(variableError);
      return;
    }
    const saved = await saveCollection({ ...variablesTarget, variables: variablesDraft });
    if (!saved) return;
    setVariablesTarget(null);
  };

  const filteredHistory = useMemo(() => {
    const value = historySearch.trim().toLowerCase();
    if (!value) return history;
    return history.filter((entry) => entry.name.toLowerCase().includes(value) || entry.url.toLowerCase().includes(value));
  }, [history, historySearch]);

  return (
    <aside className="flex h-full w-full flex-col overflow-hidden bg-[var(--panel)]">
      <div className="flex items-center gap-2.5 px-4 pb-2 pt-3.5">
        <div className="flex h-8 w-8 items-center justify-center rounded-[10px] bg-gradient-to-br from-emerald-300 to-emerald-600 font-black text-emerald-950 shadow-[0_6px_20px_rgba(52,211,153,0.25)]">
          A
        </div>
        <div className="min-w-0 leading-tight">
          <div className="truncate text-ui-md font-semibold tracking-wide">ApiLite</div>
          <div className="truncate text-ui-xs text-[var(--text-faint)]">本地 API 工作台</div>
        </div>
      </div>

      <div className="mx-3 mt-2 flex rounded-lg bg-[var(--panel-2)] p-0.5">
        <button
          className={`flex h-7 flex-1 items-center justify-center gap-1.5 rounded-md text-ui-sm transition ${sidebarTab === "collections" ? "bg-[var(--panel)] text-[var(--text)] shadow-sm" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`}
          onClick={() => setSidebarTab("collections")}
        >
          <Layers size={12} /> 集合
        </button>
        <button
          className={`flex h-7 flex-1 items-center justify-center gap-1.5 rounded-md text-ui-sm transition ${sidebarTab === "history" ? "bg-[var(--panel)] text-[var(--text)] shadow-sm" : "text-[var(--text-faint)] hover:text-[var(--text-soft)]"}`}
          onClick={() => setSidebarTab("history")}
        >
          <History size={12} /> 历史
        </button>
      </div>

      <div className="px-3 pb-1 pt-2">
        <div className="relative">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--text-faint)]" size={13} />
          <input
            value={sidebarTab === "history" ? historySearch : search}
            onChange={(event) => {
              if (sidebarTab === "history") setHistorySearch(event.target.value);
              else setSearch(event.target.value);
            }}
            placeholder={sidebarTab === "history" ? "搜索历史…" : "搜索集合或请求…"}
            className="input h-7 pl-7 pr-7 text-ui-sm"
          />
          {(sidebarTab === "history" ? historySearch : search) ? (
            <button
              className="absolute right-1.5 top-1/2 -translate-y-1/2 text-[var(--text-faint)] hover:text-[var(--text)]"
              onClick={() => (sidebarTab === "history" ? setHistorySearch("") : setSearch(""))}
            >
              <X size={12} />
            </button>
          ) : null}
        </div>
      </div>

      {sidebarTab === "collections" ? (
        <>
          <div className="flex items-center gap-1 px-3 py-1.5">
            <button className="btn h-7 flex-1 justify-start px-2 text-ui-sm" onClick={() => setCollectionModal(true)}>
              <Plus size={13} /> 新建集合
            </button>
            <button className="icon-btn h-7 w-7" onClick={() => setImportOpen(true)} title="导入 cURL / HAR / Postman">
              <Upload size={14} />
            </button>
            <button className="icon-btn h-7 w-7" onClick={() => setWsOpen(true)} title="WebSocket 调试">
              <Wifi size={14} />
            </button>
          </div>
          <div className="min-h-0 flex-1 overflow-auto scroll-thin px-2 pb-2">
            {filteredCollections.length === 0 ? (
              <div className="px-3 py-8 text-center text-ui-sm leading-relaxed text-[var(--text-faint)]">
                还没有集合
                <br />
                新建集合，或从 cURL / HAR / Postman 导入
              </div>
            ) : (
              filteredCollections.map((collection) => (
                <CollectionTree
                  key={collection.id}
                  collection={collection}
                  requests={(collection.requests ?? []).filter((request) => !query || request.name.toLowerCase().includes(query) || request.url.toLowerCase().includes(query))}
                  expanded={expanded.has(collection.id)}
                  activeRequestId={activeRequest?.id ?? ""}
                  onToggle={() => toggle(collection.id)}
                  onOpen={(id) => openRequest(id)}
                  onNew={() => newRequest(collection.id)}
                  onDelete={() => {
                    if (window.confirm(`删除集合「${collection.name}」及其中的所有请求？`)) void deleteCollection(collection.id);
                  }}
                  onVariables={() => openCollectionVariables(collection)}
                  onDeleteRequest={(id) => {
                    if (!id) return;
                    if (window.confirm("删除这个请求？")) void deleteRequest(id);
                  }}
                />
              ))
            )}
          </div>
        </>
      ) : (
        <>
          <div className="flex items-center justify-between px-3 py-1.5">
            <span className="text-ui-xs text-[var(--text-faint)]">{history.length} 条最近请求</span>
            {history.length > 0 ? (
              <button className="text-ui-xs text-[var(--text-faint)] hover:text-[var(--danger)]" onClick={() => window.confirm("清空全部历史？") && void clearHistory()}>
                清空
              </button>
            ) : null}
          </div>
          <div className="min-h-0 flex-1 overflow-auto scroll-thin px-2 pb-2">
            {filteredHistory.length === 0 ? (
              <div className="px-3 py-8 text-center text-ui-sm text-[var(--text-faint)]">暂无历史请求</div>
            ) : (
              filteredHistory.map((entry) => (
                <button
                  key={entry.id}
                  className="group mb-0.5 flex w-full flex-col gap-1 rounded-lg px-2 py-1.5 text-left hover:bg-[var(--panel-2)]"
                  onClick={() => openHistory(entry)}
                >
                  <div className="flex w-full items-center gap-1.5">
                    <span className={`method-badge shrink-0 ${methodColor(entry.method)}`}>{entry.method}</span>
                    <span className="min-w-0 flex-1 truncate text-ui-sm text-[var(--text)]">{entry.name || entry.url}</span>
                    <span className={`shrink-0 font-mono text-ui-xs ${entry.status >= 400 ? "text-rose-400" : entry.status >= 300 ? "text-amber-400" : "text-emerald-400"}`}>{entry.status || "ERR"}</span>
                  </div>
                  <div className="flex w-full items-center gap-2 pl-0.5 text-ui-xs text-[var(--text-faint)]">
                    <span className="min-w-0 flex-1 truncate">{truncate(entry.url, 46)}</span>
                    <span>{formatDuration(entry.durationMs)}</span>
                    <span>{timeAgo(entry.createdAt)}</span>
                  </div>
                </button>
              ))
            )}
          </div>
        </>
      )}

      <div className="border-t border-[var(--border)] p-2.5">
        <div className="mb-1.5 flex items-center gap-1.5">
          <Globe2 size={13} className="shrink-0 text-[var(--accent)]" />
          <Select
            className="min-w-0 flex-1"
            value={settings.activeEnvId ? String(settings.activeEnvId) : "__none__"}
            onChange={(value) => void setActiveEnv(value === "__none__" ? "" : value)}
            options={[
              { value: "__none__", label: "无环境" },
              ...environments.map((environment) => ({ value: environment.id, label: environment.name })),
            ]}
            ariaLabel="当前环境"
          />
          <button className="icon-btn h-8 w-8" title="管理环境" onClick={() => setEnvOpen(true)}>
            <Plus size={14} />
          </button>
        </div>
        <div className="flex items-center justify-between px-1">
          <span className="text-ui-xs text-[var(--text-faint)]">
            {environments.length} 个环境 · {requests.length} 个请求
          </span>
          <button className="icon-btn h-7 w-7" title="设置" onClick={() => setSettingsOpen(true)}>
            <Settings2 size={14} />
          </button>
        </div>
      </div>

      {collectionModal ? (
        <Modal
          title="新建集合"
          subtitle="集合用于组织同一项目的请求与环境变量"
          onClose={() => setCollectionModal(false)}
          footer={
            <>
              <button className="btn" onClick={() => setCollectionModal(false)}>
                取消
              </button>
              <button className="btn btn-primary" disabled={!collectionName.trim()} onClick={() => void submitCollection()}>
                创建
              </button>
            </>
          }
        >
          <div className="space-y-3">
            <label className="block">
              <span className="mb-1 block text-ui-sm text-[var(--text-soft)]">名称</span>
              <input autoFocus className="input" value={collectionName} onChange={(event) => setCollectionName(event.target.value)} placeholder="例如：用户服务" onKeyDown={(event) => event.key === "Enter" && void submitCollection()} />
            </label>
            <label className="block">
              <span className="mb-1 block text-ui-sm text-[var(--text-soft)]">描述（可选）</span>
              <input className="input" value={collectionDescription} onChange={(event) => setCollectionDescription(event.target.value)} placeholder="这个集合是做什么的" />
            </label>
            <div>
              <div className="mb-1 text-ui-sm text-[var(--text-soft)]">变量（可选）</div>
              <VariablesEditor variables={collectionVariables} onChange={setCollectionVariables} emptyHint="集合变量只在所属集合的请求中生效。" />
            </div>
          </div>
        </Modal>
      ) : null}
      {variablesTarget ? (
        <Modal
          title={`集合变量 · ${variablesTarget.name}`}
          subtitle="变量仅在该集合内的请求中生效；加密变量会进入历史脱敏范围"
          onClose={() => setVariablesTarget(null)}
          width="max-w-2xl"
          footer={
            <>
              <button className="btn" onClick={() => setVariablesTarget(null)}>
                取消
              </button>
              <button
                className="btn btn-primary"
                disabled={Boolean(validateVariables(variablesDraft))}
                onClick={() => void submitCollectionVariables()}
              >
                保存
              </button>
            </>
          }
        >
          <VariablesEditor variables={variablesDraft} onChange={setVariablesDraft} />
        </Modal>
      ) : null}
    </aside>
  );
}

function CollectionTree({
  collection,
  requests,
  expanded,
  activeRequestId,
  onToggle,
  onOpen,
  onNew,
  onDelete,
  onVariables,
  onDeleteRequest,
}: {
  collection: Collection;
  requests: RequestDoc[];
  expanded: boolean;
  activeRequestId: string;
  onToggle: () => void;
  onOpen: (id: string) => void;
  onNew: () => void;
  onDelete: () => void;
  onVariables: () => void;
  onDeleteRequest: (id: string) => void;
}) {
  const folders = collection.folders ?? [];
  const grouped = new Map<string, typeof requests>();
  const root: typeof requests = [];
  for (const request of requests) {
    if (request.folderId && folders.some((folder) => folder.id === request.folderId)) {
      const list = grouped.get(request.folderId) ?? [];
      list.push(request);
      grouped.set(request.folderId, list);
    } else {
      root.push(request);
    }
  }
  const renderRequest = (request: (typeof requests)[number]) => {
    const isActive = request.id === activeRequestId;
    return (
      <div
        key={request.id || request.name}
        className={`group flex h-7 cursor-pointer items-center gap-1.5 rounded-md px-1.5 ${isActive ? "bg-[color-mix(in_srgb,var(--accent)_10%,var(--panel-3))]" : "hover:bg-[var(--panel-3)]"}`}
        onClick={() => request.id && onOpen(request.id)}
      >
        <span className={`method-badge h-[19px] min-w-[40px] text-ui-2xs ${methodColor(request.method)}`}>{request.method}</span>
        <span className={`min-w-0 flex-1 truncate text-ui-sm ${isActive ? "text-[var(--text)]" : "text-[var(--text-soft)]"}`}>{request.name}</span>
        <button
          className="icon-btn h-5 w-5 opacity-0 group-hover:opacity-100"
          onClick={(event) => {
            event.stopPropagation();
            onDeleteRequest(request.id);
          }}
          title="删除请求"
        >
          <Trash2 size={11} />
        </button>
      </div>
    );
  };
  return (
    <div className="mb-0.5">
      <div className="group flex h-7 items-center gap-1 rounded-md px-1 hover:bg-[var(--panel-2)]">
        <button className="flex h-6 w-5 items-center justify-center text-[var(--text-faint)]" onClick={onToggle}>
          {expanded ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
        </button>
        {expanded ? <FolderOpen size={13} className="text-[var(--accent)]" /> : <Folder size={13} className="text-[var(--text-faint)]" />}
        <button className="min-w-0 flex-1 truncate text-left text-ui-sm font-medium text-[var(--text-soft)]" onClick={onToggle}>
          {collection.name}
        </button>
        <button className="icon-btn h-5 w-5 opacity-0 group-hover:opacity-100" onClick={onNew} title="新建请求">
          <Plus size={12} />
        </button>
        <button
          className="icon-btn h-5 w-5 opacity-0 group-hover:opacity-100"
          onClick={(event) => {
            event.stopPropagation();
            onVariables();
          }}
          title="集合变量"
        >
          <Braces size={11} />
        </button>
        <button className="icon-btn h-5 w-5 opacity-0 group-hover:opacity-100" onClick={onDelete} title="删除集合">
          <Trash2 size={11} />
        </button>
      </div>
      {expanded ? (
        <div className="ml-2 border-l border-[var(--border)] pl-1">
          {root.map(renderRequest)}
          {folders.map((folder) => {
            const folderRequests = grouped.get(folder.id) ?? [];
            if (folderRequests.length === 0) return null;
            return (
              <div key={folder.id}>
                <div className="flex h-6 items-center gap-1 px-1.5 text-ui-xs text-[var(--text-faint)]">
                  <Folder size={11} /> {folder.name}
                </div>
                <div className="ml-1.5">{folderRequests.map(renderRequest)}</div>
              </div>
            );
          })}
          {requests.length === 0 ? <div className="px-2 py-1 text-ui-xs text-[var(--text-faint)]">空集合</div> : null}
        </div>
      ) : null}
    </div>
  );
}
