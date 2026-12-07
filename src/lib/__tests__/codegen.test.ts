import { describe, expect, it } from "vitest";
import { generateCode } from "../codegen";
import { defaultRequest } from "../request";

const request = {
  ...defaultRequest("collection-1"),
  name: "Create user",
  method: "POST",
  url: "https://api.example.com/users",
  headers: [{ id: "h1", key: "Content-Type", value: "application/json", enabled: true }],
  body: { ...defaultRequest("collection-1").body, mode: "json" as const, content: '{"name":"ApiLite"}' },
};

const scopes = {
  env: { baseUrl: "https://api.example.com" },
  collection: { token: "abc" },
};

describe("code generation", () => {
  it("emits cURL with method, header and body", () => {
    const code = generateCode("curl", request, scopes);
    expect(code).toContain("-X POST");
    expect(code).toContain("Content-Type: application/json");
    expect(code).toContain('{"name":"ApiLite"}');
  });

  it("emits JavaScript fetch with resolved variables", () => {
    const code = generateCode(
      "fetch",
      { ...request, url: "{{baseUrl}}/users", headers: [
        { id: "h1", key: "Authorization", value: "Bearer {{token}}", enabled: true },
      ] },
      scopes,
    );
    expect(code).toContain("https://api.example.com/users");
    expect(code).toContain("Bearer abc");
    expect(code).toContain("fetch(");
  });

  it("emits Python and Go snippets", () => {
    expect(generateCode("python", request, scopes)).toContain("requests.post");
    expect(generateCode("go", request, scopes)).toContain("http.NewRequest");
  });
});
