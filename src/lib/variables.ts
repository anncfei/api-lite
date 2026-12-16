export interface VariableScopes {
  runtime?: Record<string, string>;
  env?: Record<string, string>;
  collection?: Record<string, string>;
  globals?: Record<string, string>;
  secret?: Record<string, boolean>;
}

export interface VariableOwner {
  name: string;
  value: string;
  source: "runtime" | "env" | "collection" | "global";
  secret?: boolean;
}

const dynamicVariables: Record<string, () => string> = {
  $guid: () => crypto.randomUUID(),
  $randomUUID: () => crypto.randomUUID(),
  $timestamp: () => String(Math.floor(Date.now() / 1000)),
  $isoTimestamp: () => new Date().toISOString(),
  $randomInt: () => String(Math.floor(Math.random() * 1000)),
  $randomAlphaNumeric: () => {
    const chars = "abcdefghijklmnopqrstuvwxyz0123456789";
    return Array.from({ length: 8 }, () => chars[Math.floor(Math.random() * chars.length)]).join("");
  },
  $randomBoolean: () => (Math.random() > 0.5 ? "true" : "false"),
  $randomEmail: () => `test_${Math.random().toString(36).slice(2, 8)}@example.com`,
  $randomFirstName: () => ["Alex", "Jordan", "Taylor", "Morgan", "Casey"][Math.floor(Math.random() * 5)],
  $randomLastName: () => ["Lee", "Chen", "Smith", "Wang", "Garcia"][Math.floor(Math.random() * 5)],
  $randomCity: () => ["Shanghai", "Beijing", "Shenzhen", "Hangzhou", "Chengdu"][Math.floor(Math.random() * 5)],
  $randomCountry: () => ["China", "Japan", "Germany", "Canada", "Brazil"][Math.floor(Math.random() * 5)],
  $randomPhoneNumber: () => `1${Math.floor(3 + Math.random() * 6)}${String(Math.floor(Math.random() * 1e9)).padStart(9, "0")}`,
};

export function variableMap(scopes: VariableScopes): Record<string, string> {
  return {
    ...(scopes.globals ?? {}),
    ...(scopes.collection ?? {}),
    ...(scopes.env ?? {}),
    ...(scopes.runtime ?? {}),
  };
}

export function variableOwners(scopes: VariableScopes): VariableOwner[] {
  const result: VariableOwner[] = [];
  for (const [name, value] of Object.entries(scopes.globals ?? {})) {
    result.push({ name, value, source: "global" });
  }
  for (const [name, value] of Object.entries(scopes.collection ?? {})) {
    result.push({ name, value, source: "collection" });
  }
  for (const [name, value] of Object.entries(scopes.env ?? {})) {
    result.push({ name, value, source: "env" });
  }
  for (const [name, value] of Object.entries(scopes.runtime ?? {})) {
    result.push({ name, value, source: "runtime" });
  }
  return result;
}

export function resolveVariables(input: string, scopes: VariableScopes, depth = 0): string {
  if (!input || depth > 10) return input;
  const map = variableMap(scopes);
  let changed = false;
  const replaced = input.replace(/\{\{\s*([^{}\s]+)\s*\}\}/g, (match, rawName: string) => {
    const name = rawName.trim();
    if (Object.prototype.hasOwnProperty.call(map, name)) {
      changed = true;
      const value = map[name];
      return value == null ? "" : String(value);
    }
    const dynamic = dynamicVariables[name];
    if (dynamic) {
      changed = true;
      return dynamic();
    }
    return match;
  });
  return changed ? resolveVariables(replaced, scopes, depth + 1) : replaced;
}

export interface ResolvedVariable {
  value: string;
  tainted: boolean;
}

/** Resolve variables while tracking whether the result depends on a secret variable. */
export function resolveVariablesWithMeta(input: string, scopes: VariableScopes, depth = 0): ResolvedVariable {
  if (!input || depth > 10) return { value: input, tainted: false };
  const map = variableMap(scopes);
  let changed = false;
  let tainted = false;
  const replaced = input.replace(/\{\{\s*([^{}\s]+)\s*\}\}/g, (match, rawName: string) => {
    const name = rawName.trim();
    if (Object.prototype.hasOwnProperty.call(map, name)) {
      changed = true;
      if (scopes.secret?.[name]) tainted = true;
      const value = map[name];
      return value == null ? "" : String(value);
    }
    const dynamic = dynamicVariables[name];
    if (dynamic) {
      changed = true;
      return dynamic();
    }
    return match;
  });
  if (!changed) return { value: replaced, tainted };
  const nested = resolveVariablesWithMeta(replaced, scopes, depth + 1);
  return { value: nested.value, tainted: tainted || nested.tainted };
}

export function resolveObject<T>(value: T, scopes: VariableScopes): T {
  if (typeof value === "string") return resolveVariables(value, scopes) as T;
  if (Array.isArray(value)) return value.map((item) => resolveObject(item, scopes)) as T;
  if (value && typeof value === "object") {
    const out: Record<string, unknown> = {};
    for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
      out[key] = resolveObject(item, scopes);
    }
    return out as T;
  }
  return value;
}

export function referencedVariables(input: string): string[] {
  const names = new Set<string>();
  for (const match of input.matchAll(/\{\{\s*([^{}\s]+)\s*\}\}/g)) names.add(match[1]);
  return [...names];
}

export function maskSecret(value: string): string {
  if (!value) return "";
  if (value.length <= 6) return "••••••";
  return `${value.slice(0, 2)}••••••${value.slice(-2)}`;
}

export interface VariableLike {
  key: string;
  value?: string;
  enabled?: boolean;
  secret?: boolean;
}

/** Same rules as the backend: enabled names must be non-empty and unique; secrets need at least 4 characters. */
export function validateVariables(items: VariableLike[]): string | null {
  const seen = new Set<string>();
  for (let index = 0; index < items.length; index += 1) {
    const item = items[index];
    if (item.enabled === false) continue;
    const key = item.key.trim();
    if (!key) return `第 ${index + 1} 行变量名不能为空`;
    if (seen.has(key)) return `变量名重复：${key}`;
    if (item.secret) {
      const value = item.value ?? "";
      if (!value.trim()) return `第 ${index + 1} 行加密变量不能为空`;
      if (Array.from(value).length < 4) return `第 ${index + 1} 行加密变量至少需要 4 个字符`;
    }
    seen.add(key);
  }
  return null;
}

export function isVariableRowInvalid(items: VariableLike[], index: number): boolean {
  const item = items[index];
  if (!item || item.enabled === false) return false;
  const key = item.key.trim();
  if (!key) return true;
  if (item.secret) {
    const value = item.value ?? "";
    if (!value.trim() || Array.from(value).length < 4) return true;
  }
  return items.some((other, otherIndex) => otherIndex !== index && other.enabled !== false && other.key.trim() === key);
}
