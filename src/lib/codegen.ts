import type { RequestDoc } from "../types";
import { resolvedPreview } from "./request";
import type { VariableScopes } from "./variables";

export type CodeLanguage = "curl" | "curl-pwsh" | "fetch" | "python" | "go";

export const codeLanguageLabels: Record<CodeLanguage, string> = {
  curl: "cURL (bash)",
  "curl-pwsh": "cURL (PowerShell)",
  fetch: "JavaScript fetch",
  python: "Python requests",
  go: "Go net/http",
};

function shellQuote(value: string, powershell = false): string {
  if (powershell) {
    if (!/[\s'"]/.test(value)) return value;
    return `'${value.replace(/'/g, "''")}'`;
  }
  if (!/[\s'"]/.test(value)) return value;
  return `'${value.replace(/'/g, "'\\''")}'`;
}

function curlCommand(request: RequestDoc, scopes: VariableScopes, powershell: boolean): string {
  const preview = resolvedPreview(request, scopes);
  const pairs: Array<[string, string]> = [];
  if (request.method !== "GET") pairs.push(["-X", request.method]);
  for (const header of preview.headers.filter((item) => item.enabled)) {
    pairs.push(["-H", shellQuote(`${header.key}: ${header.value}`, powershell)]);
  }
  const body = preview.body;
  if (request.body?.mode === "formdata") {
    for (const field of request.body.form ?? []) {
      if (!field.enabled) continue;
      const value = field.kind === "file" ? `@${field.value}` : field.value;
      pairs.push(["-F", shellQuote(`${field.key}=${value}`, powershell)]);
    }
  } else if (request.body?.mode === "binary") {
    pairs.push(["--data-binary", shellQuote(`@${request.body.path}`, powershell)]);
  } else if (body) {
    pairs.push(["--data-raw", shellQuote(body, powershell)]);
  }
  const lines = [powershell ? "curl.exe" : "curl"];
  for (const [flag, value] of pairs) lines.push(`  ${flag} ${value}`);
  lines.push(`  ${shellQuote(preview.url, powershell)}`);
  return lines.join(powershell ? " `\n" : " \\\n");
}

function fetchCode(request: RequestDoc, scopes: VariableScopes): string {
  const preview = resolvedPreview(request, scopes);
  const headers = Object.fromEntries(preview.headers.filter((item) => item.enabled).map((item) => [item.key, item.value]));
  const lines = [
    `const response = await fetch(${JSON.stringify(preview.url)}, {`,
    `  method: ${JSON.stringify(request.method)},`,
    `  headers: ${JSON.stringify(headers, null, 2).replace(/\n/g, "\n  ")},`,
  ];
  if (preview.body && request.method !== "GET" && request.method !== "HEAD") {
    lines.push(`  body: ${JSON.stringify(preview.body)},`);
  }
  lines.push("});", "", "const text = await response.text();", "console.log(response.status, text);");
  return lines.join("\n");
}

function pythonCode(request: RequestDoc, scopes: VariableScopes): string {
  const preview = resolvedPreview(request, scopes);
  const lines = ["import requests", "", `url = ${JSON.stringify(preview.url)}`, `headers = ${JSON.stringify(Object.fromEntries(preview.headers.filter((item) => item.enabled).map((item) => [item.key, item.value])), null, 2)}`];
  if (request.body?.mode === "formdata") {
    lines.push("files = {");
    for (const field of request.body.form ?? []) {
      if (!field.enabled) continue;
      lines.push(`    ${JSON.stringify(field.key)}: ${field.kind === "file" ? `open(${JSON.stringify(field.value)}, "rb")` : JSON.stringify(field.value)},`);
    }
    lines.push("}");
    lines.push(`response = requests.${request.method.toLowerCase()}(url, headers=headers, files=files)`);
  } else {
    if (preview.body) lines.push(`data = ${JSON.stringify(preview.body)}`);
    lines.push(`response = requests.${request.method.toLowerCase()}(url, headers=headers${preview.body ? ", data=data" : ""})`);
  }
  lines.push("", "print(response.status_code)", "print(response.text)");
  return lines.join("\n");
}

function goCode(request: RequestDoc, scopes: VariableScopes): string {
  const preview = resolvedPreview(request, scopes);
  const lines = [
    "package main",
    "",
    'import ("fmt"; "io"; "net/http"; "strings")',
    "",
    "func main() {",
    `  url := ${JSON.stringify(preview.url)}`,
    `  var body io.Reader${preview.body ? ` = strings.NewReader(${JSON.stringify(preview.body)})` : ""}`,
    `  req, err := http.NewRequest(${JSON.stringify(request.method)}, url, body)`,
    "  if err != nil { panic(err) }",
  ];
  for (const header of preview.headers.filter((item) => item.enabled)) {
    lines.push(`  req.Header.Set(${JSON.stringify(header.key)}, ${JSON.stringify(header.value)})`);
  }
  lines.push(
    "  resp, err := http.DefaultClient.Do(req)",
    "  if err != nil { panic(err) }",
    "  defer resp.Body.Close()",
    '  data, _ := io.ReadAll(resp.Body)',
    '  fmt.Println(resp.StatusCode, string(data))',
    "}",
  );
  return lines.join("\n");
}

export function generateCode(language: CodeLanguage, request: RequestDoc, scopes: VariableScopes): string {
  switch (language) {
    case "curl":
      return curlCommand(request, scopes, false);
    case "curl-pwsh":
      return curlCommand(request, scopes, true);
    case "fetch":
      return fetchCode(request, scopes);
    case "python":
      return pythonCode(request, scopes);
    case "go":
      return goCode(request, scopes);
    default:
      return "";
  }
}
