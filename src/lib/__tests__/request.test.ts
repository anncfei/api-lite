import { describe, expect, it } from "vitest";
import { buildSendArgs, defaultRequest, DEFAULT_REQUEST_SETTINGS, emptyBody } from "../request";
import type { Environment, RequestDoc } from "../../types";

function makeRequest(overrides: Partial<RequestDoc> = {}): RequestDoc {
  const base = defaultRequest("c1");
  return {
    ...base,
    url: "https://example.com/api",
    ...overrides,
  };
}

const environment: Environment = {
  id: "e1",
  name: "测试",
  variables: [
    { id: "v1", key: "base", value: "https://api.test", enabled: true, secret: false },
    { id: "v2", key: "off", value: "disabled", enabled: false, secret: false },
  ],
  createdAt: "",
  updatedAt: "",
};

describe("buildSendArgs", () => {
  it("builds one GraphQL payload and clears legacy fields", () => {
    const request = makeRequest({
      method: "POST",
      body: {
        ...emptyBody(),
        mode: "graphql",
        content: "",
        contentType: "application/json",
        query: "query Q($id: ID!) { node(id: $id) { id } }",
        variables: '{"id":"42"}',
      },
    });
    const result = buildSendArgs(request, { environment });
    expect(result.body.mode).toBe("graphql");
    expect(result.body.content).toBe(
      JSON.stringify({
        query: "query Q($id: ID!) { node(id: $id) { id } }",
        variables: { id: "42" },
      }),
    );
    expect(result.body.query).toBe("");
    expect(result.body.variables).toBe("");
  });

  it("rejects invalid GraphQL variables", () => {
    const request = makeRequest({
      body: { ...emptyBody(), mode: "graphql", content: "", contentType: "application/json", query: "{ ok }", variables: "{oops" },
    });
    expect(() => buildSendArgs(request)).toThrow(/GraphQL Variables/);
  });

  it("keeps an explicit content type", () => {
    const request = makeRequest({
      method: "POST",
      headers: [
        { key: "Content-Type", value: "application/vnd.custom+json", enabled: true },
      ],
      body: { ...emptyBody(), mode: "json", content: '{"a":1}', contentType: "application/json" },
    });
    const result = buildSendArgs(request);
    const types = result.headers.filter((item) => item.key.toLowerCase() === "content-type");
    expect(types).toHaveLength(1);
    expect(types[0].value).toBe("application/vnd.custom+json");
  });

  it("excludes disabled environment and collection variables", () => {
    const request = makeRequest({ url: "{{base}}/x", body: { ...emptyBody(), mode: "none", content: "", contentType: "application/json" } });
    const result = buildSendArgs(request, {
      environment,
      collection: {
        id: "c1",
        name: "集合",
        variables: [{ id: "c", key: "token", value: "t", enabled: false, secret: false }],
        createdAt: "",
        updatedAt: "",
      },
    });
    expect(result.url).toBe("https://api.test/x");
    expect(result.envVars.off).toBeUndefined();
    expect(result.collectionVars.token).toBeUndefined();
  });

  it("uses ten redirects by default", () => {
    expect(DEFAULT_REQUEST_SETTINGS.maxRedirects).toBe(10);
    expect(defaultRequest().settings.maxRedirects).toBe(10);
  });

  it("adds basic authorization", () => {
    const request = makeRequest({
      auth: { type: "basic", username: "alice", password: "secret" },
    });
    const result = buildSendArgs(request);
    const header = result.headers.find((item) => item.key.toLowerCase() === "authorization");
    expect(header?.value).toBe(`Basic ${btoa("alice:secret")}`);
  });

  it("appends enabled query parameters", () => {
    const request = makeRequest({
      params: [
        { key: "a", value: "1", enabled: true },
        { key: "off", value: "2", enabled: false },
      ],
    });
    const result = buildSendArgs(request);
    expect(result.url).toBe("https://example.com/api?a=1");
  });

  it("defaults GraphQL variables to an empty object", () => {
    const request = makeRequest({
      body: { ...emptyBody(), mode: "graphql", content: "", contentType: "application/json", query: "{ ping }" },
    });
    const result = buildSendArgs(request);
    expect(JSON.parse(result.body.content ?? "")).toEqual({ query: "{ ping }", variables: {} });
  });

  it("keeps legacy key/value rows that lack the enabled flag", () => {
    const request = makeRequest({
      headers: [{ key: "X-Legacy", value: "1" } as never],
      params: [{ key: "legacy", value: "2" } as never],
    });
    const result = buildSendArgs(request);
    expect(result.headers.some((item) => item.key === "X-Legacy")).toBe(true);
    expect(result.url).toContain("legacy=2");
  });

  it("records the environment that seeded the request", () => {
    expect(buildSendArgs(makeRequest(), { environment }).environmentId).toBe("e1");
    expect(buildSendArgs(makeRequest()).environmentId).toBeNull();
  });

  it("uses redacted history by default and metadata when configured", () => {
    const redacted = buildSendArgs(makeRequest());
    expect(redacted.historyDetailLevel).toBe("redacted");
    const metadata = buildSendArgs(makeRequest(), { globalSettings: { historyDetailLevel: "metadata" } });
    expect(metadata.historyDetailLevel).toBe("metadata");
  });

  it("appends params to an existing query and keeps the fragment", () => {
    const request = makeRequest({
      url: "https://example.com/api?existing=1#section",
      params: [{ key: "added", value: "2", enabled: true }],
    });
    const result = buildSendArgs(request);
    expect(result.url).toBe("https://example.com/api?existing=1&added=2#section");
  });

  it("adds api key query auth without breaking the existing query", () => {
    const request = makeRequest({
      url: "https://example.com/api?x=1",
      auth: { type: "apikey", key: "api_key", value: "abc", addTo: "query" },
    });
    const result = buildSendArgs(request);
    expect(result.url).toBe("https://example.com/api?x=1&api_key=abc");
  });

  it("redacts a secret query value in the safe request snapshot", () => {
    const request = makeRequest({
      url: "https://example.com/api?token={{token}}",
    });
    const result = buildSendArgs(request, {
      environment: {
        ...environment,
        variables: [{ id: "v1", key: "token", value: "very-secret", enabled: true, secret: true }],
      },
    });
    expect(result.url).toContain("very-secret");
    expect(result.safeRequest?.url).not.toContain("very-secret");
    expect(result.secretValues).toContain("very-secret");
  });

  it("treats a runtime variable as secret when its tab flag says so", () => {
    const request = makeRequest({
      url: "https://example.com/api?token={{rt}}",
    });
    const result = buildSendArgs(request, {
      runtime: { rt: "runtime-secret" },
      runtimeSecrets: { rt: true },
    });
    expect(result.secretValues).toContain("runtime-secret");
    expect(result.safeRequest?.url).not.toContain("runtime-secret");
  });

  it("overrides an existing authorization header when auth is configured", () => {
    const request = makeRequest({
      headers: [
        { key: "authorization", value: "Bearer old", enabled: true },
        { key: "Accept", value: "application/json", enabled: true },
      ],
      auth: { type: "bearer", token: "new-token" },
    });
    const result = buildSendArgs(request);
    const auth = result.headers.filter((item) => item.key.toLowerCase() === "authorization");
    expect(auth).toHaveLength(1);
    expect(auth[0].value).toBe("Bearer new-token");
  });

  it("drops empty query rows and keeps disabled variables out of the scope", () => {
    const request = makeRequest({
      url: "{{disabled}}/x",
      params: [{ key: "", value: "skip", enabled: true }],
    });
    const result = buildSendArgs(request, { environment });
    expect(result.url).toBe("{{disabled}}/x");
  });
});
