import { describe, expect, it, vi } from "vitest";
import { isSingleFlightPending, runSingleFlight } from "../singleFlight";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("runSingleFlight", () => {
  it("returns skipped without running duplicate work on the same key", async () => {
    const gate = deferred<void>();
    const firstTask = vi.fn(() => gate.promise);
    const secondTask = vi.fn(async () => undefined);
    const first = runSingleFlight("resource", firstTask);
    await expect(runSingleFlight("resource", secondTask)).resolves.toEqual({ status: "skipped" });
    expect(firstTask).toHaveBeenCalledTimes(1);
    expect(secondTask).not.toHaveBeenCalled();
    expect(isSingleFlightPending("resource")).toBe(true);
    gate.resolve();
    await expect(first).resolves.toEqual({ status: "success", value: undefined });
    expect(isSingleFlightPending("resource")).toBe(false);
  });

  it("acquires multiple keys atomically and preserves unrelated resources", async () => {
    const gate = deferred<string>();
    const first = runSingleFlight("a", () => gate.promise);
    await expect(runSingleFlight(["a", "b"], async () => "never")).resolves.toEqual({ status: "skipped" });
    expect(isSingleFlightPending("b")).toBe(false);
    await expect(runSingleFlight(["b", "c"], async () => "ok")).resolves.toEqual({
      status: "success",
      value: "ok",
    });
    gate.resolve("done");
    await expect(first).resolves.toEqual({ status: "success", value: "done" });
  });

  it("releases every key after a task rejection and allows a retry", async () => {
    await expect(
      runSingleFlight(["x", "y"], async () => {
        throw new Error("boom");
      }),
    ).rejects.toThrow("boom");
    expect(isSingleFlightPending(["x", "y"])).toBe(false);
    await expect(runSingleFlight(["x", "y"], async () => "retry")).resolves.toEqual({
      status: "success",
      value: "retry",
    });
  });

  it("allows different resources to run concurrently", async () => {
    const gate = deferred<void>();
    const one = runSingleFlight("one", () => gate.promise);
    await expect(runSingleFlight("two", async () => "two")).resolves.toEqual({
      status: "success",
      value: "two",
    });
    gate.resolve();
    await one;
  });
});
