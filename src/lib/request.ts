import type {
  AuthConfig,
  Collection,
  Environment,
  KeyValue,
  RequestDoc,
  SendArgs,
  SettingsMap,
  BodyConfig,
  FormField,
} from "../types";
import { bytesToBase64 } from "./utils";
import { resolveVariables, type VariableScopes } from "./variables";

export const DEFAULT_REQUEST_SETTINGS = {
  timeoutMs: 30000,
  connectTimeoutMs: 10000,
  followRedirects: true,
  maxRedirects: 10,
  verifyTls: true,
  http2: true,
} as const;

export function emptyBody(): BodyConfig {
  return {
    mode: "none",
    content: "",
    contentType: "application/json",
    language: "json",
    fields: [],
    form: [],
    path: "",
    query: "",
    variables: "",
  };
}

export function defaultAuth(): AuthConfig {
  return { type: "none", addTo: "header" };
}

export function defaultRequest(collectionId?: string | null): RequestDoc {
  return {
    id: "",
    collectionId: collectionId ?? null,
    folderId: null,
    name: "新建请求",
    method: "GET",
    url: "https://httpbin.org/get",
    params: [],
    headers: [],
    body: emptyBody(),
    auth: defaultAuth(),
    scripts: { preRequest: "", tests: "", enabled: true },
    settings: { ...DEFAULT_REQUEST_SETTINGS },
  };
}

export function enabledPairs(pairs: KeyValue[] | undefined): KeyValue[] {
  return (pairs ?? []).filter((item) => item.enabled !== false && item.key.trim().length > 0);
}

export function enabledForm(fields: FormField[] | undefined): FormField[] {
  return (fields ?? []).filter((item) => item.enabled !== false && item.key.trim().length > 0);
}

export function collectVariables(
  collection: Collection | undefined,
  environment: Environment | undefined,
  globals: unknown,
  runtime: Record<string, string> = {},
): VariableScopes {
  const globalMap: Record<string, string> = {};
  if (Array.isArray(globals)) {
    for (const item of globals as KeyValue[]) {
      if (item.enabled !== false && item.key) globalMap[item.key] = item.value;
    }
  } else if (globals && typeof globals === "object") {
    for (const [key, value] of Object.entries(globals as Record<string, unknown>)) {
      globalMap[key] = String(value ?? "");
    }
  }
  const envMap: Record<string, string> = {};
  for (const item of environment?.variables ?? []) {
    if (item.enabled !== false && item.key) envMap[item.key] = item.value;
  }
  const collectionMap: Record<string, string> = {};
  for (const item of collection?.variables ?? []) {
    if (item.enabled !== false && item.key) collectionMap[item.key] = item.value;
  }
  return { runtime, env: envMap, collection: collectionMap, globals: globalMap };
}

export function appendQueryParams(url: string, params: KeyValue[], scopes: VariableScopes): string {
  const enabled = enabledPairs(params);
  if (enabled.length === 0) return url;
  const hashIndex = url.indexOf("#");
  const hash = hashIndex >= 0 ? url.slice(hashIndex) : "";
  const withoutHash = hashIndex >= 0 ? url.slice(0, hashIndex) : url;
  const separator = withoutHash.includes("?") ? (withoutHash.endsWith("?") || withoutHash.endsWith("&") ? "" : "&") : "?";
  const query = enabled
    .map((item) => {
      const key = resolveVariables(item.key, scopes);
      const value = resolveVariables(item.value, scopes);
      return `${encodeURIComponent(key)}=${encodeURIComponent(value)}`;
    })
    .join("&");
  return `${withoutHash}${separator}${query}${hash}`;
}

