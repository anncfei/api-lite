import { describe, expect, it } from "vitest";
import type { HistoryEntry } from "../../types";
import { historySearchText, historySubtitle, historyTitle, matchesHistoryQuery } from "../historyDisplay";

const metadataEntry: HistoryEntry = {
  id: "h1",
  method: "POST",
  status: 404,
  statusText: "Not Found",
  durationMs: 12,
  size: 34,
  createdAt: "2026-01-02T03:04:05.000Z",
  detailLevel: "metadata",
};

describe("history display helpers", () => {
  it("uses a metadata label and never invents a URL", () => {
    expect(historyTitle(metadataEntry)).toBe("仅元数据记录");
    expect(historySubtitle(metadataEntry)).toBe("仅保留元数据（无 URL）");
    expect(historySubtitle(metadataEntry)).not.toContain("http");
    expect(historyTitle(metadataEntry)).not.toContain("http");
  });

  it("searches metadata entries safely without optional fields", () => {
    expect(matchesHistoryQuery(metadataEntry, "post")).toBe(true);
    expect(matchesHistoryQuery(metadataEntry, "404")).toBe(true);
    expect(matchesHistoryQuery(metadataEntry, "not found")).toBe(true);
    expect(matchesHistoryQuery(metadataEntry, "2026-01-02")).toBe(true);
    expect(matchesHistoryQuery(metadataEntry, "example.com")).toBe(false);
    expect(matchesHistoryQuery(metadataEntry, "")).toBe(true);
  });

  it("prefers name, then url, for titled entries", () => {
    const named: HistoryEntry = {
      ...metadataEntry,
      name: "登录",
      url: "https://example.test/login",
      detailLevel: "redacted",
    };
    expect(historyTitle(named)).toBe("登录");
    expect(historySubtitle(named)).toBe("https://example.test/login");
    expect(historySearchText(named)).toContain("登录");
    expect(historySearchText(named)).toContain("https://example.test/login");
    const urlOnly: HistoryEntry = { ...metadataEntry, url: "https://example.test/x", detailLevel: "redacted" };
    expect(historyTitle(urlOnly)).toBe("https://example.test/x");
    const noUrl: HistoryEntry = { ...metadataEntry, detailLevel: "redacted" };
    expect(historyTitle(noUrl)).toBe("未命名请求");
    expect(historySubtitle(noUrl)).toBe("无 URL");
  });
});
