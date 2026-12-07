import type { RequestDoc } from "../types";
import { defaultRequest, emptyBody } from "./request";
import { uid } from "./utils";

export interface HarParseResult {
  requests: RequestDoc[];
  warnings: string[];
}

interface HarEntry {
  request?: {
    method?: string;
    url?: string;
    httpVersion?: string;
    headers?: Array<{ name?: string; value?: string }>;
    queryString?: Array<{ name?: string; value?: string }>;
    cookies?: Array<{ name?: string; value?: string }>;
    postData?: {
      mimeType?: string;
      text?: string;
      params?: Array<{ name?: string; value?: string; fileName?: string; contentType?: string }>;
    };
  };
}

export function parseHar(input: string | unknown): HarParseResult {
  const warnings: string[] = [];
  let data: { log?: { entries?: HarEntry[]; creator?: { name?: string; version?: string } } };
  try {
    data = typeof input === "string" ? JSON.parse(input) : (input as typeof data);
  } catch (error) {
    throw new Error(`HAR JSON 解析失败：${error instanceof Error ? error.message : String(error)}`);
  }
  const entries = data?.log?.entries;
  if (!Array.isArray(entries)) throw new Error("不是有效的 HAR：缺少 log.entries");
  const requests: RequestDoc[] = [];
  for (const entry of entries) {
    const source = entry.request;
    if (!source?.url) continue;
    const request = defaultRequest();
    request.id = uid("req");
    request.method = (source.method ?? "GET").toUpperCase();
    request.url = source.url;
    request.headers = (source.headers ?? [])
      .filter((item) => item.name)
      .map((item) => ({ key: item.name ?? "", value: item.value ?? "", enabled: true }));
    request.params = (source.queryString ?? [])
      .filter((item) => item.name)
      .map((item) => ({ key: item.name ?? "", value: item.value ?? "", enabled: true }));
    if (request.params.length > 0) {
      try {
        const parsed = new URL(request.url);
        parsed.search = "";
        request.url = parsed.toString();
      } catch {
        // keep raw url
      }
    }
    const post = source.postData;
    if (post) {
      const mime = (post.mimeType ?? "").toLowerCase();
      if (mime.includes("json")) {
        request.body = { ...emptyBody(), mode: "json", content: post.text ?? "", contentType: "application/json" };
      } else if (mime.includes("x-www-form-urlencoded")) {
        request.body = {
          ...emptyBody(),
          mode: "urlencoded",
          fields: (post.params ?? []).map((item) => ({
            key: item.name ?? "",
            value: item.value ?? "",
            enabled: true,
          })),
          contentType: "application/x-www-form-urlencoded",
        };
      } else if (mime.includes("multipart")) {
        request.body = {
          ...emptyBody(),
          mode: "formdata",
          form: (post.params ?? []).map((item) => ({
            key: item.name ?? "",
            value: item.value ?? item.fileName ?? "",
            enabled: true,
            kind: item.fileName ? "file" : "text",
            fileName: item.fileName,
          })),
          contentType: "multipart/form-data",
        };
      } else if (mime.includes("xml")) {
        request.body = { ...emptyBody(), mode: "xml", content: post.text ?? "", contentType: "application/xml" };
      } else if (post.text) {
        request.body = { ...emptyBody(), mode: "raw", content: post.text, contentType: post.mimeType || "text/plain" };
      }
    }
    try {
      const parsed = new URL(request.url);
      request.name = `${request.method} ${parsed.pathname === "/" ? parsed.hostname : parsed.pathname}`;
    } catch {
      request.name = `${request.method} ${request.url.slice(0, 40)}`;
    }
    requests.push(request);
  }
  if (requests.length === 0) warnings.push("HAR 中没有可导入的请求");
  return { requests, warnings };
}