function applyAuth(
  auth: AuthConfig | undefined,
  headers: KeyValue[],
  url: string,
  scopes: VariableScopes,
): { headers: KeyValue[]; url: string } {
  if (!auth || auth.type === "none") return { headers, url };
  const next = [...headers];
  const addHeader = (key: string, value: string) => {
    const existing = next.find((item) => item.key.toLowerCase() === key.toLowerCase());
    if (existing) {
      existing.value = value;
      existing.enabled = true;
    } else {
      next.push({ key, value, enabled: true });
    }
  };
  if (auth.type === "basic") {
    const username = resolveVariables(auth.username ?? "", scopes);
    const password = resolveVariables(auth.password ?? "", scopes);
    const encoded = bytesToBase64(new TextEncoder().encode(`${username}:${password}`));
    addHeader("Authorization", `Basic ${encoded}`);
  } else if (auth.type === "bearer") {
    addHeader("Authorization", `Bearer ${resolveVariables(auth.token ?? "", scopes)}`);
  } else if (auth.type === "apikey") {
    const key = resolveVariables(auth.key ?? "", scopes);
    const value = resolveVariables(auth.value ?? "", scopes);
    if (key) {
      if (auth.addTo === "query") {
        const separator = url.includes("?") ? "&" : "?";
        url = `${url}${separator}${encodeURIComponent(key)}=${encodeURIComponent(value)}`;
      } else {
        addHeader(key, value);
      }
    }
  }
  return { headers: next, url };
}

function contentHeader(headers: KeyValue[], contentType: string): KeyValue[] {
  if (!contentType) return headers;
  if (headers.some((item) => item.enabled && item.key.toLowerCase() === "content-type")) return headers;
  return [...headers, { key: "Content-Type", value: contentType, enabled: true }];
}

function buildBody(
  request: RequestDoc,
  scopes: VariableScopes,
  headers: KeyValue[],
): { body: RequestDoc["body"]; headers: KeyValue[] } {
  const body = request.body ?? emptyBody();
  const next = [...headers];
  if (body.mode === "none") return { body: { ...emptyBody(), mode: "none" }, headers: next };
  if (body.mode === "raw") {
    const contentType = resolveVariables(body.contentType || "text/plain", scopes);
    return {
      body: { ...body, content: resolveVariables(body.content, scopes), contentType },
      headers: contentHeader(next, contentType),
    };
  }
  if (body.mode === "json") {
    return {
      body: { ...body, content: resolveVariables(body.content, scopes), contentType: "application/json" },
      headers: contentHeader(next, "application/json"),
    };
  }
  if (body.mode === "xml") {
    return {
      body: { ...body, content: resolveVariables(body.content, scopes), contentType: "application/xml" },
      headers: contentHeader(next, "application/xml"),
    };
  }
  if (body.mode === "html") {
    return {
      body: { ...body, content: resolveVariables(body.content, scopes), contentType: "text/html" },
      headers: contentHeader(next, "text/html"),
    };
  }
  if (body.mode === "urlencoded") {
    return {
      body: {
        ...body,
        contentType: "application/x-www-form-urlencoded",
        fields: (body.fields ?? []).map((item) => ({
          ...item,
          key: resolveVariables(item.key, scopes),
          value: resolveVariables(item.value, scopes),
        })),
      },
      headers: contentHeader(next, "application/x-www-form-urlencoded"),
    };
  }
  if (body.mode === "formdata") {
    return {
      body: {
        ...body,
        form: (body.form ?? []).map((item) => ({
          ...item,
          key: resolveVariables(item.key, scopes),
          value: resolveVariables(item.value, scopes),
          fileName: item.fileName ? resolveVariables(item.fileName, scopes) : undefined,
        })),
      },
      headers: next,
    };
  }
  if (body.mode === "binary") {
    return {
      body: { ...body, path: resolveVariables(body.path, scopes) },
      headers: contentHeader(next, body.contentType || "application/octet-stream"),
    };
  }
  if (body.mode === "graphql") {
    const rawVariables = resolveVariables(body.variables ?? "", scopes).trim();
    let variables: unknown = {};
    if (rawVariables) {
      try {
        variables = JSON.parse(rawVariables);
      } catch (error) {
        throw new Error(`GraphQL Variables 不是有效 JSON: ${error instanceof Error ? error.message : String(error)}`);
      }
    }
    const payload = JSON.stringify({ query: resolveVariables(body.query ?? "", scopes), variables });
    return {
      body: { ...body, content: payload, query: "", variables: "", contentType: "application/json" },
      headers: contentHeader(next, "application/json"),
    };
  }
  return { body, headers: next };
}

