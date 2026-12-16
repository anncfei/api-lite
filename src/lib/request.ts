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
import { resolveVariables, resolveVariablesWithMeta, type VariableScopes } from "./variables";
import { scrubSecrets, MIN_SECRET_SCRUB_LEN } from "./secrets";

const REDACTED = "[REDACTED]";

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
  runtimeSecrets: Record<string, boolean> = {},
): VariableScopes {
  const globalMap: Record<string, string> = {};
  const secret: Record<string, boolean> = {};
  if (Array.isArray(globals)) {
    for (const item of globals as KeyValue[]) {
      if (item.enabled !== false && item.key) {
        globalMap[item.key] = item.value;
        secret[item.key] = item.secret === true;
      }
    }
  } else if (globals && typeof globals === "object") {
    for (const [key, value] of Object.entries(globals as Record<string, unknown>)) {
      globalMap[key] = String(value ?? "");
      secret[key] = false;
    }
  }
  const collectionMap: Record<string, string> = {};
  for (const item of collection?.variables ?? []) {
    if (item.enabled !== false && item.key) {
      collectionMap[item.key] = item.value;
      secret[item.key] = item.secret === true;
    }
  }
  const envMap: Record<string, string> = {};
  for (const item of environment?.variables ?? []) {
    if (item.enabled !== false && item.key) {
      envMap[item.key] = item.value;
      secret[item.key] = item.secret === true;
    }
  }
  // Lowest to highest precedence: globals, collection, env, runtime.
  for (const key of Object.keys(runtime)) secret[key] = runtimeSecrets[key] === true;
  return { runtime, env: envMap, collection: collectionMap, globals: globalMap, secret };
}

function secretValuesFromScopes(scopes: VariableScopes): string[] {
  const values = new Set<string>();
  for (const [key, isSecret] of Object.entries(scopes.secret ?? {})) {
    if (!isSecret) continue;
    const value = scopes.runtime?.[key] ?? scopes.env?.[key] ?? scopes.collection?.[key] ?? scopes.globals?.[key] ?? "";
    if (value.length >= MIN_SECRET_SCRUB_LEN) values.add(value);
  }
  return [...values];
}

function authSecretValues(auth: AuthConfig | undefined, scopes: VariableScopes): string[] {
  if (!auth || auth.type === "none") return [];
  const values: string[] = [];
  if (auth.type === "basic") {
    const username = resolveVariables(auth.username ?? "", scopes);
    const password = resolveVariables(auth.password ?? "", scopes);
    if (password) values.push(password);
    const raw = `${username}:${password}`;
    if (raw && (username || password)) values.push(raw);
    values.push(bytesToBase64(new TextEncoder().encode(raw)));
  } else if (auth.type === "bearer") {
    const token = resolveVariables(auth.token ?? "", scopes);
    if (token) values.push(token);
  } else if (auth.type === "apikey") {
    const value = resolveVariables(auth.value ?? "", scopes);
    if (value) values.push(value);
  } else if (auth.type === "oauth2") {
    const secret = resolveVariables(auth.clientSecret ?? "", scopes);
    if (secret) values.push(secret);
  }
  return values;
}

function scrubValue(value: string | undefined | null, secrets: string[]): string | undefined {
  return scrubSecrets(value, secrets);
}

