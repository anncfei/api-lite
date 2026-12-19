import { readFileSync, existsSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

type JsonObject = Record<string, unknown>;

type Scenario = {
  id: string;
  title: string;
  requirements: string[];
  plan: JsonObject;
  workspace: { collections: { requests: { id: string; scripts: { enabled: boolean; preRequest: string; tests: string } }[] }[] };
  transport: JsonObject[];
  events: JsonObject[];
  expected: {
    rejected?: boolean;
    exitCode: number;
    status?: string;
    termination?: { reason: string };
    errorCode?: string;
    forbiddenSubstrings?: string[];
    reportCommitted?: boolean;
    persistenceMutations?: number;
    summary?: {
      total: number;
      passed: number;
      failed: number;
      error: number;
      skipped: number;
      cancelled: number;
      attempts: number;
      retries: number;
      assertions: { total: number; passed: number; failed: number };
    };
    cases?: {
      caseId: string;
      collectionId: string;
      requestId: string;
      iteration: number;
      occurrence: number;
      status: "passed" | "failed" | "error" | "skipped" | "cancelled";
      attempts: number;
      retries: number;
      assertions?: { id: string; status: string }[];
      previewOmittedReason?: string | null;
    }[];
    warnings?: { code: string }[];
    junit?: {
      tests: number;
      failures: number;
      errors: number;
      skipped: number;
      exitCode: number;
      status: string;
      testcaseNames: string[];
    };
  };
};

type Suite = { schemaVersion: string; suite: string; scenarios: Scenario[] };
type Manifest = {
  schemaVersion: string;
  contract: string;
  fixtureSchemaVersion: string;
  targetRelease: string;
  status: string;
  suites: { file: string; suite: string; scenarios: string[] }[];
  requirements: { id: string; description: string; fixtures: string[]; futureChecks: string[] }[];
  futureChecks: { id: string; requirement: string; slice: string }[];
};

const fixturesDir = resolve(process.cwd(), "tests/fixtures/runner");

function load<T>(name: string): T {
  return JSON.parse(readFileSync(resolve(fixturesDir, name), "utf8")) as T;
}

const manifest = load<Manifest>("manifest.json");
const suites = manifest.suites.map((entry) => load<Suite>(entry.file));
const scenarios = suites.flatMap((suite) => suite.scenarios);

describe("runner contract fixtures", () => {
  it("declares the contract-only boundary and bidirectional coverage", () => {
    expect(manifest.schemaVersion).toBe("apilite.runner.fixture-manifest/v1");
    expect(manifest.fixtureSchemaVersion).toBe("apilite.runner.fixture/v1");
    expect(manifest.status).toBe("contract-only");
    expect(manifest.targetRelease).toBe("0.3.0");
    expect(existsSync(resolve(process.cwd(), "docs/decisions/runner.md"))).toBe(true);
    expect(existsSync(resolve(fixturesDir, "README.md"))).toBe(true);
    expect(manifest.suites).toHaveLength(6);
    expect(manifest.requirements).toHaveLength(12);
    expect(manifest.futureChecks).toHaveLength(41);
    expect(scenarios).toHaveLength(18);

    const ids = scenarios.map((scenario) => scenario.id);
    expect(new Set(ids).size).toBe(ids.length);
    const actualIds = new Set(ids);
    const requirementIds = new Set(manifest.requirements.map((requirement) => requirement.id));
    expect(requirementIds.size).toBe(manifest.requirements.length);

    suites.forEach((suite, index) => {
      const entry = manifest.suites[index];
      expect(suite.schemaVersion).toBe(manifest.fixtureSchemaVersion);
      expect(suite.suite).toBe(entry.suite);
      expect(suite.scenarios.map((scenario) => scenario.id)).toEqual(entry.scenarios);
      for (const scenario of suite.scenarios) {
        expect(scenario.requirements.length).toBeGreaterThan(0);
        expect(new Set(scenario.requirements).size).toBe(scenario.requirements.length);
        for (const requirement of scenario.requirements) {
          const declared = manifest.requirements.find((item) => item.id === requirement);
          expect(declared?.fixtures).toContain(scenario.id);
        }
      }
    });

    for (const requirement of manifest.requirements) {
      expect(requirement.fixtures.length + requirement.futureChecks.length).toBeGreaterThan(0);
      for (const scenarioId of requirement.fixtures) {
        const scenario = scenarios.find((item) => item.id === scenarioId);
        expect(actualIds.has(scenarioId)).toBe(true);
        expect(scenario?.requirements).toContain(requirement.id);
      }
      for (const checkId of requirement.futureChecks) {
        const check = manifest.futureChecks.find((item) => item.id === checkId);
        expect(check?.requirement).toBe(requirement.id);
      }
    }

    const checkIds = manifest.futureChecks.map((check) => check.id);
    expect(new Set(checkIds).size).toBe(checkIds.length);
    for (const check of manifest.futureChecks) {
      expect(requirementIds.has(check.requirement)).toBe(true);
      expect(check.slice.length).toBeGreaterThan(0);
    }
  });

  it("has syntactically parseable script data and stable texture inputs", () => {
    for (const scenario of scenarios) {
      expect(scenario.title.length).toBeGreaterThan(0);
      expect(Array.isArray(scenario.transport)).toBe(true);
      expect(Array.isArray(scenario.events)).toBe(true);
      expect(scenario.expected.persistenceMutations).toBe(0);
      for (const collection of scenario.workspace.collections) {
        for (const request of collection.requests) {
          expect(() => new Function(request.scripts.preRequest)).not.toThrow();
          expect(() => new Function(request.scripts.tests)).not.toThrow();
        }
      }
      for (const item of scenario.transport) {
        expect("response" in item || "failure" in item).toBe(true);
        expect("response" in item && "failure" in item).toBe(false);
      }
    }
  });

  it("keeps rejection vectors side-effect free and runtime summaries consistent", () => {
    for (const scenario of scenarios) {
      const expected = scenario.expected;
      if (expected.rejected) {
        expect(expected).toMatchObject({
          rejected: true,
          exitCode: 2,
          casesExecuted: 0,
          reportCommitted: false,
          persistenceMutations: 0,
        });
        expect(["NO_CASES", "PLAN_TOO_LARGE", "UNSUPPORTED_CONCURRENCY", "INVALID_PLAN"]).toContain(expected.errorCode);
        expect(expected.cases).toBeUndefined();
        expect(expected.summary).toBeUndefined();
        continue;
      }

      expect(expected.cases).toBeDefined();
      expect(expected.summary).toBeDefined();
      const cases = expected.cases ?? [];
      const summary = expected.summary!;
      const count = (status: string) => cases.filter((item) => item.status === status).length;
      expect(summary).toMatchObject({
        total: cases.length,
        passed: count("passed"),
        failed: count("failed"),
        error: count("error"),
        skipped: count("skipped"),
        cancelled: count("cancelled"),
        attempts: cases.reduce((sum, item) => sum + item.attempts, 0),
        retries: cases.reduce((sum, item) => sum + item.retries, 0),
      });

      let assertionTotal = 0;
      let assertionPassed = 0;
      let assertionFailed = 0;
      for (const item of cases) {
        expect(item.caseId).toBe(`c:${item.collectionId}:r:${item.requestId}:i:${item.iteration}:k:${item.occurrence}`);
        let testIndex = 0;
        for (const assertion of item.assertions ?? []) {
          expect(assertion.id).toMatch(/^(pre|test):a:\d+$/);
          if (assertion.id.startsWith("test:a:")) {
            expect(assertion.id).toBe(`test:a:${testIndex}`);
            testIndex += 1;
          }
          assertionTotal += 1;
          if (assertion.status === "passed") assertionPassed += 1;
          if (assertion.status === "failed") assertionFailed += 1;
        }
      }
      expect(summary.assertions).toEqual({
        total: assertionTotal,
        passed: assertionPassed,
        failed: assertionFailed,
      });

      if (expected.junit) {
        expect(expected.junit.tests).toBe(cases.length);
        expect(expected.junit.failures).toBe(count("failed"));
        expect(expected.junit.errors).toBe(count("error"));
        expect(expected.junit.skipped).toBe(count("skipped") + count("cancelled"));
        expect(expected.junit.exitCode).toBe(expected.exitCode);
        expect(expected.junit.testcaseNames).toEqual(
          cases.map((item) => `${item.requestId}#${item.iteration}.${item.occurrence}`),
        );
        expect(expected.junit.status).toBe(
          expected.status === "passed" ? "passed" : expected.status === "cancelled" ? "cancelled" : "failed",
        );
      }
      expect(expected.reportCommitted).toBe(expected.status !== "error");
    }
  });

  it("keeps redaction expectations free of seeded secrets while covering all variants", () => {
    const redaction = scenarios.find((scenario) => scenario.id === "REPORT-03");
    const forbidden = redaction?.expected.forbiddenSubstrings ?? [];
    expect(forbidden).toHaveLength(3);
    expect(new Set(forbidden).size).toBe(forbidden.length);
    expect(redaction?.expected.cases?.some((item) => item.previewOmittedReason === "secret_taint")).toBe(true);
    const writtenReport = JSON.stringify({ ...redaction?.expected, forbiddenSubstrings: undefined });
    for (const value of forbidden) {
      expect(value.length).toBeGreaterThanOrEqual(36);
      expect(writtenReport).not.toContain(value);
    }
  });
});
