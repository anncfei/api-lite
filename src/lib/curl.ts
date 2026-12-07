import type { FormField, KeyValue, RequestDoc } from "../types";
import { defaultRequest, emptyBody } from "./request";
import { uid } from "./utils";

export interface CurlParseResult {
  request: RequestDoc;
  warnings: string[];
}

const VALUE_FLAGS = new Set([
  "-X",
  "--request",
  "-H",
  "--header",
  "-d",
  "--data",
  "--data-raw",
  "--data-binary",
  "--data-ascii",
  "--data-urlencode",
  "--json",
  "-F",
  "--form",
  "--form-string",
  "-u",
  "--user",
  "-A",
  "--user-agent",
  "-e",
  "--referer",
  "-b",
  "--cookie",
  "-c",
  "--cookie-jar",
  "-o",
  "--output",
  "-T",
  "--upload-file",
  "-x",
  "--proxy",
  "-U",
  "--proxy-user",
  "--url",
  "--max-time",
  "--connect-timeout",
  "--max-redirs",
  "--cert",
  "--key",
  "--cacert",
  "--resolve",
  "--interface",
  "--limit-rate",
  "--retry",
  "--retry-delay",
  "--write-out",
  "-w",
  "-m",
  "-K",
  "--config",
]);

const BOOLEAN_FLAGS = new Set([
  "-L",
  "--location",
  "-k",
  "--insecure",
  "-I",
  "--head",
  "-G",
  "--get",
  "--compressed",
  "--http2",
  "--http1.1",
  "--http1.0",
  "--no-keepalive",
  "-s",
  "--silent",
  "-S",
  "--show-error",
  "-v",
  "--verbose",
  "--fail",
  "-f",
  "--include",
  "-i",
  "--no-buffer",
  "-N",
  "--globoff",
  "-g",
  "--path-as-is",
]);

export function normalizeCurl(input: string): string {
  let text = input.replace(/\r\n/g, "\n").trim();
  text = text.replace(/^\s*(?:PS\s+[^>]*>\s*)/i, "");
  text = text.replace(/`\s*\n\s*/g, " ");
  text = text.replace(/\^\s*\n\s*/g, " ");
  text = text.replace(/\\\s*\n\s*/g, " ");
  return text;
}

export function tokenize(input: string): string[] {
  const tokens: string[] = [];
  let current = "";
  let quote: "'" | '"' | null = null;
  let escaped = false;
  const flush = () => {
    if (current.length > 0) {
      tokens.push(current);
      current = "";
    }
  };
  for (let i = 0; i < input.length; i += 1) {
    const char = input[i];
    if (escaped) {
      current += char === "n" ? "\n" : char === "t" ? "\t" : char;
      escaped = false;
      continue;
    }
    if (char === "\\") {
      escaped = true;
      continue;
    }
    if (quote === "'") {
      if (char === "'") quote = null;
      else current += char;
      continue;
    }
    if (quote === '"') {
      if (char === '"') quote = null;
      else if (char === "`") {
        const next = input[i + 1];
        if (next) {
          current += next;
          i += 1;
        }
      } else current += char;
      continue;
    }
    if (char === "'" || char === '"') {
      quote = char;
      continue;
    }
    if (char === "`") {
      const next = input[i + 1];
      if (next) {
        current += next;
        i += 1;
      }
      continue;
    }
    if (/\s/.test(char)) {
      flush();
      continue;
    }
    current += char;
  }
  flush();
  return tokens;
}

function headerPair(value: string): KeyValue | null {
  const index = value.indexOf(":");
  if (index <= 0) return null;
  return {
    key: value.slice(0, index).trim(),
    value: value.slice(index + 1).trim(),
    enabled: true,
  };
}

