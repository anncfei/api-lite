import type {
  AuthConfig,
  Collection,
  FormField,
  KeyValue,
  RequestDoc,
} from "../types";
import { defaultRequest, emptyBody } from "./request";
import { uid } from "./utils";

export interface PostmanParseResult {
  collection: Collection;
  requests: RequestDoc[];
  warnings: string[];
}

interface PostmanItem {
  name?: string;
  item?: PostmanItem[];
  request?: PostmanRequest | string;
  event?: PostmanEvent[];
}

interface PostmanRequest {
  method?: string;
  header?: Array<{ key?: string; value?: string; disabled?: boolean }>;
  url?: string | PostmanUrl;
  body?: PostmanBody;
  auth?: PostmanAuth;
  description?: string;
}

interface PostmanUrl {
  raw?: string;
  protocol?: string;
  host?: string[] | string;
  path?: string[] | string;
  query?: Array<{ key?: string; value?: string; disabled?: boolean }>;
  variable?: Array<{ key?: string; value?: string }>;
}

interface PostmanBody {
  mode?: string;
  raw?: string;
  urlencoded?: Array<{ key?: string; value?: string; disabled?: boolean }>;
  formdata?: Array<{
    key?: string;
    value?: string;
    src?: string | string[];
    type?: string;
    disabled?: boolean;
    contentType?: string;
  }>;
  graphql?: { query?: string; variables?: string };
  file?: { src?: string };
  options?: { raw?: { language?: string } };
}

interface PostmanAuth {
  type?: string;
  basic?: Array<{ key?: string; value?: string }>;
  bearer?: Array<{ key?: string; value?: string }>;
  apikey?: Array<{ key?: string; value?: string }>;
  oauth2?: Array<{ key?: string; value?: string }>;
}

interface PostmanEvent {
  listen?: string;
  script?: { exec?: string[] | string; type?: string };
}

function authFromPostman(auth: PostmanAuth | undefined): AuthConfig {
  if (!auth?.type || auth.type === "noauth") return { type: "none" };
  const pairs = (list?: Array<{ key?: string; value?: string }>) => {
    const map: Record<string, string> = {};
    for (const item of list ?? []) if (item.key) map[item.key] = item.value ?? "";
    return map;
  };
  if (auth.type === "basic") {
    const values = pairs(auth.basic);
    return { type: "basic", username: values.username ?? "", password: values.password ?? "" };
  }
  if (auth.type === "bearer") {
    const values = pairs(auth.bearer);
    return { type: "bearer", token: values.token ?? "" };
  }
  if (auth.type === "apikey") {
    const values = pairs(auth.apikey);
    return {
      type: "apikey",
      key: values.key ?? "",
      value: values.value ?? "",
      addTo: values.in === "query" ? "query" : "header",
    };
  }
  if (auth.type === "oauth2") {
    const values = pairs(auth.oauth2);
    return {
      type: "oauth2",
      tokenUrl: values.accessTokenUrl ?? "",
      clientId: values.clientId ?? "",
      clientSecret: values.clientSecret ?? "",
      scope: values.scope ?? "",
    };
  }
  return { type: "none" };
}

