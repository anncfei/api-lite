import type { KeyValue } from "../types";

export interface VariableDraftReconciliation {
  draft: KeyValue[];
  conflicts: string[];
  /** True when remote changes were merged into the returned draft. */
  merged: boolean;
  /** Latest known remote revision, when supplied by the caller. */
  revision?: number;
}

function normalizeText(value: string | undefined): string {
  return value ?? "";
}

function normalizeEnabled(row: KeyValue): boolean {
  return row.enabled !== false;
}

/** Compare the fields a variable editor can change. The key is the row identity. */
export function variableRowsEqual(a: KeyValue | undefined, b: KeyValue | undefined): boolean {
  if (!a || !b) return a === b;
  return (
    a.key === b.key &&
    normalizeText(a.value) === normalizeText(b.value) &&
    Boolean(a.secret) === Boolean(b.secret) &&
    normalizeEnabled(a) === normalizeEnabled(b) &&
    normalizeText(a.description) === normalizeText(b.description)
  );
}

export function variableListsEqual(a: KeyValue[] | undefined, b: KeyValue[] | undefined): boolean {
  const left = a ?? [];
  const right = b ?? [];
  if (left.length !== right.length) return false;
  return left.every((row, index) => variableRowsEqual(row, right[index]));
}

/** Coerce an untyped settings value into a variable list, preserving row fields. */
export function variableList(value: unknown): KeyValue[] {
  if (!Array.isArray(value)) return [];
  return value.filter(
    (item): item is KeyValue => Boolean(item && typeof item === "object" && typeof (item as KeyValue).key === "string"),
  );
}

export function cloneVariableList(list: KeyValue[] | undefined): KeyValue[] {
  return (list ?? []).map((row) => ({ ...row }));
}

function uniqueKeyMap(list: KeyValue[]): Map<string, KeyValue> {
  const counts = new Map<string, number>();
  for (const row of list) {
    if (!row.key) continue;
    counts.set(row.key, (counts.get(row.key) ?? 0) + 1);
  }
  const map = new Map<string, KeyValue>();
  for (const row of list) {
    if (row.key && counts.get(row.key) === 1) map.set(row.key, row);
  }
  return map;
}

/**
 * Three-way reconciliation of variable rows by key identity.
 *
 * visible base/draft/remote -> result:
 * - only remote changed: take remote (including remote removals)
 * - only local changed: keep local (including local removals)
 * - both changed identically: accept the shared result
 * - both changed differently: keep local in draft and report the conflicting key
 *
 * Rows without a key (and duplicate keys) cannot be identified reliably; local
 * rows are kept verbatim and remote duplicates/keyless rows are ignored.
 * Draft order is preserved; remotely-added keys are appended in remote order.
 */
export function reconcileVariableDraft(
  base: KeyValue[] | undefined,
  draft: KeyValue[] | undefined,
  remote: KeyValue[] | undefined,
  revision?: number,
): VariableDraftReconciliation {
  const baseList = base ?? [];
  const draftList = draft ?? [];
  const remoteList = remote ?? [];
  const baseByKey = uniqueKeyMap(baseList);
  const remoteByKey = uniqueKeyMap(remoteList);
  const draftByKey = uniqueKeyMap(draftList);
  const draftKeys = new Set(draftList.map((row) => row.key).filter(Boolean));
  const conflicts: string[] = [];
  const output: KeyValue[] = [];
  const handled = new Set<string>();

  for (const localRow of draftList) {
    if (!localRow.key || !draftByKey.has(localRow.key) || handled.has(localRow.key)) {
      output.push({ ...localRow });
      continue;
    }
    const key = localRow.key;
    handled.add(key);
    const baseRow = baseByKey.get(key);
    const remoteRow = remoteByKey.get(key);
    const localChanged = !variableRowsEqual(baseRow, localRow);
    const remoteChanged = !variableRowsEqual(baseRow, remoteRow);
    if (!remoteChanged) {
      output.push({ ...localRow });
    } else if (!localChanged) {
      if (remoteRow) output.push({ ...remoteRow });
      // remote removal, local untouched -> row removed
    } else if (variableRowsEqual(localRow, remoteRow)) {
      output.push({ ...(remoteRow ?? localRow) });
    } else {
      conflicts.push(key);
      output.push({ ...localRow });
    }
  }

  for (const remoteRow of remoteList) {
    const key = remoteRow.key;
    if (!key || !remoteByKey.has(key) || draftKeys.has(key) || handled.has(key)) continue;
    handled.add(key);
    const baseRow = baseByKey.get(key);
    const localChanged = baseRow !== undefined; // local removed a previously known row
    const remoteChanged = !variableRowsEqual(baseRow, remoteRow);
    if (!localChanged && remoteChanged) {
      output.push({ ...remoteRow });
    } else if (localChanged && remoteChanged) {
      // local deleted a row the remote modified -> keep the local removal but surface the conflict
      conflicts.push(key);
    }
    // otherwise local removal wins, or the remote change is not a real change
  }

  return {
    draft: output,
    conflicts,
    merged: !variableListsEqual(draftList, output),
    ...(revision !== undefined ? { revision } : {}),
  };
}

export interface VariableDraftState {
  /** Last remote snapshot merged into the local draft. */
  base: KeyValue[];
  draft: KeyValue[];
  /** Unresolved conflict keys carried across remote refreshes. */
  conflicts: string[];
}

export interface VariableDraftStateUpdate extends VariableDraftState {
  merged: boolean;
  revision?: number;
}

/**
 * Stateful wrapper around reconcileVariableDraft for editors that stay open
 * across store refreshes. The base advances to the new remote snapshot, while
 * unresolved conflict keys persist until the local and remote rows agree or
 * the caller explicitly resolves them (reload / overwrite).
 */
export function reconcileVariableDraftState(
  state: VariableDraftState,
  remote: KeyValue[] | undefined,
  revision?: number,
): VariableDraftStateUpdate {
  const remoteList = remote ?? [];
  const result = reconcileVariableDraft(state.base, state.draft, remoteList, revision);
  const remoteByKey = uniqueKeyMap(remoteList);
  const draftByKey = uniqueKeyMap(result.draft);
  const conflictKeys = new Set<string>([...state.conflicts, ...result.conflicts]);
  const conflicts = [...conflictKeys].filter((key) => !variableRowsEqual(draftByKey.get(key), remoteByKey.get(key)));
  return {
    base: cloneVariableList(remoteList),
    draft: result.draft,
    conflicts,
    merged: !variableListsEqual(state.draft, result.draft),
    ...(revision !== undefined ? { revision } : {}),
  };
}

/** Monotonic revision update for a stored entity: never lowers a newer local revision. */
export function bumpRevision<T extends { revision?: number }>(item: T, revision: number | null | undefined): T {
  if (revision === null || revision === undefined) return item;
  const current = item.revision ?? 0;
  if (current >= revision) return item;
  return { ...item, revision };
}