function parseFormField(value: string, fileMode: boolean): FormField | null {
  const index = value.indexOf("=");
  if (index <= 0) return null;
  const key = value.slice(0, index).trim();
  const raw = value.slice(index + 1);
  if (fileMode || raw.startsWith("@") || raw.startsWith("<")) {
    return {
      key,
      value: raw.replace(/^[@<]/, ""),
      enabled: true,
      kind: "file",
      fileName: raw.replace(/^[@<]/, "").split(/[\\/]/).pop(),
    };
  }
  return { key, value: raw, enabled: true, kind: "text" };
}

function splitData(value: string): KeyValue | null {
  const index = value.indexOf("=");
  if (index <= 0) return null;
  return { key: value.slice(0, index), value: value.slice(index + 1), enabled: true };
}

function splitUrl(url: string): { base: string; params: KeyValue[] } {
  const hashIndex = url.indexOf("#");
  const hash = hashIndex >= 0 ? url.slice(hashIndex) : "";
  const withoutHash = hashIndex >= 0 ? url.slice(0, hashIndex) : url;
  const index = withoutHash.indexOf("?");
  if (index < 0) return { base: withoutHash, params: [] };
  const base = withoutHash.slice(0, index);
  const query = withoutHash.slice(index + 1);
  const params: KeyValue[] = [];
  if (query) {
    const search = new URLSearchParams(query);
    search.forEach((value, key) => {
      params.push({ key, value, enabled: true });
    });
  }
  return { base: `${base}${hash}`, params };
}