export function buildSendArgs(
  request: RequestDoc,
  options: {
    collection?: Collection;
    environment?: Environment;
    globals?: unknown;
    globalSettings?: SettingsMap;
    runtime?: Record<string, string>;
    saveHistory?: boolean;
  } = {},
): SendArgs {
  const scopes = collectVariables(options.collection, options.environment, options.globals, options.runtime);
  let baseUrl = appendQueryParams(resolveVariables(request.url, scopes), request.params, scopes);
  let headers: KeyValue[] = enabledPairs(request.headers).map((item) => ({
    ...item,
    key: resolveVariables(item.key, scopes),
    value: resolveVariables(item.value, scopes),
  }));
  const authResult = applyAuth(request.auth, headers, baseUrl, scopes);
  headers = authResult.headers;
  baseUrl = authResult.url;
  const built = buildBody(request, scopes, headers);
  headers = built.headers;
  const settings = {
    ...DEFAULT_REQUEST_SETTINGS,
    ...request.settings,
  };
  const network = (options.globalSettings?.network ?? {}) as Record<string, unknown>;
  if (network.proxy && !settings.proxy) settings.proxy = String(network.proxy);
  if (network.proxyUsername && !settings.proxyUsername) settings.proxyUsername = String(network.proxyUsername);
  if (network.proxyPassword && !settings.proxyPassword) settings.proxyPassword = String(network.proxyPassword);
  if (typeof network.followRedirects === "boolean" && request.settings?.followRedirects === undefined) {
    settings.followRedirects = network.followRedirects;
  }
  if (typeof network.verifyTls === "boolean" && request.settings?.verifyTls === undefined) {
    settings.verifyTls = network.verifyTls;
  }
  const snapshot: RequestDoc = {
    ...request,
    url: baseUrl,
    params: [],
    headers: headers.map((item) => ({ ...item })),
    body: built.body,
  };
  const envVars: Record<string, string> = {};
  for (const item of options.environment?.variables ?? []) {
    if (item.enabled !== false && item.key) envVars[item.key] = item.value;
  }
  const collectionVars: Record<string, string> = {};
  for (const item of options.collection?.variables ?? []) {
    if (item.enabled !== false && item.key) collectionVars[item.key] = item.value;
  }
  const globalVars: Record<string, string> = {};
  if (Array.isArray(options.globals)) {
    for (const item of options.globals as KeyValue[]) {
      if (item.enabled !== false && item.key) globalVars[item.key] = item.value;
    }
  } else if (options.globals && typeof options.globals === "object") {
    for (const [key, value] of Object.entries(options.globals as Record<string, unknown>)) {
      globalVars[key] = String(value ?? "");
    }
  }
  return {
    id: request.id,
    method: request.method,
    url: baseUrl,
    headers: headers.map((item) => ({ key: item.key, value: item.value })),
    body: {
      mode: built.body.mode,
      content: built.body.content,
      contentType: built.body.contentType,
      language: built.body.language,
      fields: built.body.fields,
      form: built.body.form,
      path: built.body.path,
      query: built.body.query,
      variables: built.body.variables,
    },
    options: settings,
    scripts: request.scripts,
    variables: options.runtime ?? {},
    envVars,
    collectionVars,
    globalVars,
    environmentId: options.environment?.id ?? null,
    requestSnapshot: snapshot,
    saveHistory: options.saveHistory ?? true,
    historyDetailLevel:
      options.globalSettings?.historyDetailLevel === "metadata" ? "metadata" : "redacted",
  };
}

export function resolvedPreview(request: RequestDoc, scopes: VariableScopes): {
  url: string;
  headers: KeyValue[];
  body: string;
} {
  const url = appendQueryParams(resolveVariables(request.url, scopes), request.params, scopes);
  let headers = enabledPairs(request.headers).map((item) => ({
    ...item,
    key: resolveVariables(item.key, scopes),
    value: resolveVariables(item.value, scopes),
  }));
  const auth = applyAuth(request.auth, headers, url, scopes);
  headers = auth.headers;
  const body = buildBody(request, scopes, headers);
  return {
    url: auth.url,
    headers: body.headers,
    body: body.body.content || "",
  };
}
