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

describe("secret provenance and precedence", () => {
  const collection = (variables: Environment["variables"]) => ({
    id: "c1",
    name: "集合",
    variables,
    createdAt: "",
    updatedAt: "",
  });
  const envWith = (variables: Environment["variables"]): Environment => ({
    ...environment,
    variables,
  });

  it("uses env secret over a collection non-secret with the same name", () => {
    const result = buildSendArgs(
      makeRequest({
        url: "https://example.com/api?token={{token}}",
        headers: [{ key: "X-Note", value: "collection-public-value", enabled: true }],
      }),
      {
        environment: envWith([{ id: "e", key: "token", value: "env-secret-value", enabled: true, secret: true }]),
        collection: collection([
          { id: "c", key: "token", value: "collection-public-value", enabled: true, secret: false },
        ]),
      },
    );
    expect(result.url).toContain("env-secret-value");
    expect(result.safeRequest?.url).not.toContain("env-secret-value");
    expect(result.secretValues).toEqual(["env-secret-value"]);
    expect(result.safeRequest?.headers.find((item) => item.key === "X-Note")?.value).toBe("collection-public-value");
  });

  it("uses runtime secret over an env non-secret with the same name", () => {
    const result = buildSendArgs(makeRequest({ url: "https://example.com/api?token={{token}}" }), {
      environment: envWith([{ id: "e", key: "token", value: "env-public-value", enabled: true, secret: false }]),
      runtime: { token: "runtime-secret-value" },
      runtimeSecrets: { token: true },
    });
    expect(result.url).toContain("runtime-secret-value");
    expect(result.secretValues).toEqual(["runtime-secret-value"]);
    expect(result.safeRequest?.url).not.toContain("runtime-secret-value");
  });

  it("does not treat a shadowed global secret as effective", () => {
    const result = buildSendArgs(
      makeRequest({
        url: "https://example.com/api?token={{token}}",
        headers: [{ key: "X-Global", value: "global-secret-value", enabled: true }],
      }),
      {
        globals: [{ key: "token", value: "global-secret-value", enabled: true, secret: true }],
        collection: collection([
          { id: "c", key: "token", value: "collection-public-value", enabled: true, secret: false },
        ]),
      },
    );
    expect(result.url).toContain("collection-public-value");
    expect(result.secretValues).toEqual([]);
    expect(result.safeRequest?.url).toBe(result.url);
    expect(result.safeRequest?.headers.find((item) => item.key === "X-Global")?.value).toBe("global-secret-value");
  });

  it("redacts header keys and values that reference a secret, including auth keys", () => {
    const result = buildSendArgs(
      makeRequest({
        headers: [{ key: "X-{{token}}", value: "{{token}}", enabled: true }],
        auth: { type: "apikey", key: "{{token}}", value: "literal-value", addTo: "header" },
      }),
      {
        environment: envWith([{ id: "e", key: "token", value: "header-secret-value", enabled: true, secret: true }]),
      },
    );
    expect(result.safeRequest?.headers.every((item) => !item.key.includes("header-secret-value"))).toBe(true);
    expect(JSON.stringify(result.safeRequest)).not.toContain("header-secret-value");
  });

  it("handles short secret references through taint without value over-redaction", () => {
    const result = buildSendArgs(
      makeRequest({
        url: "https://example.com/api?x=1",
        headers: [{ key: "X-Short", value: "{{token}}", enabled: true }],
      }),
      {
        environment: envWith([{ id: "e", key: "token", value: "a", enabled: true, secret: true }]),
      },
    );
    expect(result.secretValues).toEqual([]);
    expect(result.safeRequest?.headers.find((item) => item.key.toLowerCase() === "x-short")?.value).toBe("[REDACTED]");
    expect(result.safeRequest?.url).toBe("https://example.com/api?x=1");
  });

  it("scrubs encoded secret variants from free-form request fields", () => {
    const secret = "tok en/值";
    const encoded = encodeURIComponent(secret);
    const base64 = btoa(unescape(encodeURIComponent(secret)));
    const result = buildSendArgs(
      makeRequest({
        url: "https://example.com/api",
        body: { ...emptyBody(), mode: "json", content: `{"a":"x","b":"${encoded}","c":"${base64}"}`, contentType: "application/json" },
      }),
      { environment: envWith([{ id: "e", key: "token", value: secret, enabled: true, secret: true }]) },
    );
    const serialized = JSON.stringify(result.safeRequest);
    expect(serialized).not.toContain(secret);
    expect(serialized).not.toContain(encoded);
    expect(serialized).not.toContain(base64);
  });
});
