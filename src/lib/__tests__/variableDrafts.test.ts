import { describe, expect, it } from "vitest";
import type { KeyValue } from "../../types";
import {
  bumpRevision,
  reconcileVariableDraft,
  reconcileVariableDraftState,
  variableListsEqual,
  variableRowsEqual,
} from "../variableDrafts";

function row(key: string, value: string, extra: Partial<KeyValue> = {}): KeyValue {
  return { id: key, key, value, enabled: true, description: "", ...extra };
}

function pairs(list: KeyValue[]): Array<[string, string]> {
  return list.map((item) => [item.key, item.value]);
}

describe("reconcileVariableDraft", () => {
  it("takes a remote-only change", () => {
    const result = reconcileVariableDraft([row("x", "1")], [row("x", "1")], [row("x", "2")], 7);
    expect(pairs(result.draft)).toEqual([["x", "2"]]);
    expect(result.conflicts).toEqual([]);
    expect(result.merged).toBe(true);
    expect(result.revision).toBe(7);
  });

  it("keeps a local-only change", () => {
    const result = reconcileVariableDraft([row("x", "1")], [row("x", "2")], [row("x", "1")]);
    expect(pairs(result.draft)).toEqual([["x", "2"]]);
    expect(result.conflicts).toEqual([]);
    expect(result.merged).toBe(false);
  });

  it("accepts identical local and remote changes", () => {
    const result = reconcileVariableDraft([row("x", "1")], [row("x", "2")], [row("x", "2")]);
    expect(pairs(result.draft)).toEqual([["x", "2"]]);
    expect(result.conflicts).toEqual([]);
  });

  it("reports a conflict and keeps the local draft when both changed differently", () => {
    const result = reconcileVariableDraft([row("x", "1")], [row("x", "2")], [row("x", "3")]);
    expect(pairs(result.draft)).toEqual([["x", "2"]]);
    expect(result.conflicts).toEqual(["x"]);
  });

  it("accepts a remote removal when the row was untouched locally", () => {
    const base = [row("x", "1"), row("y", "1")];
    const result = reconcileVariableDraft(base, [row("x", "1"), row("y", "1")], [row("y", "1")]);
    expect(pairs(result.draft)).toEqual([["y", "1"]]);
    expect(result.conflicts).toEqual([]);
    expect(result.merged).toBe(true);
  });

  it("keeps a local removal when the remote row was untouched", () => {
    const base = [row("x", "1"), row("y", "1")];
    const result = reconcileVariableDraft(base, [row("y", "1")], [row("x", "1"), row("y", "1")]);
    expect(pairs(result.draft)).toEqual([["y", "1"]]);
    expect(result.conflicts).toEqual([]);
  });

  it("flags a conflict when the local side removed a row the remote changed", () => {
    const result = reconcileVariableDraft([row("x", "1")], [], [row("x", "2")]);
    expect(result.draft).toEqual([]);
    expect(result.conflicts).toEqual(["x"]);
  });

  it("appends a remote-only addition and keeps a local-only addition", () => {
    const base = [row("x", "1")];
    const remoteAdd = reconcileVariableDraft(base, [row("x", "1")], [row("x", "1"), row("new", "r")]);
    expect(pairs(remoteAdd.draft)).toEqual([
      ["x", "1"],
      ["new", "r"],
    ]);
    expect(remoteAdd.conflicts).toEqual([]);
    const localAdd = reconcileVariableDraft(base, [row("x", "1"), row("mine", "l")], base);
    expect(pairs(localAdd.draft)).toEqual([
      ["x", "1"],
      ["mine", "l"],
    ]);
    expect(localAdd.conflicts).toEqual([]);
  });

  it("handles both sides adding the same key", () => {
    const same = reconcileVariableDraft([], [row("z", "5")], [row("z", "5")]);
    expect(pairs(same.draft)).toEqual([["z", "5"]]);
    expect(same.conflicts).toEqual([]);
    const different = reconcileVariableDraft([], [row("z", "5")], [row("z", "6")]);
    expect(pairs(different.draft)).toEqual([["z", "5"]]);
    expect(different.conflicts).toEqual(["z"]);
  });

  it("compares key, value, secret, enabled and description fields", () => {
    const base = [row("x", "1", { secret: false, enabled: true, description: "d" })];
    const secretdraft = [row("x", "1", { secret: true, enabled: true, description: "d" })];
    const secretRemote = [row("x", "1", { secret: true, enabled: true, description: "d" })];
    const same = reconcileVariableDraft(base, secretdraft, secretRemote);
    expect(same.conflicts).toEqual([]);
    expect(same.draft[0].secret).toBe(true);

    const draftDisabled = [row("x", "1", { secret: false, enabled: false, description: "d" })];
    const remoteSecret = [row("x", "1", { secret: true, enabled: true, description: "d" })];
    const conflict = reconcileVariableDraft(base, draftDisabled, remoteSecret);
    expect(conflict.conflicts).toEqual(["x"]);
    expect(conflict.draft[0].enabled).toBe(false);
  });

  it("treats a missing enabled flag as true", () => {
    const a: KeyValue = { key: "x", value: "1", enabled: true, description: "" };
    const b: KeyValue = { key: "x", value: "1", description: "" } as KeyValue;
    expect(variableRowsEqual(a, b)).toBe(true);
  });

  it("preserves draft order and keeps keyless/duplicate local rows verbatim", () => {
    const draft: KeyValue[] = [
      row("x", "1"),
      { ...row("", "keyless"), id: "k0" },
      row("dup", "a", { id: "d1" }),
      row("dup", "b", { id: "d2" }),
    ];
    const remote: KeyValue[] = [
      row("x", "1"),
      row("", "remote-keyless"),
      row("dup", "remote"),
      row("added", "r"),
    ];
    const result = reconcileVariableDraft(draft, draft, remote);
    expect(result.draft.map((item) => [item.key, item.value])).toEqual([
      ["x", "1"],
      ["", "keyless"],
      ["dup", "a"],
      ["dup", "b"],
      ["added", "r"],
    ]);
    expect(result.draft[2].id).toBe("d1");
    expect(result.draft[3].id).toBe("d2");
    expect(result.conflicts).toEqual([]);
  });

  it("does not mutate the source lists", () => {
    const base = [row("x", "1")];
    const draft = [row("x", "2")];
    const remote = [row("x", "3")];
    reconcileVariableDraft(base, draft, remote);
    expect(pairs(base)).toEqual([["x", "1"]]);
    expect(pairs(draft)).toEqual([["x", "2"]]);
    expect(pairs(remote)).toEqual([["x", "3"]]);
  });
});

