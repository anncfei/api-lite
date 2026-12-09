import { describe, expect, it } from "vitest";
import { mergeVariables } from "../../store";
import type { KeyValue } from "../../types";

function row(key: string, value: string, enabled = true): KeyValue {
  return { id: key, key, value, enabled, description: "" };
}

describe("mergeVariables", () => {
  it("updates existing rows and appends new ones", () => {
    const current = [row("token", "old"), row("keep", "same")];
    const merged = mergeVariables(current, { token: "new", added: "1" }, []);
    expect(merged.map((item) => [item.key, item.value])).toEqual([
      ["token", "new"],
      ["keep", "same"],
      ["added", "1"],
    ]);
    expect(current[0].value).toBe("old");
  });

  it("removes keys and ignores missing current lists", () => {
    expect(mergeVariables(undefined, { a: "1" }, [])).toHaveLength(1);
    expect(
      mergeVariables([row("a", "1"), row("b", "2")], undefined, ["a"]).map(
        (item) => item.key,
      ),
    ).toEqual(["b"]);
  });

  it("lets removal win over an update and keeps disabled rows", () => {
    const current = [row("disabled", "x", false), row("gone", "x"), row("kept", "x")];
    const merged = mergeVariables(
      current,
      { gone: "should-not-return", kept: "updated" },
      ["gone"],
    );
    expect(merged.map((item) => [item.key, item.value, item.enabled])).toEqual([
      ["disabled", "x", false],
      ["kept", "updated", true],
    ]);
  });

  it("returns a fresh list without mutating the source array", () => {
    const current = [row("a", "1")];
    const merged = mergeVariables(current, { a: "2" }, []);
    expect(merged).not.toBe(current);
    expect(merged[0]).not.toBe(current[0]);
  });
});
