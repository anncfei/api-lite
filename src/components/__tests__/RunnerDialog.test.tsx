// @vitest-environment jsdom

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { defaultRequest } from "../../lib/request";
import { useAppStore } from "../../store";
import type {
  Collection,
  Environment,
  RequestDoc,
  RunnerProgressSnapshot,
  RunnerResult,
  RunnerRecentSummary,
  RunnerRunPlan,
  RunnerSnapshot,
} from "../../types";

const backendMocks = vi.hoisted(() => ({
  runnerStart: vi.fn(),
  runnerPoll: vi.fn(),
  runnerCancel: vi.fn(),
  runnerHistory: vi.fn(),
  pickSavePath: vi.fn(),
}));

vi.mock("../../lib/ipc", () => ({
  backend: backendMocks,
  errorMessage: (error: unknown) => (error instanceof Error ? error.message : String(error)),
  pickSavePath: (...args: unknown[]) => backendMocks.pickSavePath(...args),
}));

import { RunnerDialog } from "../RunnerDialog";

const actEnvironment = globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean };
actEnvironment.IS_REACT_ACT_ENVIRONMENT = true;

const collections: Collection[] = [
  {
    id: "col-1",
    name: "订单",
    variables: [{ id: "v1", key: "baseUrl", value: "https://api.example.test", enabled: true }],
  },
  { id: "col-2", name: "空集合", variables: [] },
];

const requests: RequestDoc[] = [
  { ...defaultRequest("col-1"), id: "req-1", name: "健康检查", url: "{{baseUrl}}/health" },
  { ...defaultRequest("col-1"), id: "req-2", name: "坏用例", method: "POST", url: "{{baseUrl}}/orders" },
  { ...defaultRequest("col-2"), id: "req-3", name: "另一个集合", url: "https://api.example.test/other" },
];

const environments: Environment[] = [
  { id: "env-1", name: "预发", variables: [{ id: "e1", key: "tenant", value: "staging", enabled: true }] },
  { id: "env-2", name: "本地", variables: [] },
];

let container: HTMLDivElement | undefined;
let root: Root | undefined;

function emptyProgress(): RunnerProgressSnapshot {
  return { capacity: 256, dropped: 0, nextSequence: 0, events: [] };
}

function runningSnapshot(runId = "run-1", progress = emptyProgress()): RunnerSnapshot {
  return { runId, phase: "running", progress, result: null, failure: null };
}

function completedSnapshot(runId = "run-1", result: RunnerResult | null = resultFixture(), failure: RunnerSnapshot["failure"] = null): RunnerSnapshot {
  return {
    runId,
    phase: "completed",
    progress: {
      capacity: 256,
      dropped: 2,
      nextSequence: 4,
      events: [
        { type: "runStarted", sequence: 1, plannedCases: 2 },
        { type: "caseStarted", sequence: 2, caseId: "case-1", requestId: "req-2", iteration: 1, occurrence: 1 },
        {
          type: "caseFinished",
          sequence: 3,
          caseId: "case-1",
          requestId: "req-2",
          iteration: 1,
          occurrence: 1,
          status: "failed",
          reason: "assertion_failed",
          attempts: 1,
        },
      ],
    },
    result,
    failure,
  };
}

function resultFixture(): RunnerResult {
  return {
    durationMs: 350,
    status: "failed",
    exitCode: 1,
    termination: { reason: "case_failed", message: "存在失败用例" },
    summary: {
      total: 2,
      passed: 1,
      failed: 1,
      error: 0,
      skipped: 0,
      cancelled: 0,
      attempts: 2,
      retries: 0,
      assertions: { total: 3, passed: 2, failed: 1 },
    },
    cases: [
      {
        caseId: "case-0",
        collectionId: "col-1",
        requestId: "req-1",
        iteration: 1,
        occurrence: 1,
        status: "passed",
        reason: null,
        attempts: 1,
        retries: 0,
        durationMs: 100,
        assertions: [{ id: "a1", name: "状态码", status: "passed", error: null }],
        response: { status: 200, bytes: 20, sha256: "abc" },
        responsePreview: null,
        previewOmittedReason: null,
        error: null,
      },
      {
        caseId: "case-1",
        collectionId: "col-1",
        requestId: "req-2",
        iteration: 1,
        occurrence: 1,
        status: "failed",
        reason: "assertion_failed",
        attempts: 1,
        retries: 0,
        durationMs: 250,
        assertions: [{ id: "a2", name: "响应时间", status: "failed", error: "超过 200ms" }],
        response: { status: 500, bytes: 120, sha256: "def" },
        responsePreview: { text: "server error", bytes: 12, truncated: false },
        previewOmittedReason: null,
        error: null,
      },
    ],
    warnings: [{ code: "capture_truncated", message: "预览已截断" }],
    reportCommitted: true,
  };
}

