import type {
  AuthConfig,
  BodyConfig,
  Collection,
  Environment,
  FormField,
  KeyValue,
  RequestDoc,
  RequestScripts,
  SettingsMap,
} from "../types";
import type {
  RunnerCollectionSnapshot,
  RunnerEnvironmentSnapshot,
  RunnerFormField,
  RunnerHeaderPair,
  RunnerKeyValue,
  RunnerRequestAuth,
  RunnerRequestBody,
  RunnerRequestScripts,
  RunnerVariableEntry,
  RunnerWorkspace,
  RunnerWorkspaceRequest,
} from "../types";

export interface RunnerWorkspaceSource {
  collections: Collection[];
  requests: RequestDoc[];
  environments: Environment[];
  settings: SettingsMap;
}

function variableEntries(entries: KeyValue[] | undefined): RunnerVariableEntry[] {
  if (!Array.isArray(entries)) return [];
  return entries.flatMap((entry) => {
    if (!entry || typeof entry.key !== "string" || entry.key.length === 0 || entry.enabled === false) return [];
    return [{ key: entry.key, value: typeof entry.value === "string" ? entry.value : "", secret: entry.secret === true }];
  });
}

function globalEntries(settings: SettingsMap): RunnerVariableEntry[] {
  const entries = settings.globalVariables;
  if (!Array.isArray(entries)) return [];
  return entries.flatMap((raw) => {
    if (!raw || typeof raw !== "object") return [];
    const entry = raw as { key?: unknown; value?: unknown; enabled?: unknown; secret?: unknown };
    if (typeof entry.key !== "string" || entry.key.length === 0 || entry.enabled === false) return [];
    return [{
      key: entry.key,
      value: typeof entry.value === "string" ? entry.value : "",
      secret: entry.secret === true,
    }];
  });
}

function enabledHeaders(headers: KeyValue[] | undefined): RunnerHeaderPair[] {
  if (!Array.isArray(headers)) return [];
  return headers.flatMap((header) => {
    if (!header || header.enabled !== true || typeof header.key !== "string" || header.key.trim().length === 0) return [];
    return [{ key: header.key, value: typeof header.value === "string" ? header.value : "" }];
  });
}

function keyValues(entries: KeyValue[] | undefined): RunnerKeyValue[] {
  if (!Array.isArray(entries)) return [];
  return entries.map((entry) => ({
    key: typeof entry?.key === "string" ? entry.key : "",
    value: typeof entry?.value === "string" ? entry.value : "",
    enabled: entry?.enabled === true,
  }));
}

function formFields(entries: FormField[] | undefined): RunnerFormField[] {
  if (!Array.isArray(entries)) return [];
  return entries.map((entry) => ({
    key: typeof entry?.key === "string" ? entry.key : "",
    value: typeof entry?.value === "string" ? entry.value : "",
    enabled: entry?.enabled === true,
    kind: entry?.kind === "file" ? "file" : "text",
    ...(typeof entry?.fileName === "string" ? { fileName: entry.fileName } : {}),
  }));
}

function requestAuth(auth: AuthConfig | undefined): RunnerRequestAuth {
  return {
    type: auth?.type || "none",
    ...(auth?.username !== undefined ? { username: auth.username } : {}),
    ...(auth?.password !== undefined ? { password: auth.password } : {}),
    ...(auth?.token !== undefined ? { token: auth.token } : {}),
    ...(auth?.key !== undefined ? { key: auth.key } : {}),
    ...(auth?.value !== undefined ? { value: auth.value } : {}),
    ...(auth?.addTo !== undefined ? { addTo: auth.addTo } : {}),
    ...(auth?.tokenUrl !== undefined ? { tokenUrl: auth.tokenUrl } : {}),
    ...(auth?.clientId !== undefined ? { clientId: auth.clientId } : {}),
    ...(auth?.clientSecret !== undefined ? { clientSecret: auth.clientSecret } : {}),
    ...(auth?.scope !== undefined ? { scope: auth.scope } : {}),
    ...(auth?.audience !== undefined ? { audience: auth.audience } : {}),
  };
}

function requestBody(body: BodyConfig | undefined): RunnerRequestBody {
  return {
    mode: body?.mode || "none",
    ...(body?.content !== undefined ? { content: body.content } : {}),
    ...(body?.contentType !== undefined ? { contentType: body.contentType } : {}),
    ...(body?.language !== undefined ? { language: body.language } : {}),
    fields: keyValues(body?.fields),
    form: formFields(body?.form),
    ...(body?.path !== undefined ? { path: body.path } : {}),
    ...(body?.query !== undefined ? { query: body.query } : {}),
    ...(body?.variables !== undefined ? { variables: body.variables } : {}),
  };
}

function requestScripts(scripts: RequestScripts | undefined): RunnerRequestScripts {
  return {
    enabled: scripts?.enabled !== false,
    preRequest: typeof scripts?.preRequest === "string" ? scripts.preRequest : "",
    tests: typeof scripts?.tests === "string" ? scripts.tests : "",
  };
}

export function toRunnerRequest(request: RequestDoc): RunnerWorkspaceRequest {
  return {
    id: request.id,
    name: request.name,
    method: request.method,
    url: request.url,
    headers: enabledHeaders(request.headers),
    auth: requestAuth(request.auth),
    body: requestBody(request.body),
    cookies: [],
    scripts: requestScripts(request.scripts),
  };
}

/**
 * Projects the GUI store into the shared Runner kernel's immutable input shape.
 * Variable precedence and secret handling stay in the kernel; this only strips
 * editor metadata, disabled entries and fields the runner does not accept.
 */
export function buildRunnerWorkspace(source: RunnerWorkspaceSource): RunnerWorkspace {
  const collections: RunnerCollectionSnapshot[] = source.collections.map((collection) => ({
    id: collection.id,
    name: collection.name,
    variables: variableEntries(collection.variables),
    requests: source.requests
      .filter((request) => request.collectionId === collection.id)
      .map(toRunnerRequest),
  }));
  const environments: RunnerEnvironmentSnapshot[] = source.environments.map((environment) => ({
    id: environment.id,
    name: environment.name,
    variables: variableEntries(environment.variables),
  }));
  return {
    globals: globalEntries(source.settings),
    environments,
    collections,
  };
}
