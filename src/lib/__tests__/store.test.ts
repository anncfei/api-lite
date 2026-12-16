import { describe, expect, it } from "vitest";
import { appendWsMessages, mergeVariables, wsMessageBytes } from "../../store";
import type { KeyValue, WsMessage } from "../../types";

function wsMessage(index: number, data = "x"): WsMessage {
  return {
    id: `m${index}`,
    direction: "in",
    kind: "text",
    data,
    size: data.length,
    at: "2026-01-01T00:00:00.000Z",
  };
}

function row(key: string, value: string, enabled = true): KeyValue {
  return { id: key, key, value, enabled, description: "" };
}

describe("appendWsMessages", () => {
  it("keeps the newest messages within the count budget", () => {
    const result = appendWsMessages([wsMessage(1), wsMessage(2)], [wsMessage(3)], 2);
    expect(result.messages.map((item) => item.id)).toEqual(["m2", "m3"]);
    expect(result.dropped).toBe(1);
  });

  it("drops oldest messages when the byte budget is exceeded", () => {
    const result = appendWsMessages([wsMessage(1, "aaaa"), wsMessage(2, "bbbb")], [wsMessage(3, "cccc")], 10, 8);
    expect(result.messages.map((item) => item.id)).toEqual(["m2", "m3"]);
    expect(result.dropped).toBe(1);
  });

  it("can drop everything when a single message is over budget", () => {
    const result = appendWsMessages([], [wsMessage(1, "0123456789")], 10, 4);
    expect(result.messages).toEqual([]);
    expect(result.dropped).toBe(1);
  });

  it("charges UTF-8 bytes for Chinese and emoji", () => {
    expect(wsMessageBytes(wsMessage(1, "中文"))).toBe(6);
    expect(wsMessageBytes(wsMessage(2, "😀"))).toBe(4);
    const result = appendWsMessages([], [wsMessage(1, "中文"), wsMessage(2, "😀")], 10, 10);
    expect(result.messages.map((item) => item.id)).toEqual(["m1", "m2"]);
    expect(result.dropped).toBe(0);
    const over = appendWsMessages(result.messages, [wsMessage(3, "x")], 10, 10);
    expect(over.messages.map((item) => item.id)).toEqual(["m2", "m3"]);
    expect(over.dropped).toBe(1);
  });

  it("uses base64 length as the binary budget upper bound", () => {
    const binary: WsMessage = { ...wsMessage(1, "AAAA"), kind: "binary", size: 3 };
    expect(wsMessageBytes(binary)).toBe(4);
    const result = appendWsMessages([], [binary], 10, 3);
    expect(result.messages).toEqual([]);
    expect(result.dropped).toBe(1);
  });
});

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

  it("marks existing and new variables as secret when the backend reports a secret read", () => {
    const current = [row("token", "old-secret")];
    const merged = mergeVariables(
      current,
      { token: "fresh-secret", newSecret: "fresh-secret-value" },
      [],
      new Set(["token", "newSecret"]),
    );
    expect(merged.find((item) => item.key === "token")?.secret).toBe(true);
    expect(merged.find((item) => item.key === "newSecret")?.secret).toBe(true);
    expect(current[0].secret).toBeUndefined();
  });

  it("preserves an existing secret flag when the update does not change it", () => {
    const current = [{ ...row("token", "old-secret"), secret: true }];
    const merged = mergeVariables(current, { token: "fresh-secret" }, [], new Set());
    expect(merged[0].secret).toBe(true);
  });

  it("does not invent a secret flag for ordinary variables", () => {
    const merged = mergeVariables([], { normal: "value" }, [], new Set());
    expect(merged[0].secret).toBeUndefined();
  });

  it("removes a secret variable when it is in the removal list", () => {
    const current = [{ ...row("token", "old-secret"), secret: true }, row("keep", "1")];
    const merged = mergeVariables(current, { token: "ignored" }, ["token"], new Set(["token"]));
    expect(merged.map((item) => item.key)).toEqual(["keep"]);
  });
});
