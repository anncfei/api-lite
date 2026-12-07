import { describe, expect, it } from "vitest";
import { normalizeCurl, parseCurl } from "../curl";

describe("cURL parser", () => {
  it("parses method, headers, query and JSON body", () => {
    const { request, warnings } = parseCurl(
      `curl -X POST 'https://api.example.com/users?page=2' -H 'Content-Type: application/json' --data-raw '{"name":"ApiLite"}'`,
    );
    expect(warnings).toEqual([]);
    expect(request.method).toBe("POST");
    expect(request.url).toBe("https://api.example.com/users");
    expect(request.params).toHaveLength(1);
    expect(request.params[0]).toMatchObject({ key: "page", value: "2", enabled: true });
    expect(request.headers.some((header) => header.key === "Content-Type")).toBe(true);
    expect(request.body.mode).toBe("json");
    expect(request.body.content).toContain("ApiLite");
  });

  it("normalizes PowerShell backtick and cmd caret continuations", () => {
    expect(normalizeCurl("curl `\n  -X GET `\n  https://example.com")).toContain("https://example.com");
    expect(normalizeCurl("curl ^\r\n  -X GET ^\r\n  https://example.com")).toContain("https://example.com");
  });

  it("parses basic auth and urlencoded form", () => {
    const { request } = parseCurl("curl -u user:pass -d 'a=1' -d 'b=2' https://example.com/form");
    expect(request.method).toBe("POST");
    expect(request.auth).toMatchObject({ type: "basic", username: "user", password: "pass" });
    expect(request.body.mode).toBe("urlencoded");
    expect(request.body.fields).toHaveLength(2);
  });
});
