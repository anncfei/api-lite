import { useEffect, useMemo, useState } from "react";
import { Play, Square } from "lucide-react";
import { backend, errorMessage, pickSavePath } from "../lib/ipc";
import { buildRunnerWorkspace } from "../lib/runnerWorkspace";
import { formatBytes, formatDuration } from "../lib/utils";
import { useAppStore } from "../store";
import type {
  RunnerCapturePolicy,
  RunnerCaseResult,
  RunnerCaseStatus,
  RunnerFailure,
  RunnerFailurePolicy,
  RunnerPhase,
  RunnerProgressEvent,
  RunnerProgressSnapshot,
  RunnerRecentSummary,
  RunnerReportOptions,
  RunnerResult,
  RunnerRunPlan,
  RunnerRunStatus,
} from "../types";
import { Modal } from "./Modal";

const RUN_STATUS_LABEL: Record<RunnerRunStatus, string> = {
  passed: "通过",
  failed: "失败",
  cancelled: "已取消",
  error: "错误",
};

const CASE_STATUS_LABEL: Record<RunnerCaseStatus, string> = {
  passed: "通过",
  failed: "失败",
  error: "错误",
  skipped: "跳过",
  cancelled: "已取消",
};

const RUN_STATUS_CLASS: Record<RunnerRunStatus, string> = {
  passed: "text-emerald-400",
  failed: "text-[var(--danger)]",
  cancelled: "text-[var(--text-soft)]",
  error: "text-[var(--danger)]",
};

const CASE_STATUS_CLASS: Record<RunnerCaseStatus, string> = {
  passed: "text-emerald-400",
  failed: "text-[var(--danger)]",
  error: "text-[var(--danger)]",
  skipped: "text-[var(--text-faint)]",
  cancelled: "text-[var(--text-soft)]",
};

type UiPhase = "idle" | RunnerPhase;

function parseIntegerInput(value: string): number | null {
  if (value.trim() === "" || !/^-?\d+$/.test(value.trim())) return null;
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) ? parsed : null;
}

function eventSummary(event: RunnerProgressEvent, requestNames: Record<string, string>): string {
  switch (event.type) {
    case "runStarted":
      return `开始运行，计划 ${event.plannedCases} 个用例`;
    case "caseStarted":
      return `开始用例：${requestNames[event.requestId] ?? event.requestId} · 迭代 ${event.iteration} · 第 ${event.occurrence} 次`;
    case "retryScheduled":
      return `安排重试：${requestNames[event.requestId] ?? event.requestId} · 第 ${event.failedAttempt} 次失败，下一次第 ${event.nextAttempt} 次`;
    case "caseFinished":
      return `用例 ${CASE_STATUS_LABEL[event.status]}：${requestNames[event.requestId] ?? event.requestId} · 尝试 ${event.attempts} 次${event.reason ? ` · ${event.reason}` : ""}`;
    case "runFinished":
      return `运行结束：${RUN_STATUS_LABEL[event.status]} · 退出码 ${event.exitCode}`;
  }
}

function phaseLabel(phase: UiPhase): string {
  if (phase === "running") return "运行中";
  if (phase === "cancelling") return "正在取消";
  if (phase === "completed") return "已结束";
  return "未开始";
}

function CaseRow({ item, requestName }: { item: RunnerCaseResult; requestName: string }) {
  const failedAssertions = item.assertions.filter((assertion) => assertion.status !== "passed").slice(0, 3);
  return (
    <div className="rounded-md border border-[var(--border)] bg-[var(--panel-2)] px-2.5 py-2 text-ui-xs">
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span className={`font-medium ${CASE_STATUS_CLASS[item.status]}`}>{CASE_STATUS_LABEL[item.status]}</span>
        <span className="text-[var(--text)]">{requestName}</span>
        <span className="text-[var(--text-faint)]">迭代 {item.iteration} · 第 {item.occurrence} 次 · 尝试 {item.attempts} 次 · {formatDuration(item.durationMs)}</span>
        {item.response ? (
          <span className="text-[var(--text-faint)]">HTTP {item.response.status} · {formatBytes(item.response.bytes)}</span>
        ) : null}
      </div>
      <div className="mt-1 break-all font-mono text-ui-2xs text-[var(--text-faint)]">{item.caseId}</div>
      {item.reason ? <div className="mt-1 text-[var(--text-soft)]">原因：{item.reason}</div> : null}
      {item.error ? (
        <div className="mt-1 break-words text-[var(--danger)]">
          {item.error.code} · {item.error.phase}{item.error.message ? ` · ${item.error.message}` : ""}
        </div>
      ) : null}
      {failedAssertions.map((assertion) => (
        <div key={assertion.id} className="mt-1 break-words text-[var(--danger)]">
          断言 {assertion.name || assertion.id}：{assertion.error ?? assertion.status}
        </div>
      ))}
    </div>
  );
}