function urlFromPostman(url: PostmanUrl | string | undefined): { raw: string; params: KeyValue[] } {
  if (!url) return { raw: "", params: [] };
  if (typeof url === "string") {
    const index = url.indexOf("?");
    if (index < 0) return { raw: url, params: [] };
    const params = new URLSearchParams(url.slice(index + 1));
    return {
      raw: url.slice(0, index),
      params: [...params.entries()].map(([key, value]) => ({ key, value, enabled: true })),
    };
  }
  let raw = url.raw ?? "";
  if (!raw) {
    const protocol = url.protocol ? `${url.protocol}://` : "";
    const host = Array.isArray(url.host) ? url.host.join(".") : url.host ?? "";
    const path = Array.isArray(url.path) ? url.path.join("/") : url.path ?? "";
    raw = `${protocol}${host}${path ? `/${path.replace(/^\//, "")}` : ""}`;
  }
  const params: KeyValue[] = (url.query ?? [])
    .filter((item) => item.key && !item.disabled)
    .map((item) => ({ key: item.key ?? "", value: item.value ?? "", enabled: true }));
  const rawIndex = raw.indexOf("?");
  return { raw: rawIndex >= 0 ? raw.slice(0, rawIndex) : raw, params };
}

function scriptsFromEvents(events: PostmanEvent[] | undefined): { preRequest: string; tests: string } {
  const result = { preRequest: "", tests: "" };
  for (const event of events ?? []) {
    const code = Array.isArray(event.script?.exec) ? event.script.exec.join("\n") : event.script?.exec ?? "";
    if (event.listen === "prerequest") result.preRequest = code;
    if (event.listen === "test") result.tests = code;
  }
  return result;
}

function parseRequest(
  item: PostmanItem,
  collectionId: string,
  folderId: string | null,
  collectionAuth: AuthConfig,
  warnings: string[],
): RequestDoc | null {
  const source = item.request;
  if (!source) return null;
  const request = defaultRequest(collectionId);
  request.folderId = folderId;
  request.name = item.name || "未命名请求";
  if (typeof source === "string") {
    request.url = source;
    return request;
  }
  request.method = (source.method ?? "GET").toUpperCase();
  const url = urlFromPostman(source.url);
  request.url = url.raw;
  request.params = url.params;
  request.headers = (source.header ?? [])
    .filter((item) => item.key)
    .map((item) => ({
      key: item.key ?? "",
      value: item.value ?? "",
      enabled: !item.disabled,
    }));
  const scripts = scriptsFromEvents(item.event);
  request.scripts = { preRequest: scripts.preRequest, tests: scripts.tests, enabled: true };
  request.auth = source.auth ? authFromPostman(source.auth) : { ...collectionAuth };
  const body = source.body;
  if (body) {
    if (body.mode === "raw") {
      const language = body.options?.raw?.language ?? "text";
      request.body = {
        ...emptyBody(),
        mode: language === "json" ? "json" : language === "xml" ? "xml" : language === "html" ? "html" : "raw",
        content: body.raw ?? "",
        contentType:
          language === "json"
            ? "application/json"
            : language === "xml"
              ? "application/xml"
              : language === "html"
                ? "text/html"
                : "text/plain",
        language,
      };
    } else if (body.mode === "urlencoded") {
      request.body = {
        ...emptyBody(),
        mode: "urlencoded",
        fields: (body.urlencoded ?? [])
          .filter((item) => item.key)
          .map((item) => ({
            key: item.key ?? "",
            value: item.value ?? "",
            enabled: !item.disabled,
          })),
        contentType: "application/x-www-form-urlencoded",
      };
    } else if (body.mode === "formdata") {
      const form: FormField[] = (body.formdata ?? [])
        .filter((item) => item.key)
        .map((item) => {
          const src = Array.isArray(item.src) ? item.src[0] : item.src;
          return {
            key: item.key ?? "",
            value: item.value ?? "",
            enabled: !item.disabled,
            kind: item.type === "file" ? "file" : "text",
            fileName: src,
          } as FormField;
        });
      request.body = { ...emptyBody(), mode: "formdata", form, contentType: "multipart/form-data" };
    } else if (body.mode === "graphql") {
      request.body = {
        ...emptyBody(),
        mode: "graphql",
        query: body.graphql?.query ?? "",
        variables: body.graphql?.variables ?? "",
        contentType: "application/json",
      };
    } else if (body.mode === "file") {
      request.body = {
        ...emptyBody(),
        mode: "binary",
        path: body.file?.src ?? "",
        contentType: "application/octet-stream",
      };
    } else {
      warnings.push(`请求 ${request.name} 的 body 模式 ${body.mode ?? "未知"} 未完全支持`);
    }
  }
  return request;
}

export function parsePostman(input: string | unknown): PostmanParseResult {
  let data: { info?: { name?: string; schema?: string }; item?: PostmanItem[]; variable?: Array<{ key?: string; value?: string; disabled?: boolean }>; auth?: PostmanAuth };
  try {
    data = typeof input === "string" ? JSON.parse(input) : (input as typeof data);
  } catch (error) {
    throw new Error(`Postman JSON 解析失败：${error instanceof Error ? error.message : String(error)}`);
  }
  if (!data?.info || !Array.isArray(data.item)) throw new Error("不是有效的 Postman Collection v2.1：缺少 info/item");
  const warnings: string[] = [];
  const collectionId = uid("col");
  const collection: Collection = {
    id: collectionId,
    name: data.info.name || "导入的集合",
    description: "",
    variables: (data.variable ?? [])
      .filter((item) => item.key)
      .map((item) => ({
        key: item.key ?? "",
        value: item.value ?? "",
        enabled: !item.disabled,
        secret: false,
      })),
    auth: authFromPostman(data.auth),
    folders: [],
  };
  const requests: RequestDoc[] = [];
  const walk = (items: PostmanItem[], folderId: string | null, prefix: string) => {
    for (const item of items) {
      if (Array.isArray(item.item)) {
        const folder = {
          id: uid("folder"),
          name: prefix ? `${prefix} / ${item.name ?? "文件夹"}` : item.name ?? "文件夹",
        };
        collection.folders?.push(folder);
        walk(item.item, folder.id, folder.name);
      } else if (item.request) {
        const parsed = parseRequest(item, collectionId, folderId, collection.auth ?? { type: "none" }, warnings);
        if (parsed) requests.push(parsed);
      }
    }
  };
  walk(data.item, null, "");
  if (requests.length === 0) warnings.push("集合中没有可导入的请求");
  return { collection, requests, warnings };
}

export function toPostmanCollection(collection: Collection, requests: RequestDoc[]): Record<string, unknown> {
  const byFolder = new Map<string, RequestDoc[]>();
  const root: RequestDoc[] = [];
  const folderNames = new Map((collection.folders ?? []).map((folder) => [folder.id, folder.name]));
  for (const request of requests) {
    if (request.folderId && folderNames.has(request.folderId)) {
      const list = byFolder.get(request.folderId) ?? [];
      list.push(request);
      byFolder.set(request.folderId, list);
    } else {
      root.push(request);
    }
  }
  const requestToItem = (request: RequestDoc) => ({
    name: request.name,
    request: {
      method: request.method,
      header: (request.headers ?? [])
        .filter((item) => item.enabled)
        .map((item) => ({ key: item.key, value: item.value })),
      url: {
        raw: request.url,
        query: (request.params ?? [])
          .filter((item) => item.enabled)
          .map((item) => ({ key: item.key, value: item.value })),
      },
      body: request.body?.mode && request.body.mode !== "none" ? {
        mode: request.body.mode === "json" ? "raw" : request.body.mode === "formdata" ? "formdata" : request.body.mode,
        raw: request.body.content,
        options: { raw: { language: request.body.language || "json" } },
        urlencoded: request.body.mode === "urlencoded"
          ? request.body.fields.map((item) => ({ key: item.key, value: item.value }))
          : undefined,
        formdata: request.body.mode === "formdata"
          ? request.body.form.map((item) => ({ key: item.key, value: item.value, type: item.kind }))
          : undefined,
      } : undefined,
      auth: request.auth?.type === "none" ? { type: "noauth" } : undefined,
    },
    event: [
      ...(request.scripts?.preRequest
        ? [{ listen: "prerequest", script: { exec: request.scripts.preRequest.split("\n"), type: "text/javascript" } }]
        : []),
      ...(request.scripts?.tests
        ? [{ listen: "test", script: { exec: request.scripts.tests.split("\n"), type: "text/javascript" } }]
        : []),
    ],
  });
  const items: unknown[] = [...root.map(requestToItem)];
  for (const folder of collection.folders ?? []) {
    const folderRequests = byFolder.get(folder.id) ?? [];
    items.push({
      name: folder.name,
      item: folderRequests.map(requestToItem),
    });
  }
  return {
    info: {
      name: collection.name,
      schema: "https://schema.getpostman.com/json/collection/v2.1.0/collection.json",
    },
    item: items,
    variable: (collection.variables ?? []).map((item) => ({
      key: item.key,
      value: item.value,
      type: "string",
    })),
  };
}