function appendQueryPair(url: string, key: string, value: string): string {
  const hashIndex = url.indexOf("#");
  const hash = hashIndex >= 0 ? url.slice(hashIndex) : "";
  const base = hashIndex >= 0 ? url.slice(0, hashIndex) : url;
  const separator = base.includes("?")
    ? base.endsWith("?") || base.endsWith("&")
      ? ""
      : "&"
    : "?";
  return `${base}${separator}${encodeURIComponent(key)}=${encodeURIComponent(value)}${hash}`;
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
        url = appendQueryPair(url, key, value);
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
    runtimeSecrets?: Record<string, boolean>;
    saveHistory?: boolean;
  } = {},
): SendArgs {
  const scopes = collectVariables(
    options.collection,
    options.environment,
    options.globals,
    options.runtime,
    options.runtimeSecrets,
  );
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
  const secretValues = [
    ...new Set([
      ...secretValuesFromScopes(scopes),
      ...authSecretValues(request.auth, scopes),
    ]),
  ].filter((value) => Array.from(value).length >= MIN_SECRET_SCRUB_LEN);
  const authHeaderKeyTainted =
    request.auth?.type === "apikey" &&
    request.auth.addTo !== "query" &&
    resolveVariablesWithMeta(request.auth.key ?? "", scopes).tainted;
  const authHeaderKey =
    request.auth?.type === "apikey" && request.auth.addTo !== "query"
      ? resolveVariables(request.auth.key ?? "", scopes).toLowerCase()
      : "";
  const authQueryTainted =
    request.auth?.type === "apikey" &&
    request.auth.addTo === "query" &&
    Boolean(resolveVariables(request.auth.key ?? "", scopes));
  const paramsTainted = enabledPairs(request.params).some(
    (item) => resolveVariablesWithMeta(item.key, scopes).tainted || resolveVariablesWithMeta(item.value, scopes).tainted,
  );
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
  const resolvedUrlMeta = resolveVariablesWithMeta(request.url, scopes);
  const urlHasSecret =
    resolvedUrlMeta.tainted ||
    paramsTainted ||
    authQueryTainted ||
    secretValues.some((value) => baseUrl.includes(value) || baseUrl.includes(encodeURIComponent(value)));
  const safeUrl = urlHasSecret ? REDACTED : scrubValue(baseUrl, secretValues) ?? REDACTED;
  const sensitiveHeader = /authorization|cookie|token|secret|api[-_]?key|signature|^sig$/i;
  const headerKeyTaint = new Map<string, boolean>();
  const headerValueTaint = new Map<string, boolean>();
  for (const item of enabledPairs(request.headers)) {
    const key = resolveVariables(item.key, scopes).toLowerCase();
    headerKeyTaint.set(key, Boolean(headerKeyTaint.get(key)) || resolveVariablesWithMeta(item.key, scopes).tainted);
    headerValueTaint.set(key, Boolean(headerValueTaint.get(key)) || resolveVariablesWithMeta(item.value, scopes).tainted);
  }
  const safeHeaders = headers.map((item) => {
    const lowerKey = item.key.toLowerCase();
    const keyTainted = headerKeyTaint.get(lowerKey) === true || (lowerKey === authHeaderKey && authHeaderKeyTainted);
    const valueTainted = headerValueTaint.get(lowerKey) === true;
    const tainted = keyTainted || valueTainted;
    const sensitive = sensitiveHeader.test(item.key) || lowerKey === authHeaderKey || tainted;
    return {
      key: keyTainted ? REDACTED : sensitive ? item.key : scrubValue(item.key, secretValues) ?? REDACTED,
      value:
        sensitive || secretValues.some((value) => item.value.includes(value) || item.value.includes(encodeURIComponent(value)))
          ? REDACTED
          : scrubValue(item.value, secretValues) ?? REDACTED,
      enabled: true,
    };
  });
  const bodyMeta = request.body ?? emptyBody();
  const bodyFieldTainted = (value: string | undefined): boolean => resolveVariablesWithMeta(value ?? "", scopes).tainted;
  const bodyTainted =
    bodyFieldTainted(bodyMeta.content) ||
    bodyFieldTainted(bodyMeta.query) ||
    bodyFieldTainted(bodyMeta.variables) ||
    bodyFieldTainted(bodyMeta.path);
  const safeBody = {
    ...built.body,
    content: bodyTainted
      ? REDACTED
      : scrubValue(built.body.content, secretValues) ?? "",
    query: bodyTainted ? REDACTED : scrubValue(built.body.query, secretValues) ?? "",
    variables: bodyTainted ? REDACTED : scrubValue(built.body.variables, secretValues) ?? "",
    path: bodyTainted ? REDACTED : scrubValue(built.body.path, secretValues) ?? "",
    fields: (built.body.fields ?? []).map((item) => ({
      ...item,
      key: bodyFieldTainted(item.key) ? REDACTED : scrubValue(item.key, secretValues) ?? "",
      value:
        bodyFieldTainted(item.key) ||
        bodyFieldTainted(item.value) ||
        secretValues.some((value) => item.value.includes(value) || item.value.includes(encodeURIComponent(value)))
          ? REDACTED
          : scrubValue(item.value, secretValues) ?? "",
    })),
    form: (built.body.form ?? []).map((item) => ({
      ...item,
      key: bodyFieldTainted(item.key) ? REDACTED : scrubValue(item.key, secretValues) ?? "",
      value:
        bodyFieldTainted(item.key) ||
        bodyFieldTainted(item.value) ||
        secretValues.some((value) => item.value.includes(value) || item.value.includes(encodeURIComponent(value)))
          ? REDACTED
          : scrubValue(item.value, secretValues) ?? "",
    })),
  };
  const safeRequest: RequestDoc = {
    ...request,
    url: safeUrl,
    params: [],
    headers: safeHeaders,
    body: safeBody,
    auth: defaultAuth(),
    scripts: { preRequest: "", tests: "", enabled: false },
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
    secretValues,
    safeRequest,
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