describe("reconcileVariableDraftState", () => {
  it("advances the base while keeping unresolved conflict keys across refreshes", () => {
    let state = { base: [row("x", "1")], draft: [row("x", "2")], conflicts: [] as string[] };
    const first = reconcileVariableDraftState(state, [row("x", "3")], 4);
    expect(first.conflicts).toEqual(["x"]);
    expect(pairs(first.draft)).toEqual([["x", "2"]]);
    expect(pairs(first.base)).toEqual([["x", "3"]]);
    expect(first.merged).toBe(false);
    expect(first.revision).toBe(4);
    state = { base: first.base, draft: first.draft, conflicts: first.conflicts };

    // A remote change on another key is merged while the conflict stays listed.
    const second = reconcileVariableDraftState(state, [row("x", "3"), row("y", "9")], 5);
    expect(second.conflicts).toEqual(["x"]);
    expect(pairs(second.draft)).toEqual([
      ["x", "2"],
      ["y", "9"],
    ]);
    expect(second.merged).toBe(true);
    state = { base: second.base, draft: second.draft, conflicts: second.conflicts };

    // Once the remote catches up with the local value the conflict clears.
    const third = reconcileVariableDraftState(state, [row("x", "2"), row("y", "9")], 6);
    expect(third.conflicts).toEqual([]);
    expect(pairs(third.draft)).toEqual([
      ["x", "2"],
      ["y", "9"],
    ]);
  });
});

describe("bumpRevision", () => {
  it("never lowers a newer local revision", () => {
    const item = { id: "e1", revision: 5 };
    expect(bumpRevision(item, 3)).toBe(item);
    expect(bumpRevision(item, 5)).toBe(item);
    expect(bumpRevision(item, 9)).toEqual({ id: "e1", revision: 9 });
    expect(bumpRevision(item, null)).toBe(item);
    expect(bumpRevision<{ id: string; revision?: number }>({ id: "e1" }, 2)).toEqual({ id: "e1", revision: 2 });
  });

  it("compares variable lists by value", () => {
    expect(variableListsEqual([row("x", "1")], [row("x", "1")])).toBe(true);
    expect(variableListsEqual([row("x", "1")], [row("x", "2")])).toBe(false);
    expect(variableListsEqual(undefined, [])).toBe(true);
  });
});