function ReportTargetRow({
  label,
  path,
  disabled,
  onPick,
  onClear,
}: {
  label: string;
  path: string | null;
  disabled: boolean;
  onPick: () => void;
  onClear: () => void;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1.5 rounded border border-[var(--border)] bg-[var(--panel)]/60 p-2">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-ui-xs font-medium text-[var(--text-soft)]">{label}</span>
        <span className="min-w-0 max-w-full flex-1 truncate font-mono text-ui-2xs text-[var(--text-faint)]" title={path ?? undefined}>
          {path ?? "未选择（不写盘）"}
        </span>
      </div>
      <div className="flex gap-1.5">
        <button type="button" className="btn h-7 px-2 text-ui-2xs" onClick={onPick} disabled={disabled}>
          {path ? "更换路径" : "选择路径"}
        </button>
        {path ? (
          <button type="button" className="btn h-7 px-2 text-ui-2xs" onClick={onClear} disabled={disabled}>
            清除
          </button>
        ) : null}
      </div>
    </div>
  );
}

export function RunnerDialog() {
  const collections = useAppStore((state) => state.collections);
  const requests = useAppStore((state) => state.requests);
  const environments = useAppStore((state) => state.environments);
  const settings = useAppStore((state) => state.settings);
  const setRunnerOpen = useAppStore((state) => state.setRunnerOpen);

  const [collectionId, setCollectionId] = useState(() => {
    const withRequests = collections.find((collection) => requests.some((request) => request.collectionId === collection.id));
    return (withRequests ?? collections[0])?.id ?? "";
  });
  const [environmentId, setEnvironmentId] = useState(() => {
    const activeEnvId = String(settings.activeEnvId ?? "");
    return environments.some((environment) => environment.id === activeEnvId) ? activeEnvId : "";
  });
  const [selection, setSelection] = useState<string[] | null>(null);
  const [iterations, setIterations] = useState("1");
  const [maxAttempts, setMaxAttempts] = useState("1");
  const [delayMs, setDelayMs] = useState("0");
  const [timeoutSeconds, setTimeoutSeconds] = useState("60");
  const [failurePolicy, setFailurePolicy] = useState<RunnerFailurePolicy>("continue");
  const [capture, setCapture] = useState<RunnerCapturePolicy>("failures");
  const [starting, setStarting] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [phase, setPhase] = useState<UiPhase>("idle");
  const [runId, setRunId] = useState<string | null>(null);
  const [progress, setProgress] = useState<RunnerProgressSnapshot | null>(null);
  const [result, setResult] = useState<RunnerResult | null>(null);
  const [failure, setFailure] = useState<RunnerFailure | null>(null);
  const [startError, setStartError] = useState<string | null>(null);
  const [pollError, setPollError] = useState<string | null>(null);
  const [reportJsonPath, setReportJsonPath] = useState<string | null>(null);
  const [reportJunitPath, setReportJunitPath] = useState<string | null>(null);
  const [reportHtmlPath, setReportHtmlPath] = useState<string | null>(null);
  const [reportPathsUsed, setReportPathsUsed] = useState<RunnerReportOptions>({
    jsonPath: null,
    junitPath: null,
    htmlPath: null,
  });
  const [history, setHistory] = useState<RunnerRecentSummary[]>([]);
  const [historyError, setHistoryError] = useState<string | null>(null);

  const availableRequests = useMemo(
    () => requests.filter((request) => request.collectionId === collectionId),
    [requests, collectionId],
  );
  const selectedIds = useMemo(
    () => (selection === null ? availableRequests.map((request) => request.id) : availableRequests.filter((request) => selection.includes(request.id)).map((request) => request.id)),
    [selection, availableRequests],
  );
  const requestNames = useMemo(
    () => Object.fromEntries(requests.map((request) => [request.id, request.name || "未命名请求"])),
    [requests],
  );

  useEffect(() => {
    if (environments.some((environment) => environment.id === environmentId)) return;
    if (environmentId) setEnvironmentId("");
  }, [environments, environmentId]);

  useEffect(() => {
    if (collections.length === 0) {
      if (collectionId) setCollectionId("");
      return;
    }
    if (collections.some((collection) => collection.id === collectionId)) return;
    const withRequests = collections.find((collection) => requests.some((request) => request.collectionId === collection.id));
    setCollectionId((withRequests ?? collections[0]).id);
    setSelection(null);
  }, [collections, requests, collectionId]);

  useEffect(() => {
    if (!runId || (phase !== "running" && phase !== "cancelling")) return;
    let stopped = false;
    let timer: number | undefined;
    const schedule = (delay: number) => {
      if (!stopped) timer = window.setTimeout(() => void poll(), delay);
    };
    const poll = async () => {
      try {
        const snapshot = await backend.runnerPoll(runId);
        if (stopped) return;
        if (snapshot.runId !== runId) {
          setPollError("后台返回了其他运行的状态，已停止刷新；请关闭后重新开始。");
          setPhase("completed");
          return;
        }
        setProgress(snapshot.progress);
        setResult(snapshot.result);
        setFailure(snapshot.failure);
        setPollError(null);
        setPhase(snapshot.phase);
        if (snapshot.phase !== "completed") schedule(100);
      } catch (error) {
        if (stopped) return;
        setPollError(`读取运行状态失败：${errorMessage(error)}`);
        schedule(1000);
      }
    };
    void poll();
    return () => {
      stopped = true;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [runId, phase]);

  useEffect(() => {
    let current = true;
    void backend
      .runnerHistory()
      .then((entries) => {
        if (!current) return;
        setHistory(entries);
        setHistoryError(null);
      })
      .catch((error: unknown) => {
        if (!current) return;
        setHistoryError(`读取最近运行失败：${errorMessage(error)}`);
      });
    return () => {
      current = false;
    };
  }, [phase, runId]);

  const iterationsValue = parseIntegerInput(iterations);
  const maxAttemptsValue = parseIntegerInput(maxAttempts);
  const delayMsValue = parseIntegerInput(delayMs);
  const timeoutSecondsValue = parseIntegerInput(timeoutSeconds);
  const planValidationError = !collectionId || !collections.some((collection) => collection.id === collectionId)
    ? "请选择集合。"
    : availableRequests.length === 0
      ? "该集合没有关联请求；请先在集合中创建并保存请求。"
      : selectedIds.length === 0
        ? "请至少选择一个请求。"
        : iterationsValue === null || iterationsValue < 1 || iterationsValue > 10_000
          ? "迭代次数须为 1–10000 的整数。"
          : selectedIds.length * iterationsValue > 10_000
            ? "请求数 × 迭代次数不能超过 10000 个用例。"
            : maxAttemptsValue === null || maxAttemptsValue < 1 || maxAttemptsValue > 5
              ? "最大尝试次数须为 1–5 的整数。"
              : delayMsValue === null || delayMsValue < 0 || delayMsValue > 60_000
                ? "重试间隔须为 0–60000 毫秒的整数。"
                : timeoutSecondsValue === null || timeoutSecondsValue < 1 || timeoutSecondsValue > 1_800
                  ? "运行超时须为 1–1800 秒的整数。"
                  : null;
  const requestedReportPaths = [reportJsonPath, reportJunitPath, reportHtmlPath]
    .filter((path): path is string => path !== null)
    .map((path) => path.trim());
  const reportValidationError =
    reportJsonPath !== null && reportJsonPath.trim() === ""
      ? "JSON 报告路径不能为空。"
      : reportJunitPath !== null && reportJunitPath.trim() === ""
        ? "JUnit 报告路径不能为空。"
        : reportHtmlPath !== null && reportHtmlPath.trim() === ""
          ? "HTML 报告路径不能为空。"
          : new Set(requestedReportPaths).size !== requestedReportPaths.length
            ? "三种报告不能写入同一个文件。"
            : null;
  const validationError = planValidationError ?? reportValidationError;
  const active = phase === "running" || phase === "cancelling";
  const locked = starting || active || cancelling;
  const cancelPending = cancelling || phase === "cancelling";
  const busy = locked;
  const close = () => setRunnerOpen(false);

  const handleCollectionChange = (nextId: string) => {
    setCollectionId(nextId);
    setSelection(null);
    setStartError(null);
  };

  const toggleRequest = (id: string, checked: boolean) => {
    const current = selectedIds;
    const next = checked ? [...current.filter((item) => item !== id), id] : current.filter((item) => item !== id);
    setSelection(next.length === availableRequests.length ? null : next);
  };

  const pickReportPath = async (format: "json" | "junit" | "html") => {
    setStartError(null);
    try {
      const selected = await pickSavePath({
        defaultPath: format === "json" ? "apilite-run.json" : format === "junit" ? "apilite-run.xml" : "apilite-run.html",
        filters: format === "json"
          ? [{ name: "JSON 报告", extensions: ["json"] }]
          : format === "junit"
            ? [{ name: "JUnit XML 报告", extensions: ["xml"] }]
            : [{ name: "HTML 报告", extensions: ["html"] }],
      });
      if (!selected) return;
      if (format === "json") setReportJsonPath(selected);
      else if (format === "junit") setReportJunitPath(selected);
      else setReportHtmlPath(selected);
    } catch (error) {
      setStartError(`选择报告路径失败：${errorMessage(error)}`);
    }
  };

  const handleStart = async () => {
    if (busy || validationError || iterationsValue === null || maxAttemptsValue === null || delayMsValue === null || timeoutSecondsValue === null) return;
    const plan: RunnerRunPlan = {
      collectionId,
      environmentId: environmentId || null,
      selection: selection === null
        ? { mode: "all", requestIds: [] }
        : { mode: "ids", requestIds: availableRequests.filter((request) => selectedIds.includes(request.id)).map((request) => request.id) },
      iterations: iterationsValue,
      failurePolicy,
      maxAttempts: maxAttemptsValue,
      delayMs: delayMsValue,
      concurrency: 1,
      runTimeoutMs: timeoutSecondsValue * 1000,
      capture,
      previewBytes: 2_048,
      persistScriptWrites: false,
      runtimeVariables: {},
    };
    const workspace = buildRunnerWorkspace({ collections, requests, environments, settings });
    const reports: RunnerReportOptions = {
      jsonPath: reportJsonPath?.trim() || null,
      junitPath: reportJunitPath?.trim() || null,
      htmlPath: reportHtmlPath?.trim() || null,
    };
    setStarting(true);
    setStartError(null);
    setPollError(null);
    try {
      const started = await backend.runnerStart(plan, workspace, reports);
      setRunId(started.runId);
      setReportPathsUsed(reports);
      setProgress(null);
      setResult(null);
      setFailure(null);
      setPhase("running");
    } catch (error) {
      setStartError(errorMessage(error));
    } finally {
      setStarting(false);
    }
  };

  const handleCancel = async () => {
    if (!runId || !active || cancelPending) return;
    setCancelling(true);
    setPollError(null);
    try {
      const response = await backend.runnerCancel(runId);
      if (response.runId !== runId) {
        setPollError("后台返回了其他运行的取消回执，请关闭后重试。");
      } else if (response.accepted) {
        setPhase("cancelling");
      }
    } catch (error) {
      setPollError(`取消运行失败：${errorMessage(error)}`);
    } finally {
      setCancelling(false);
    }
  };

  const visibleEvents = progress?.events.slice(-24) ?? [];
  const failedCases = result?.cases.filter((item) => item.status !== "passed") ?? [];
  const visibleFailedCases = failedCases.slice(0, 20);

  return (
    <Modal
      size="2xl"
      title="Runner 批量运行"
      subtitle="按集合运行请求，查看有界进度与终态结果；可选写 JSON/JUnit/自包含 HTML 报告，最近运行仅保留内存摘要。"
      onClose={locked ? undefined : close}
      dismissible={!locked}
      footer={
        <>
          <div className="mr-auto text-ui-xs text-[var(--text-faint)]">
            {locked ? (cancelPending ? "正在取消，等待后台确认终态…" : starting ? "正在提交运行…" : "运行中，完成或取消后才能关闭窗口。") : "可选 JSON/JUnit/HTML 报告 · 最近运行仅内存摘要 · 并发固定为 1"}
          </div>
          <button className="btn" onClick={close} disabled={locked}>关闭</button>
          {active ? (
            <button className="btn btn-danger" onClick={() => void handleCancel()} disabled={cancelPending}>
              <Square size={12} /> {cancelPending ? "取消中…" : "取消运行"}
            </button>
          ) : null}
          {!busy ? (
            <button className="btn btn-primary" onClick={() => void handleStart()} disabled={Boolean(validationError)}>
              <Play size={12} /> {runId ? "重新运行" : "开始运行"}
            </button>
          ) : null}
        </>
      }
    >
      <div className="flex flex-col gap-3">
        {startError ? (
          <div role="alert" className="break-words rounded-md border border-[var(--danger)]/30 bg-[var(--danger)]/8 px-3 py-2 text-ui-xs text-[var(--danger)]">
            启动失败：{startError}
          </div>
        ) : null}
        {pollError ? (
          <div role="alert" className="break-words rounded-md border border-amber-400/30 bg-amber-400/8 px-3 py-2 text-ui-xs text-amber-300">
            {pollError}
          </div>
        ) : null}

        <section className="rounded-md border border-[var(--border)] bg-[var(--panel-2)]/45 p-3">
          <div className="mb-2 flex items-center justify-between gap-2">
            <h3 className="text-ui-sm font-semibold text-[var(--text)]">运行配置</h3>
            <span className="text-ui-xs text-[var(--text-faint)]">固定 concurrency=1，不持久化脚本写入</span>
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <label className="flex flex-col gap-1 text-ui-xs text-[var(--text-faint)]">
              集合
              <select className="input h-8 text-ui-xs" value={collectionId} onChange={(event) => handleCollectionChange(event.target.value)} disabled={busy} aria-label="选择集合">
                {collections.length === 0 ? <option value="">暂无集合</option> : null}
                {collections.map((collection) => {
                  const count = requests.filter((request) => request.collectionId === collection.id).length;
                  return <option key={collection.id} value={collection.id}>{collection.name || "未命名集合"}（{count} 个请求）</option>;
                })}
              </select>
            </label>
            <label className="flex flex-col gap-1 text-ui-xs text-[var(--text-faint)]">
              环境
              <select className="input h-8 text-ui-xs" value={environmentId} onChange={(event) => setEnvironmentId(event.target.value)} disabled={busy} aria-label="选择环境">
                <option value="">不使用环境</option>
                {environments.map((environment) => <option key={environment.id} value={environment.id}>{environment.name || "未命名环境"}</option>)}
              </select>
            </label>
            <label className="flex flex-col gap-1 text-ui-xs text-[var(--text-faint)]">
              迭代次数
              <input className="input h-8 text-ui-xs" type="number" min={1} max={10_000} step={1} value={iterations} onChange={(event) => setIterations(event.target.value)} disabled={busy} aria-label="迭代次数" />
            </label>
            <label className="flex flex-col gap-1 text-ui-xs text-[var(--text-faint)]">
              最大尝试次数
              <input className="input h-8 text-ui-xs" type="number" min={1} max={5} step={1} value={maxAttempts} onChange={(event) => setMaxAttempts(event.target.value)} disabled={busy} aria-label="最大尝试次数" />
            </label>
            <label className="flex flex-col gap-1 text-ui-xs text-[var(--text-faint)]">
              重试间隔（毫秒）
              <input className="input h-8 text-ui-xs" type="number" min={0} max={60_000} step={100} value={delayMs} onChange={(event) => setDelayMs(event.target.value)} disabled={busy} aria-label="重试间隔（毫秒）" />
            </label>
            <label className="flex flex-col gap-1 text-ui-xs text-[var(--text-faint)]">
              运行超时（秒）
              <input className="input h-8 text-ui-xs" type="number" min={1} max={1_800} step={1} value={timeoutSeconds} onChange={(event) => setTimeoutSeconds(event.target.value)} disabled={busy} aria-label="运行超时（秒）" />
            </label>
            <label className="flex flex-col gap-1 text-ui-xs text-[var(--text-faint)]">
              失败策略
              <select className="input h-8 text-ui-xs" value={failurePolicy} onChange={(event) => setFailurePolicy(event.target.value as RunnerFailurePolicy)} disabled={busy} aria-label="失败策略">
                <option value="continue">继续执行后续用例</option>
                <option value="bail">首个失败后停止</option>
              </select>
            </label>
            <label className="flex flex-col gap-1 text-ui-xs text-[var(--text-faint)]">
              报告捕获
              <select className="input h-8 text-ui-xs" value={capture} onChange={(event) => setCapture(event.target.value as RunnerCapturePolicy)} disabled={busy} aria-label="报告捕获">
                <option value="none">不保留响应预览</option>
                <option value="failures">仅失败用例</option>
                <option value="all">全部用例</option>
              </select>
            </label>
          </div>

          <div className="mt-3 rounded-md border border-[var(--border)] bg-[var(--panel)]/60 p-2.5">
            <div className="mb-1.5 flex items-center justify-between gap-2">
              <span className="text-ui-xs font-medium text-[var(--text-soft)]">请求范围（{selectedIds.length}/{availableRequests.length}）</span>
              {availableRequests.length > 0 ? (
                <label className="flex cursor-pointer items-center gap-1.5 text-ui-xs text-[var(--text-faint)]">
                  <input type="checkbox" className="h-3.5 w-3.5 accent-[var(--accent)]" checked={selection === null} onChange={(event) => setSelection(event.target.checked ? null : [])} disabled={busy} aria-label="全选请求" /> 全选
                </label>
              ) : null}
            </div>
            {availableRequests.length === 0 ? (
              <div className="text-ui-xs text-[var(--text-faint)]">当前集合没有已保存的关联请求。</div>
            ) : (
              <div className="grid max-h-28 grid-cols-1 gap-1 overflow-auto scroll-thin sm:grid-cols-2">
                {availableRequests.map((request) => (
                  <label key={request.id} className="flex min-w-0 cursor-pointer items-center gap-2 rounded px-1.5 py-1 text-ui-xs text-[var(--text-soft)] hover:bg-[var(--panel-3)]">
                    <input
                      type="checkbox"
                      className="h-3.5 w-3.5 shrink-0 accent-[var(--accent)]"
                      checked={selection === null || selection.includes(request.id)}
                      onChange={(event) => toggleRequest(request.id, event.target.checked)}
                      disabled={busy}
                      aria-label={`选择请求 ${request.name || "未命名请求"}`}
                    />
                    <span className="w-12 shrink-0 font-mono text-ui-2xs text-[var(--text-faint)]">{request.method || "GET"}</span>
                    <span className="truncate">{request.name || "未命名请求"}</span>
                  </label>
                ))}
              </div>
            )}
          </div>
          <div className="mt-3 rounded-md border border-[var(--border)] bg-[var(--panel)]/60 p-2.5">
            <div className="mb-1.5 flex flex-wrap items-center justify-between gap-2">
              <span className="text-ui-xs font-medium text-[var(--text-soft)]">报告文件（可选）</span>
              <span className="text-ui-2xs text-[var(--text-faint)]">全部暂存成功后替换；失败不改动旧报告</span>
            </div>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
              <ReportTargetRow
                label="JSON 报告"
                path={reportJsonPath}
                disabled={busy}
                onPick={() => void pickReportPath("json")}
                onClear={() => setReportJsonPath(null)}
              />
              <ReportTargetRow
                label="JUnit 报告"
                path={reportJunitPath}
                disabled={busy}
                onPick={() => void pickReportPath("junit")}
                onClear={() => setReportJunitPath(null)}
              />
              <ReportTargetRow
                label="HTML 报告"
                path={reportHtmlPath}
                disabled={busy}
                onPick={() => void pickReportPath("html")}
                onClear={() => setReportHtmlPath(null)}
              />
            </div>
          </div>
          {validationError && !locked ? <div className="mt-2 text-ui-xs text-amber-300">{validationError}</div> : null}
        </section>

        {runId ? (
          <section className="rounded-md border border-[var(--border)] p-3">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-ui-sm font-semibold text-[var(--text)]">执行状态</h3>
              <span className={`rounded bg-[var(--panel-3)] px-1.5 py-0.5 text-ui-2xs ${phase === "completed" ? "text-[var(--text-soft)]" : "text-amber-300"}`}>{phaseLabel(phase)}</span>
              <span className="font-mono text-ui-2xs text-[var(--text-faint)]">{runId}</span>
              {progress ? (
                <span className="ml-auto text-ui-2xs text-[var(--text-faint)]">
                  已保留 {progress.events.length}/{progress.capacity} 条事件 · 下一序号 {progress.nextSequence}{progress.dropped > 0 ? ` · 已丢弃 ${progress.dropped} 条最早事件` : ""}
                </span>
              ) : null}
            </div>
            {active && !progress ? <div className="mt-2 text-ui-xs text-[var(--text-faint)]">正在等待第一份进度快照…</div> : null}
            {visibleEvents.length > 0 ? (
              <div className="mt-2 max-h-36 overflow-auto scroll-thin rounded border border-[var(--border)] bg-[var(--panel-2)]/60 px-2 py-1.5 font-mono text-ui-2xs text-[var(--text-soft)]">
                {visibleEvents.map((event) => (
                  <div key={event.sequence} className="flex gap-2 py-0.5">
                    <span className="w-6 shrink-0 text-right text-[var(--text-faint)]">{event.sequence}</span>
                    <span className="break-words">{eventSummary(event, requestNames)}</span>
                  </div>
                ))}
              </div>
            ) : null}
          </section>
        ) : null}

        {failure ? (
          <section role="alert" className="rounded-md border border-[var(--danger)]/35 bg-[var(--danger)]/8 p-3">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-ui-sm font-semibold text-[var(--danger)]">运行失败</h3>
              <span className="font-mono text-ui-xs text-[var(--danger)]">{failure.code} · exit {failure.exitCode}</span>
            </div>
            <p className="mt-1 break-words text-ui-xs text-[var(--text-soft)]">{failure.message}</p>
          </section>
        ) : null}

        {result ? (
          <section className="rounded-md border border-[var(--border)] p-3">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-ui-sm font-semibold text-[var(--text)]">终态结果</h3>
              <span className={`rounded bg-[var(--panel-3)] px-1.5 py-0.5 text-ui-2xs font-medium ${RUN_STATUS_CLASS[result.status]}`}>{RUN_STATUS_LABEL[result.status]}</span>
              <span className="text-ui-2xs text-[var(--text-faint)]">退出码 {result.exitCode} · 用时 {formatDuration(result.durationMs)}</span>
            </div>
            {result.reportCommitted ? (
              <div className="mt-2 break-all rounded border border-emerald-400/25 bg-emerald-400/6 px-2.5 py-1.5 text-ui-xs text-emerald-400">
                {reportPathsUsed.jsonPath || reportPathsUsed.junitPath || reportPathsUsed.htmlPath
                  ? `报告已提交：${[reportPathsUsed.jsonPath && `JSON ${reportPathsUsed.jsonPath}`, reportPathsUsed.junitPath && `JUnit ${reportPathsUsed.junitPath}`, reportPathsUsed.htmlPath && `HTML ${reportPathsUsed.htmlPath}`].filter(Boolean).join(" · ")}`
                  : "本次未请求报告文件；结果已通过无写盘提交边界。"}
              </div>
            ) : (
              <div role="alert" className="mt-2 break-all rounded border border-[var(--danger)]/35 bg-[var(--danger)]/8 px-2.5 py-1.5 text-ui-xs text-[var(--danger)]">
                报告写入失败，本次运行按错误终态处理（退出码 {result.exitCode}），未生成可用报告；已有报告未被替换。
                {result.termination.message ? ` ${result.termination.message}` : ""}
              </div>
            )}
            <div className="mt-2 grid grid-cols-3 gap-1.5 sm:grid-cols-5">
              {[
                ["总计", result.summary.total],
                ["通过", result.summary.passed],
                ["失败", result.summary.failed],
                ["错误", result.summary.error],
                ["跳过", result.summary.skipped],
                ["取消", result.summary.cancelled],
                ["尝试", result.summary.attempts],
                ["重试", result.summary.retries],
                ["断言通过", `${result.summary.assertions.passed}/${result.summary.assertions.total}`],
                ["断言失败", result.summary.assertions.failed],
              ].map(([label, value]) => (
                <div key={String(label)} className="rounded border border-[var(--border)] bg-[var(--panel-2)]/65 px-2 py-1.5">
                  <div className="text-ui-2xs text-[var(--text-faint)]">{label}</div>
                  <div className="mt-0.5 font-mono text-ui-sm text-[var(--text)]">{value}</div>
                </div>
              ))}
            </div>
            <div className="mt-2 break-words text-ui-xs text-[var(--text-soft)]">
              终止原因：<span className="font-mono">{result.termination.reason}</span>
              {result.termination.message ? ` · ${result.termination.message}` : ""}
            </div>
            {result.warnings.length > 0 ? (
              <div className="mt-2 rounded border border-amber-400/25 bg-amber-400/6 px-2.5 py-1.5 text-ui-xs text-amber-300">
                {result.warnings.map((warning, index) => (
                  <div key={`${warning.code}-${index}`} className="break-words">{warning.code} · {warning.message}</div>
                ))}
              </div>
            ) : null}
            <div className="mt-3">
              <div className="mb-1.5 text-ui-xs font-medium text-[var(--text-soft)]">
                {failedCases.length > 0 ? `未通过/未完成用例（${failedCases.length}）` : "全部用例通过"}
              </div>
              {failedCases.length > 0 ? (
                <div className="flex max-h-52 flex-col gap-1.5 overflow-auto scroll-thin pr-1">
                  {visibleFailedCases.map((item) => (
                    <CaseRow key={item.caseId} item={item} requestName={requestNames[item.requestId] ?? item.requestId} />
                  ))}
                  {failedCases.length > visibleFailedCases.length ? (
                    <div className="text-ui-2xs text-[var(--text-faint)]">仅显示前 {visibleFailedCases.length} 个，共 {failedCases.length} 个未通过/未完成用例。</div>
                  ) : null}
                </div>
              ) : null}
            </div>
          </section>
        ) : null}
        {phase === "completed" && !result && !failure ? (
          <div className="rounded-md border border-amber-400/30 bg-amber-400/8 px-3 py-2 text-ui-xs text-amber-300">
            运行已结束，但后台没有返回终态结果；请关闭后重新运行。
          </div>
        ) : null}
        <section className="rounded-md border border-[var(--border)] p-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h3 className="text-ui-sm font-semibold text-[var(--text)]">最近运行</h3>
            <span className="text-ui-2xs text-[var(--text-faint)]">当前进程内存摘要 · 最多 50 条 · 不含响应预览或错误正文</span>
          </div>
          {historyError ? (
            <div role="alert" className="mt-2 break-words rounded border border-amber-400/30 bg-amber-400/8 px-2.5 py-1.5 text-ui-xs text-amber-300">
              {historyError}
            </div>
          ) : null}
          {history.length === 0 ? (
            <div className="mt-2 text-ui-xs text-[var(--text-faint)]">当前进程还没有已提交的运行记录；重启后清空。</div>
          ) : (
            <div className="mt-2 flex max-h-36 flex-col gap-1 overflow-auto scroll-thin pr-1">
              {history.map((item) => (
                <div key={item.runId} className="flex flex-wrap items-center gap-x-2 gap-y-0.5 rounded border border-[var(--border)] bg-[var(--panel-2)]/55 px-2 py-1 text-ui-2xs">
                  <span className="font-mono text-[var(--text-faint)]">{item.runId}</span>
                  <span className={`font-medium ${RUN_STATUS_CLASS[item.status]}`}>{RUN_STATUS_LABEL[item.status]}</span>
                  <span className="text-[var(--text-soft)]">退出码 {item.exitCode}</span>
                  <span className="text-[var(--text-soft)]">通过 {item.summary.passed}/{item.summary.total}</span>
                  <span className="ml-auto font-mono text-[var(--text-faint)]">{item.finishedAt}</span>
                </div>
              ))}
            </div>
          )}
        </section>
      </div>
    </Modal>
  );
}