export function parseCurl(input: string): CurlParseResult {
  const warnings: string[] = [];
  const tokens = tokenize(normalizeCurl(input));
  if (tokens.length === 0) throw new Error("命令为空");
  if (/^curl(\.exe)?$/i.test(tokens[0])) tokens.shift();
  else if (!/^(curl|curl\.exe)/i.test(tokens[0])) warnings.push("命令不是以 curl 开头，仍按 cURL 参数解析");

  let method = "";
  let url = "";
  let positionals: string[] = [];
  const headers: KeyValue[] = [];
  const params: KeyValue[] = [];
  const form: FormField[] = [];
  const data: string[] = [];
  const urlEncodedData: KeyValue[] = [];
  let dataIsBinary = false;
  let dataIsRaw = false;
  let jsonFlag = false;
  let getMode = false;
  let headMode = false;
  let basicUser = "";
  let cookieHeader = "";
  let maxTime: number | undefined;
  let connectTimeout: number | undefined;
  let maxRedirs: number | undefined;
  let followRedirects = true;
  let verifyTls = true;
  let proxy: string | undefined;
  let proxyUser: string | undefined;
  let http2 = true;
  let userAgent: string | undefined;
  let referer: string | undefined;

  for (let i = 0; i < tokens.length; i += 1) {
    let token = tokens[i];
    if (!token.startsWith("-")) {
      positionals.push(token);
      continue;
    }
    let valueFromEquals: string | null = null;
    if (token.startsWith("--") && token.includes("=")) {
      const index = token.indexOf("=");
      valueFromEquals = token.slice(index + 1);
      token = token.slice(0, index);
    }
    const takeValue = (): string => {
      if (valueFromEquals != null) return valueFromEquals;
      const next = tokens[i + 1];
      if (next === undefined) throw new Error(`参数 ${token} 缺少值`);
      i += 1;
      return next;
    };
    if (BOOLEAN_FLAGS.has(token)) {
      if (token === "-I" || token === "--head") {
        headMode = true;
        method = "HEAD";
      } else if (token === "-G" || token === "--get") {
        getMode = true;
      } else if (token === "--http2") {
        http2 = true;
      } else if (token === "--http1.1" || token === "--http1.0") {
        http2 = false;
      }
      continue;
    }
    if (!VALUE_FLAGS.has(token)) {
      if (/^-[A-Za-z].+/.test(token) && token.length > 2) {
        const short = token.slice(0, 2);
        if (VALUE_FLAGS.has(short)) {
          token = short;
          if (valueFromEquals == null) valueFromEquals = tokens[i].slice(2);
        } else {
          warnings.push(`忽略未知参数 ${token}`);
          continue;
        }
      } else {
        warnings.push(`忽略未知参数 ${token}`);
        continue;
      }
    }
    const value = takeValue();
    switch (token) {
      case "-X":
      case "--request":
        method = value.toUpperCase();
        break;
      case "-H":
      case "--header": {
        const header = headerPair(value);
        if (header) headers.push(header);
        else warnings.push(`无法解析请求头：${value}`);
        break;
      }
      case "-d":
      case "--data":
      case "--data-ascii":
        data.push(value);
        break;
      case "--data-raw":
        dataIsRaw = true;
        data.push(value);
        break;
      case "--data-binary":
        dataIsBinary = true;
        data.push(value);
        break;
      case "--data-urlencode": {
        const pair = splitData(value);
        if (pair) urlEncodedData.push(pair);
        else urlEncodedData.push({ key: value, value: "", enabled: true });
        break;
      }
      case "--json":
        jsonFlag = true;
        data.push(value);
        break;
      case "-F":
      case "--form":
      case "--form-string": {
        const field = parseFormField(value, token !== "--form-string");
        if (field) form.push(field);
        else warnings.push(`无法解析表单字段：${value}`);
        break;
      }
      case "-u":
      case "--user":
        basicUser = value;
        break;
      case "-A":
      case "--user-agent":
        userAgent = value;
        break;
      case "-e":
      case "--referer":
        referer = value;
        break;
      case "-b":
      case "--cookie":
        cookieHeader = value;
        break;
      case "-c":
      case "--cookie-jar":
        warnings.push("cookie 写入文件已忽略；ApiLite 使用自身 Cookie 存储");
        break;
      case "--url":
        url = value;
        break;
      case "-m":
      case "--max-time": {
        const seconds = Number(value);
        if (Number.isFinite(seconds) && seconds > 0) maxTime = Math.round(seconds * 1000);
        break;
      }
      case "--connect-timeout": {
        const seconds = Number(value);
        if (Number.isFinite(seconds) && seconds > 0) connectTimeout = Math.round(seconds * 1000);
        break;
      }
      case "--max-redirs":
        maxRedirs = Number(value);
        break;
      case "-L":
      case "--location":
        break;
      case "-k":
      case "--insecure":
        verifyTls = false;
        break;
      case "-x":
      case "--proxy":
        proxy = value;
        break;
      case "-U":
      case "--proxy-user":
        proxyUser = value;
        break;
      case "--http2":
        http2 = true;
        break;
      case "--http1.1":
      case "--http1.0":
        http2 = false;
        break;
      case "-o":
      case "--output":
        warnings.push("输出文件参数已忽略，响应会在界面中展示并可在保存");
        break;
      case "-T":
      case "--upload-file":
        warnings.push("上传文件参数暂不自动映射，请手动设置 body");
        break;
      case "--cert":
      case "--key":
      case "--cacert":
      case "--resolve":
      case "--interface":
      case "--limit-rate":
      case "--retry":
      case "--retry-delay":
      case "--write-out":
      case "-w":
      case "-K":
      case "--config":
        warnings.push(`参数 ${token} 暂不支持，已忽略`);
        break;
      default:
        warnings.push(`参数 ${token} 暂未处理`);
    }
  }

  if (!url) url = positionals[0] ?? "";
  if (!url) throw new Error("未找到 URL");
  if (!/^https?:\/\//i.test(url)) {
    if (/^[\w.-]+\.[a-z]{2,}(\/|$)/i.test(url)) url = `https://${url}`;
    else throw new Error("URL 必须以 http:// 或 https:// 开头");
  }

  if (getMode && data.length > 0) {
    const query = data.join("&");
    url += (url.includes("?") ? "&" : "?") + query;
    data.length = 0;
  }

  const split = splitUrl(url);
  params.push(...split.params);

  if (cookieHeader && !headers.some((item) => item.key.toLowerCase() === "cookie")) {
    headers.push({ key: "Cookie", value: cookieHeader, enabled: true });
  }
  if (userAgent && !headers.some((item) => item.key.toLowerCase() === "user-agent")) {
    headers.push({ key: "User-Agent", value: userAgent, enabled: true });
  }
  if (referer && !headers.some((item) => item.key.toLowerCase() === "referer")) {
    headers.push({ key: "Referer", value: referer, enabled: true });
  }
  const contentTypeHeader = headers.find((item) => item.key.toLowerCase() === "content-type")?.value ?? "";
  const acceptsCompressed = tokens.includes("--compressed");
  if (acceptsCompressed && !headers.some((item) => item.key.toLowerCase() === "accept-encoding")) {
    headers.push({ key: "Accept-Encoding", value: "gzip, deflate, br", enabled: true });
  }

  const request = defaultRequest();
  request.id = uid("req");
  request.method = method || (headMode ? "HEAD" : data.length > 0 || form.length > 0 ? "POST" : "GET");
  request.url = split.base;
  request.params = params;
  request.headers = headers;
  request.settings = {
    ...request.settings,
    timeoutMs: maxTime ?? request.settings.timeoutMs,
    connectTimeoutMs: connectTimeout ?? request.settings.connectTimeoutMs,
    followRedirects,
    maxRedirects: maxRedirs && maxRedirs > 0 ? maxRedirs : request.settings.maxRedirects,
    verifyTls,
    http2,
    proxy,
    proxyUsername: proxyUser?.split(":")[0],
    proxyPassword: proxyUser?.includes(":") ? proxyUser.split(":").slice(1).join(":") : undefined,
  };

  if (form.length > 0) {
    request.body = {
      ...emptyBody(),
      mode: "formdata",
      form,
      contentType: "multipart/form-data",
    };
  } else if (data.length > 0 || urlEncodedData.length > 0) {
    const joined = data.join("&");
    if (jsonFlag || contentTypeHeader.includes("application/json")) {
      request.body = { ...emptyBody(), mode: "json", content: joined, contentType: "application/json", language: "json" };
    } else if (dataIsBinary && joined.startsWith("@")) {
      request.body = { ...emptyBody(), mode: "binary", path: joined.slice(1), contentType: contentTypeHeader || "application/octet-stream" };
    } else if (!dataIsRaw && joined.startsWith("@") && !joined.includes("=")) {
      request.body = { ...emptyBody(), mode: "binary", path: joined.slice(1), contentType: contentTypeHeader || "application/octet-stream" };
    } else if (urlEncodedData.length > 0 || (!contentTypeHeader && !jsonFlag)) {
      const fields: KeyValue[] = [...urlEncodedData];
      for (const item of data) {
        const pair = splitData(item);
        if (pair) fields.push(pair);
      }
      request.body = { ...emptyBody(), mode: "urlencoded", fields, contentType: "application/x-www-form-urlencoded" };
    } else {
      request.body = {
        ...emptyBody(),
        mode: contentTypeHeader.includes("xml") ? "xml" : contentTypeHeader.includes("html") ? "html" : "raw",
        content: joined,
        contentType: contentTypeHeader || "text/plain",
        language: contentTypeHeader.includes("xml") ? "xml" : contentTypeHeader.includes("html") ? "html" : "text",
      };
    }
  }

  if (basicUser) {
    const index = basicUser.indexOf(":");
    request.auth = {
      type: "basic",
      username: index >= 0 ? basicUser.slice(0, index) : basicUser,
      password: index >= 0 ? basicUser.slice(index + 1) : "",
    };
  }

  try {
    const parsed = new URL(split.base);
    const path = parsed.pathname === "/" ? "" : parsed.pathname;
    request.name = `${request.method} ${path || parsed.hostname}`;
  } catch {
    request.name = `${request.method} ${split.base.slice(0, 40)}`;
  }

  return { request, warnings };
}
