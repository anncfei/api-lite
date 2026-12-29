import { describe, expect, it } from "vitest";
import { defaultRequest } from "../request";
import { buildRunnerWorkspace, toRunnerRequest } from "../runnerWorkspace";
import type { Collection, Environment, RequestDoc } from "../../types";

const collection: Collection = {
  id: "col-1",
  name: "核心接口",
  variables: [
    { id: "v1", key: "baseUrl", value: "https://api.example.test", enabled: true },
    { id: "v2", key: "disabled", value: "hidden", enabled: false },
    { id: "v3", key: "", value: "ignored", enabled: true },
    { id: "v4", key: "apiKey", value: "collection-secret", enabled: true, secret: true },
  ],
};

const environment: Environment = {
  id: "env-1",
  name: "预发",
  variables: [
    { id: "e1", key: "tenant", value: "staging", enabled: true },
    { id: "e2", key: "token", value: "environment-secret", enabled: true, secret: true },
    { id: "e3", key: "unused", value: "x", enabled: false },
  ],
};

function request(overrides: Partial<RequestDoc> = {}): RequestDoc {
  return {
    ...defaultRequest("col-1"),
    id: "req-1",
    name: "查询订单",
    method: "POST",
    url: "{{baseUrl}}/orders",
    headers: [
      { id: "h1", key: "X-Trace", value: "abc", enabled: true },
      { id: "h2", key: "X-Off", value: "no", enabled: false },
      { id: "h3", key: "   ", value: "blank", enabled: true },
    ],
    auth: {
      type: "apikey",
      key: "X-Api-Key",
      value: "{{apiKey}}",
      addTo: "header",
      tokenUrl: "https://auth.example.test/token",
      clientId: "client",
      clientSecret: "client-secret",
      scope: "read",
      audience: "orders",
    },
    body: {
      mode: "form-data",
      content: "ignored content",
      contentType: "multipart/form-data",
      language: "json",
      fields: [
        { id: "f1", key: "note", value: "hello", enabled: true },
        { id: "f2", key: "off", value: "no", enabled: false },
      ],
      form: [
        { id: "m1", key: "title", value: "demo", enabled: true, kind: "text" },
        { id: "m2", key: "file", value: "", enabled: true, kind: "file", fileName: "report.txt" },
      ],
      path: "/tmp/import",
      query: "mutation AddOrder($id: ID!) { addOrder(id: $id) }",
      variables: "{\"id\":\"1\"}",
    },
    scripts: {
      enabled: false,
      preRequest: "console.log('pre')",
      tests: "expect(true).toBe(true)",
    },
    ...overrides,
  };
}

describe("runner workspace projection", () => {
  it("projects variables and requests while stripping editor-only metadata", () => {
    const workspace = buildRunnerWorkspace({
      collections: [collection],
      requests: [request(), { ...defaultRequest("col-2"), id: "req-other", name: "其他集合" }, { ...defaultRequest(null), id: "req-loose", name: "未归档" }],
      environments: [environment],
      settings: {
        globalVariables: [
          { id: "g1", key: "region", value: "cn", enabled: true },
          { id: "g2", key: "off", value: "x", enabled: false },
          { id: "g3", key: "globalSecret", value: "global-secret", enabled: true, secret: true },
          { id: "g4", key: "", value: "empty" },
        ],
        theme: "dark",
      },
    });

    expect(workspace.globals).toEqual([
      { key: "region", value: "cn", secret: false },
      { key: "globalSecret", value: "global-secret", secret: true },
    ]);
    expect(workspace.environments).toEqual([
      {
        id: "env-1",
        name: "预发",
        variables: [
          { key: "tenant", value: "staging", secret: false },
          { key: "token", value: "environment-secret", secret: true },
        ],
      },
    ]);
    expect(workspace.collections).toHaveLength(1);
    expect(workspace.collections[0].requests.map((item) => item.id)).toEqual(["req-1"]);

    const projected = workspace.collections[0].requests[0];
    expect(projected).toEqual({
      id: "req-1",
      name: "查询订单",
      method: "POST",
      url: "{{baseUrl}}/orders",
      headers: [{ key: "X-Trace", value: "abc" }],
      auth: {
        type: "apikey",
        key: "X-Api-Key",
        value: "{{apiKey}}",
        addTo: "header",
        tokenUrl: "https://auth.example.test/token",
        clientId: "client",
        clientSecret: "client-secret",
        scope: "read",
        audience: "orders",
      },
      body: {
        mode: "form-data",
        content: "ignored content",
        contentType: "multipart/form-data",
        language: "json",
        fields: [
          { key: "note", value: "hello", enabled: true },
          { key: "off", value: "no", enabled: false },
        ],
        form: [
          { key: "title", value: "demo", enabled: true, kind: "text" },
          { key: "file", value: "", enabled: true, kind: "file", fileName: "report.txt" },
        ],
        path: "/tmp/import",
        query: "mutation AddOrder($id: ID!) { addOrder(id: $id) }",
        variables: "{\"id\":\"1\"}",
      },
      cookies: [],
      scripts: { enabled: false, preRequest: "console.log('pre')", tests: "expect(true).toBe(true)" },
    });
    expect(projected).not.toHaveProperty("collectionId");
    expect(projected.headers[0]).not.toHaveProperty("id");
  });

  it("normalizes missing optional values and limits requests to their collection", () => {
    const minimal = {
      ...defaultRequest("col-1"),
      id: "req-min",
      name: "最小请求",
      headers: [{ key: "X-A", value: "1", enabled: true }],
      auth: { type: "none" },
      body: { mode: "none", content: "", contentType: "", language: "", fields: [], form: [], path: "", query: "", variables: "" },
      scripts: { enabled: true, preRequest: "", tests: "" },
    } satisfies RequestDoc;
    const projected = toRunnerRequest(minimal);
    expect(projected.headers).toEqual([{ key: "X-A", value: "1" }]);
    expect(projected.auth).toEqual({ type: "none" });
    expect(projected.scripts).toEqual({ enabled: true, preRequest: "", tests: "" });

    const workspace = buildRunnerWorkspace({
      collections: [{ id: "col-empty", name: "空集合" }, collection],
      requests: [
        { ...minimal, collectionId: "col-empty" },
        { ...minimal, id: "req-two", collectionId: "col-1" },
      ],
      environments: [{ id: "env-empty", name: "空环境", variables: [] }],
      settings: {},
    });
    expect(workspace.globals).toEqual([]);
    expect(workspace.collections.map((item) => item.requests.map((entry) => entry.id))).toEqual([["req-min"], ["req-two"]]);
    expect(workspace.collections[0].variables).toEqual([]);
    expect(workspace.environments[0].variables).toEqual([]);
  });
});
