export type AuthType = "none" | "basic" | "bearer" | "apikey" | "oauth2";

export interface AuthConfig {
  type: AuthType;
  username?: string;
  password?: string;
  token?: string;
  key?: string;
  value?: string;
  addTo?: "header" | "query";
  tokenUrl?: string;
  clientId?: string;
  clientSecret?: string;
  scope?: string;
  audience?: string;
}

export interface KeyValue {
  id?: string;
  key: string;
  value: string;
  enabled: boolean;
  description?: string;
  secret?: boolean;
}

export interface FormField {
  id?: string;
  key: string;
  value: string;
  enabled: boolean;
  kind: "text" | "file";
  fileName?: string;
}

export interface BodyConfig {
  mode: string;
  content: string;
  contentType: string;
  language: string;
  fields: KeyValue[];
  form: FormField[];
  path: string;
  query: string;
  variables: string;
}

export interface RequestScripts {
  preRequest: string;
  tests: string;
  enabled: boolean;
}

export interface RequestSettings {
  timeoutMs: number;
  connectTimeoutMs: number;
  followRedirects: boolean;
  maxRedirects: number;
  verifyTls: boolean;
  proxy?: string;
  proxyUsername?: string;
  proxyPassword?: string;
  http2: boolean;
}

export interface RequestDoc {
  id: string;
  collectionId?: string | null;
  folderId?: string | null;
  name: string;
  method: string;
  url: string;
  params: KeyValue[];
  headers: KeyValue[];
  body: BodyConfig;
  auth: AuthConfig;
  scripts: RequestScripts;
  settings: RequestSettings;
  sortOrder?: number;
  createdAt?: string;
  updatedAt?: string;
}

export interface Folder {
  id: string;
  name: string;
}

export interface Collection {
  id: string;
  name: string;
  description?: string;
  variables?: KeyValue[];
  auth?: AuthConfig;
  folders?: Folder[];
  createdAt?: string;
  updatedAt?: string;
  revision?: number;
}

export interface EnvironmentVariable extends KeyValue {
  secret?: boolean;
}

export interface Environment {
  id: string;
  name: string;
  variables: EnvironmentVariable[];
  createdAt?: string;
  updatedAt?: string;
  revision?: number;
}

export type VariableScope = "environment" | "collection" | "global";

export interface VariableApplyResult {
  applied: boolean;
  revision: number | null;
}

export interface HistoryEntry {
  id: string;
  name?: string;
  method: string;
  url?: string;
  status: number;
  statusText?: string;
  durationMs: number;
  size: number;
  contentType?: string;
  createdAt: string;
  request?: RequestDoc;
  response?: { headers?: KeyValue[]; bodyPreview?: string };
  tests?: TestResult[];
  degraded?: boolean;
  detailLevel?: "redacted" | "metadata";
}

export interface TestResult {
  name: string;
  passed: boolean;
  error?: string | null;
}

export interface ScriptOutcome {
  request?: unknown;
  tests: TestResult[];
  logs: string[];
  variables: Record<string, string>;
  envVars: Record<string, string>;
  collectionVars: Record<string, string>;
  removedVariables?: string[];
  removedEnvVars?: string[];
  removedCollectionVars?: string[];
  removedGlobals?: string[];
  warnings?: string[];
  error?: string | null;
}

export interface WsConnectArgs {
  id: string;
  url: string;
  headers: Array<{ key: string; value: string }>;
  protocols?: string[];
}

export interface HttpStartedEvent {
  type: "started";
  status: number;
  statusText: string;
  headers: KeyValue[];
  url: string;
  httpVersion: string;
  requestUrl: string;
  method: string;
}

export interface HttpChunkEvent {
  type: "chunk";
  data: string;
}

export interface HttpDoneEvent {
  type: "done";
  durationMs: number;
  size: number;
  truncated: boolean;
  tempPath?: string | null;
  historyId?: string | null;
  tests: TestResult[];
  variables: Record<string, string>;
  envVars: Record<string, string>;
  collectionVars: Record<string, string>;
  globalVars: Record<string, string>;
  removedVariables?: string[];
  removedEnvVars?: string[];
  removedCollectionVars?: string[];
  removedGlobals?: string[];
  warnings?: string[];
  historyError?: string | null;
  environmentId?: string | null;
  variableSecretUpdates?: string[];
}

export interface HttpErrorEvent {
  type: "error";
  message: string;
  cancelled: boolean;
}

export type HttpEvent = HttpStartedEvent | HttpChunkEvent | HttpDoneEvent | HttpErrorEvent;

export interface ResponseState {
  loading: boolean;
  status: number;
  statusText: string;
  headers: KeyValue[];
  url: string;
  httpVersion: string;
  durationMs: number;
  size: number;
  truncated: boolean;
  tempPath?: string | null;
  historyId?: string | null;
  tests: TestResult[];
  error?: string;
  cancelled?: boolean;
  chunks: Uint8Array[];
  text: string;
  startedAt: number;
}

export interface WsMessage {
  id: string;
  direction: "in" | "out";
  kind: "text" | "binary" | "ping" | "pong" | "system";
  data: string;
  size: number;
  at: string;
}

export interface WsEvent {
  type: "connecting" | "connected" | "message" | "messages" | "ping" | "pong" | "closed" | "error";
  url?: string;
  protocol?: string | null;
  direction?: string;
  kind?: string;
  data?: string;
  size?: number;
  at?: string;
  messages?: Array<{
    direction: string;
    kind: string;
    data: string;
    size: number;
    at: string;
  }>;
  code?: number | null;
  reason?: string;
  message?: string;
}

export interface SendArgs {
  id: string;
  method: string;
  url: string;
  headers: Array<{ key: string; value: string }>;
  body: {
    mode: string;
    content?: string | null;
    contentType?: string | null;
    language?: string | null;
    fields?: KeyValue[];
    form?: FormField[];
    path?: string | null;
    query?: string | null;
    variables?: string | null;
  };
  options: RequestSettings;
  scripts?: RequestScripts | null;
  variables: Record<string, string>;
  envVars: Record<string, string>;
  collectionVars: Record<string, string>;
  globalVars: Record<string, string>;
  environmentId?: string | null;
  requestSnapshot: RequestDoc;
  saveHistory: boolean;
  historyDetailLevel?: "redacted" | "metadata";
  secretValues?: string[];
  safeRequest?: RequestDoc;
}

export interface AppInfo {
  name: string;
  version: string;
  platform: string;
  arch: string;
  dataDir: string;
  dbPath: string;
  backupsDir: string;
  logsDir: string;
}

export interface BackupInfo {
  name: string;
  path: string;
  size: number;
  isMigration?: boolean;
  modified?: string;
  isSensitive?: boolean;
  containsLegacyHistory?: boolean;
  requiresConfirmation?: boolean;
  isRestoreSafety?: boolean;
  unreadable?: boolean;
  userVersion?: number | null;
  historyCount?: number | null;
}

export interface RestoreBackupResult {
  backup: string;
  preRestoreBackup: string;
}

export interface LegacyHistoryStatus {
  pending: boolean;
  count: number;
}

export type SidebarTab = "collections" | "history";
export type MainTab = "params" | "auth" | "headers" | "body" | "scripts" | "settings";
export type ResponseTab = "body" | "headers" | "cookies" | "tests" | "timeline";

export type SettingsMap = Record<string, unknown>;
