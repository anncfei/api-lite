import type { HistoryEntry } from "../types";

export type HistoryDisplayEntry = Pick<HistoryEntry, "method"> &
  Partial<Pick<HistoryEntry, "name" | "url" | "detailLevel" | "status" | "statusText" | "createdAt">>;

/**
 * Metadata-only history entries intentionally have no URL or name. Never fall
 * back to a synthesized or default URL for them.
 */
export function historyTitle(entry: HistoryDisplayEntry): string {
  const name = entry.name?.trim();
  if (name) return name;
  const url = entry.url?.trim();
  if (url) return url;
  return entry.detailLevel === "metadata" ? "仅元数据记录" : "未命名请求";
}

export function historySubtitle(entry: HistoryDisplayEntry): string {
  const url = entry.url?.trim();
  if (url) return url;
  return entry.detailLevel === "metadata" ? "仅保留元数据（无 URL）" : "无 URL";
}

export function historySearchText(entry: HistoryDisplayEntry): string {
  return [entry.method, entry.name ?? "", entry.url ?? ""].filter(Boolean).join(" ");
}

export function matchesHistoryQuery(entry: HistoryDisplayEntry, query: string): boolean {
  const value = query.trim().toLowerCase();
  if (!value) return true;
  const fields: Array<string | number | undefined> = [
    entry.name,
    entry.url,
    entry.method,
    entry.status,
    entry.statusText,
    entry.createdAt,
  ];
  return fields.some((field) => field !== undefined && String(field).toLowerCase().includes(value));
}