beforeAll(() => {
  Object.defineProperty(HTMLElement.prototype, "getClientRects", {
    configurable: true,
    value: () => [{ x: 0, y: 0, width: 1, height: 1, top: 0, right: 1, bottom: 1, left: 0 }] as unknown as DOMRectList,
  });
  Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
    configurable: true,
    value: vi.fn(),
  });
});

beforeEach(() => {
  vi.useFakeTimers();
  backendMocks.runnerStart.mockReset();
  backendMocks.runnerPoll.mockReset();
  backendMocks.runnerCancel.mockReset();
  backendMocks.runnerHistory.mockReset();
  backendMocks.runnerHistory.mockResolvedValue([]);
  backendMocks.pickSavePath.mockReset();
  useAppStore.setState({
    collections,
    requests,
    environments,
    settings: {
      theme: "dark",
      activeEnvId: "env-1",
      globalVariables: [{ id: "g1", key: "region", value: "cn", enabled: true }],
    },
    runnerOpen: true,
    commandOpen: false,
  });
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  if (root) {
    act(() => root?.unmount());
    root = undefined;
  }
  container?.remove();
  container = undefined;
  document.body.innerHTML = "";
  vi.clearAllTimers();
  vi.useRealTimers();
});

async function renderDialog() {
  await act(async () => {
    root?.render(<RunnerDialog />);
    await Promise.resolve();
  });
}

async function settle() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

function button(label: string): HTMLButtonElement {
  const found = Array.from(document.querySelectorAll<HTMLButtonElement>("button")).find(
    (item) => item.textContent?.replace(/\s+/g, " ").trim() === label,
  );
  expect(found, `button "${label}"`).toBeTruthy();
  return found!;
}

function setControlValue(element: HTMLInputElement | HTMLSelectElement, value: string) {
  const prototype = element instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(prototype, "value")!.set!.call(element, value);
  element.dispatchEvent(new Event(element instanceof HTMLSelectElement ? "change" : "input", { bubbles: true }));
}

