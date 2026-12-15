import { describe, expect, it } from "vitest";
import {
  resolveVariables,
  resolveVariablesWithMeta,
  variableMap,
  type VariableScopes,
} from "../variables";

const scopes: VariableScopes = {
  runtime: { a: "runtime", r: "only-runtime" },
  env: { a: "env", b: "env", e: "only-env" },
  collection: { b: "collection", c: "collection" },
  globals: { c: "global", d: "global" },
};

describe("variable resolution", () => {
  it("uses runtime > env > collection > global priority", () => {
    expect(variableMap(scopes)).toMatchObject({
      a: "runtime",
      b: "env",
      c: "collection",
      d: "global",
      e: "only-env",
      r: "only-runtime",
    });
  });

  it("resolves recursively and keeps unknown variables", () => {
    expect(resolveVariables("{{a}}/{{b}}/{{c}}/{{d}}/{{missing}}", scopes)).toBe(
      "runtime/env/collection/global/{{missing}}",
    );
    expect(
      resolveVariables("{{outer}}", {
        runtime: { outer: "{{inner}}", inner: "ok" },
      }),
    ).toBe("ok");
  });

  it("expands dynamic variables", () => {
    const uuid = resolveVariables("{{$randomUUID}}", {});
    expect(uuid).toMatch(/^[0-9a-f-]{36}$/);
    expect(resolveVariables("{{$timestamp}}", {})).toMatch(/^\d{10}$/);
    expect(["true", "false"]).toContain(resolveVariables("{{$randomBoolean}}", {}));
  });

  it("detects cycles without hanging", () => {
    const result = resolveVariables("{{a}}", { runtime: { a: "{{b}}", b: "{{a}}" } });
    expect(result).toContain("{{");
  });

  it("marks output as tainted when a referenced variable is secret", () => {
    const result = resolveVariablesWithMeta("token={{token}}", {
      runtime: { token: "value" },
      secret: { token: true },
    });
    expect(result.value).toBe("token=value");
    expect(result.tainted).toBe(true);
    expect(resolveVariablesWithMeta("plain", { runtime: { plain: "value" } }).tainted).toBe(false);
  });

  it("propagates taint through nested references", () => {
    const result = resolveVariablesWithMeta("{{outer}}", {
      runtime: { outer: "prefix-{{inner}}", inner: "secret-value" },
      secret: { inner: true },
    });
    expect(result.value).toBe("prefix-secret-value");
    expect(result.tainted).toBe(true);
  });
});