describe("RunnerDialog", () => {
  it("starts the selected collection with a camelCase plan and renders bounded progress plus terminal results", async () => {
    backendMocks.runnerStart.mockResolvedValue({ runId: "run-1" });
    backendMocks.runnerPoll
      .mockResolvedValueOnce(
        runningSnapshot("run-1", {
          capacity: 256,
          dropped: 2,
          nextSequence: 3,
          events: [
            { type: "runStarted", sequence: 1, plannedCases: 2 },
            { type: "caseStarted", sequence: 2, caseId: "case-1", requestId: "req-2", iteration: 1, occurrence: 1 },
          ],
        }),
      )
      .mockResolvedValueOnce(completedSnapshot());

    await renderDialog();
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain("Runner 批量运行");
    expect(document.querySelector<HTMLSelectElement>('select[aria-label="选择集合"]')?.value).toBe("col-1");
    expect(document.querySelector<HTMLSelectElement>('select[aria-label="选择环境"]')?.value).toBe("env-1");
    expect(Array.from(document.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')).filter((item) => item.checked)).toHaveLength(3);

    await act(async () => {
      button("开始运行").click();
      await Promise.resolve();
      await Promise.resolve();
    });
    await settle();

    expect(backendMocks.runnerStart).toHaveBeenCalledTimes(1);
    const [plan, workspace] = backendMocks.runnerStart.mock.calls[0] as [RunnerRunPlan, unknown];
    expect(plan).toEqual({
      collectionId: "col-1",
      environmentId: "env-1",
      selection: { mode: "all", requestIds: [] },
      iterations: 1,
      failurePolicy: "continue",
      maxAttempts: 1,
      delayMs: 0,
      concurrency: 1,
      runTimeoutMs: 60_000,
      capture: "failures",
      previewBytes: 2_048,
      persistScriptWrites: false,
      runtimeVariables: {},
    });
    const projected = workspace as {
      globals: unknown;
      environments: { id: string }[];
      collections: { id: string; requests: { id: string }[] }[];
      settings?: unknown;
    };
    expect(projected.globals).toEqual([{ key: "region", value: "cn", secret: false }]);
    expect(projected.environments[0]).toEqual({ id: "env-1", name: "预发", variables: [{ key: "tenant", value: "staging", secret: false }] });
    expect(projected.collections.map((item) => item.id)).toEqual(["col-1", "col-2"]);
    expect(projected.collections[0].requests.map((item) => item.id)).toEqual(["req-1", "req-2"]);
    expect(projected.settings).toBeUndefined();
    expect(backendMocks.runnerStart.mock.calls[0][2]).toEqual({ jsonPath: null, junitPath: null, htmlPath: null });

    expect(document.body.textContent).toContain("运行中");
    expect(document.body.textContent).toContain("开始用例：坏用例");
    expect(document.body.textContent).toContain("已丢弃 2 条最早事件");
    expect(button("关闭").disabled).toBe(true);
    expect(document.querySelector("[data-modal-close]")).toBeNull();
    expect(button("取消运行").disabled).toBe(false);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(100);
    });
    await settle();

    expect(backendMocks.runnerPoll).toHaveBeenCalledTimes(2);
    const text = document.body.textContent ?? "";
    expect(text).toContain("终态结果");
    expect(text).toContain("终止原因：case_failed");
    expect(text).toContain("存在失败用例");
    expect(text).toContain("未通过/未完成用例（1）");
    expect(text).toContain("坏用例");
    expect(text).toContain("超过 200ms");
    expect(text).toContain("capture_truncated");
    expect(text).not.toContain("server error");
    expect(button("关闭").disabled).toBe(false);
    expect(button("重新运行").disabled).toBe(false);

    await act(async () => {
      button("关闭").click();
      await Promise.resolve();
    });
    expect(useAppStore.getState().runnerOpen).toBe(false);
  });

  it("sends explicit ids and custom options, locks while starting, and cancels through the backend", async () => {
    let resolveStart!: (value: { runId: string }) => void;
    backendMocks.runnerStart.mockReturnValue(new Promise((resolve) => { resolveStart = resolve; }));
    backendMocks.runnerCancel.mockResolvedValue({ runId: "run-9", accepted: true });
    const cancelledResult: RunnerResult = {
      ...resultFixture(),
      status: "cancelled",
      exitCode: 130,
      termination: { reason: "cancelled", message: null },
      summary: {
        ...resultFixture().summary,
        total: 1,
        passed: 0,
        failed: 0,
        cancelled: 1,
        assertions: { total: 0, passed: 0, failed: 0 },
      },
      cases: [],
      warnings: [],
    };
    backendMocks.runnerPoll
      .mockResolvedValueOnce({ ...runningSnapshot("run-9"), phase: "running" })
      .mockResolvedValueOnce({ ...runningSnapshot("run-9"), phase: "cancelling" })
      .mockResolvedValueOnce(completedSnapshot("run-9", cancelledResult));

    await renderDialog();
    const badCase = document.querySelector<HTMLInputElement>('input[aria-label="选择请求 坏用例"]')!;
    await act(async () => {
      badCase.click();
      await Promise.resolve();
    });
    expect(badCase.checked).toBe(false);

    const iterations = document.querySelector<HTMLInputElement>('input[aria-label="迭代次数"]')!;
    const attempts = document.querySelector<HTMLInputElement>('input[aria-label="最大尝试次数"]')!;
    const delay = document.querySelector<HTMLInputElement>('input[aria-label="重试间隔（毫秒）"]')!;
    const timeout = document.querySelector<HTMLInputElement>('input[aria-label="运行超时（秒）"]')!;
    const policy = document.querySelector<HTMLSelectElement>('select[aria-label="失败策略"]')!;
    const capture = document.querySelector<HTMLSelectElement>('select[aria-label="报告捕获"]')!;
    await act(async () => {
      setControlValue(iterations, "2");
      setControlValue(attempts, "3");
      setControlValue(delay, "50");
      setControlValue(timeout, "5");
      setControlValue(policy, "bail");
      setControlValue(capture, "all");
      await Promise.resolve();
    });

    await act(async () => {
      button("开始运行").click();
      await Promise.resolve();
    });
    expect(button("关闭").disabled).toBe(true);
    expect(document.body.textContent).toContain("正在提交运行…");
    expect(Array.from(document.querySelectorAll("button")).some((item) => item.textContent?.includes("取消运行"))).toBe(false);

    await act(async () => {
      resolveStart({ runId: "run-9" });
      await Promise.resolve();
      await Promise.resolve();
    });
    await settle();
    expect(backendMocks.runnerStart).toHaveBeenCalledTimes(1);
    expect(backendMocks.runnerStart.mock.calls[0][0]).toMatchObject({
      selection: { mode: "ids", requestIds: ["req-1"] },
      iterations: 2,
      maxAttempts: 3,
      delayMs: 50,
      failurePolicy: "bail",
      capture: "all",
      runTimeoutMs: 5_000,
    });
    expect(backendMocks.runnerPoll).toHaveBeenCalledTimes(1);

    await act(async () => {
      button("取消运行").click();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(backendMocks.runnerCancel).toHaveBeenCalledWith("run-9");
    expect(button("取消中…").disabled).toBe(true);
    expect(button("关闭").disabled).toBe(true);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(100);
    });
    await settle();
    expect(backendMocks.runnerPoll).toHaveBeenCalledTimes(3);
    expect(document.body.textContent).toContain("终态结果");
    expect(document.body.textContent).toContain("终止原因：cancelled");
    expect(button("关闭").disabled).toBe(false);
  });

  it("shows backend failures as a terminal error and releases the dialog", async () => {
    backendMocks.runnerStart.mockResolvedValue({ runId: "run-panic" });
    backendMocks.runnerPoll.mockResolvedValue(
      completedSnapshot("run-panic", null, { code: "runner_panic", message: "后台线程异常终止", exitCode: 4 }),
    );

    await renderDialog();
    await act(async () => {
      button("开始运行").click();
      await Promise.resolve();
      await Promise.resolve();
    });
    await settle();

    expect(document.body.textContent).toContain("运行失败");
    expect(document.body.textContent).toContain("runner_panic");
    expect(document.body.textContent).toContain("后台线程异常终止");
    expect(document.body.textContent).not.toContain("终止原因：");
    expect(button("关闭").disabled).toBe(false);
  });

  it("keeps the dialog usable after a start rejection", async () => {
    backendMocks.runnerStart.mockRejectedValue(new Error("已有运行中的任务"));

    await renderDialog();
    await act(async () => {
      button("开始运行").click();
      await Promise.resolve();
      await Promise.resolve();
    });
    await settle();

    expect(document.querySelector('[role="alert"]')?.textContent).toContain("启动失败：已有运行中的任务");
    expect(button("开始运行").disabled).toBe(false);
    expect(button("关闭").disabled).toBe(false);
    expect(backendMocks.runnerPoll).not.toHaveBeenCalled();
  });

  it("disables start with a clear message when a collection has no saved requests", async () => {
    useAppStore.setState({ collections: [collections[1]], requests: [] });
    await renderDialog();
    expect(document.body.textContent).toContain("该集合没有关联请求；请先在集合中创建并保存请求。");
    expect(button("开始运行").disabled).toBe(true);
    expect(backendMocks.runnerStart).not.toHaveBeenCalled();
  });

  it("passes selected report paths and shows committed reports plus bounded run history", async () => {
    const summary: RunnerRecentSummary = {
      runId: "run-7",
      startedAt: "2026-12-31T01:00:00.000Z",
      finishedAt: "2026-12-31T01:00:01.000Z",
      status: "failed",
      exitCode: 1,
      summary: resultFixture().summary,
    };
    backendMocks.pickSavePath
      .mockResolvedValueOnce("C:\\Reports\\run.json")
      .mockResolvedValueOnce("C:\\Reports\\run.xml")
      .mockResolvedValueOnce("C:\\Reports\\run.html");
    backendMocks.runnerStart.mockResolvedValue({ runId: "run-7" });
    backendMocks.runnerPoll.mockResolvedValue(completedSnapshot("run-7"));
    backendMocks.runnerHistory
      .mockResolvedValueOnce([])
      .mockResolvedValue([summary]);

    await renderDialog();
    const pickButtons = Array.from(document.querySelectorAll<HTMLButtonElement>("button")).filter(
      (item) => item.textContent?.trim() === "选择路径",
    );
    expect(pickButtons).toHaveLength(3);
    await act(async () => {
      pickButtons[0].click();
      await Promise.resolve();
      await Promise.resolve();
      pickButtons[1].click();
      await Promise.resolve();
      await Promise.resolve();
      pickButtons[2].click();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(backendMocks.pickSavePath).toHaveBeenNthCalledWith(1, {
      defaultPath: "apilite-run.json",
      filters: [{ name: "JSON 报告", extensions: ["json"] }],
    });
    expect(backendMocks.pickSavePath).toHaveBeenNthCalledWith(2, {
      defaultPath: "apilite-run.xml",
      filters: [{ name: "JUnit XML 报告", extensions: ["xml"] }],
    });
    expect(backendMocks.pickSavePath).toHaveBeenNthCalledWith(3, {
      defaultPath: "apilite-run.html",
      filters: [{ name: "HTML 报告", extensions: ["html"] }],
    });
    expect(document.body.textContent).toContain("C:\\Reports\\run.json");
    expect(document.body.textContent).toContain("C:\\Reports\\run.xml");
    expect(document.body.textContent).toContain("C:\\Reports\\run.html");

    await act(async () => {
      button("开始运行").click();
      await Promise.resolve();
      await Promise.resolve();
    });
    await settle();
    await settle();
    expect(backendMocks.runnerStart.mock.calls[0][2]).toEqual({
      jsonPath: "C:\\Reports\\run.json",
      junitPath: "C:\\Reports\\run.xml",
      htmlPath: "C:\\Reports\\run.html",
    });
    expect(document.body.textContent).toContain("报告已提交");
    expect(document.body.textContent).toContain("JSON C:\\Reports\\run.json");
    expect(document.body.textContent).toContain("JUnit C:\\Reports\\run.xml");
    expect(document.body.textContent).toContain("HTML C:\\Reports\\run.html");
    expect(document.body.textContent).toContain("run-7");
    expect(document.body.textContent).toContain("通过 1/2");
    expect(document.body.textContent).toContain("最多 50 条");
  });

  it("shows a report write failure as an explicit error terminal, not a successful result", async () => {
    const failedReport: RunnerResult = {
      ...resultFixture(),
      status: "error",
      exitCode: 4,
      termination: { reason: "report_write_failed", message: "failed to write report: access denied" },
      reportCommitted: false,
    };
    backendMocks.runnerStart.mockResolvedValue({ runId: "run-report-fail" });
    backendMocks.runnerPoll.mockResolvedValue(completedSnapshot("run-report-fail", failedReport));

    await renderDialog();
    await act(async () => {
      button("开始运行").click();
      await Promise.resolve();
      await Promise.resolve();
    });
    await settle();

    expect(document.body.textContent).toContain("报告写入失败");
    expect(document.body.textContent).toContain("退出码 4");
    expect(document.body.textContent).toContain("未生成可用报告");
    expect(document.body.textContent).toContain("failed to write report: access denied");
    expect(document.body.textContent).not.toContain("报告已提交");
    expect(document.querySelector('[role="alert"]')?.textContent).toContain("报告写入失败");
    expect(button("重新运行").disabled).toBe(false);
  });

  it("blocks duplicate report destinations before submitting a run", async () => {
    backendMocks.pickSavePath.mockResolvedValue("C:\\Reports\\same.out");
    await renderDialog();
    const pickButtons = Array.from(document.querySelectorAll<HTMLButtonElement>("button")).filter(
      (item) => item.textContent?.trim() === "选择路径",
    );
    await act(async () => {
      pickButtons[0].click();
      await Promise.resolve();
      await Promise.resolve();
      pickButtons[1].click();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(document.body.textContent).toContain("三种报告不能写入同一个文件");
    expect(button("开始运行").disabled).toBe(true);
    await act(async () => {
      button("开始运行").click();
      await Promise.resolve();
    });
    expect(backendMocks.runnerStart).not.toHaveBeenCalled();
  });
});
