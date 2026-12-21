//! Shared Runner execution kernel — first independently verifiable slice (v0.3.0).
//!
//! This module owns plan validation, variable resolution, request construction,
//! QuickJS pre-request/test execution, stable case/assertion ids and the minimal
//! in-memory result model. It deliberately has no Tauri, UI, CLI, database or
//! report-file code. `reportCommitted`, JUnit and report writers belong to the
//! later report slice; a successful return here only means the execution result
//! model was produced in memory.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::models::ScriptOutcome;

/// Hard execution bounds from ADR-0005. They are not configurable by callers.
pub const MAX_PLAN_CASES: usize = 10_000;
pub const MAX_ITERATIONS: u32 = 10_000;
pub const MAX_ATTEMPTS: u32 = 5;
pub const MAX_DELAY_MS: u64 = 60_000;
pub const MAX_RUN_TIMEOUT_MS: u64 = 1_800_000;
pub const MAX_CONCURRENCY: u32 = 1;
pub const MAX_PREVIEW_BYTES: u32 = 4_096;

/// Exit code for a configuration rejection. No scripts, transport or persistence
/// are reached when this is returned.
pub const EXIT_CONFIG: u8 = 2;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunPlan {
    pub collection_id: String,
    #[serde(default)]
    pub environment_id: Option<String>,
    #[serde(default)]
    pub selection: Selection,
    #[serde(default = "one")]
    pub iterations: u32,
    #[serde(default)]
    pub failure_policy: FailurePolicy,
    #[serde(default = "one")]
    pub max_attempts: u32,
    #[serde(default)]
    pub delay_ms: u64,
    #[serde(default = "one")]
    pub concurrency: u32,
    #[serde(default = "default_run_timeout")]
    pub run_timeout_ms: u64,
    #[serde(default)]
    pub capture: CapturePolicy,
    #[serde(default = "default_preview_bytes")]
    pub preview_bytes: u32,
    #[serde(default)]
    pub persist_script_writes: bool,
    #[serde(default)]
    pub runtime_variables: BTreeMap<String, String>,
}

fn one() -> u32 {
    1
}
fn default_run_timeout() -> u64 {
    MAX_RUN_TIMEOUT_MS
}
fn default_preview_bytes() -> u32 {
    2_048
}

impl Default for RunPlan {
    fn default() -> Self {
        Self {
            collection_id: String::new(),
            environment_id: None,
            selection: Selection::default(),
            iterations: 1,
            failure_policy: FailurePolicy::default(),
            max_attempts: 1,
            delay_ms: 0,
            concurrency: 1,
            run_timeout_ms: MAX_RUN_TIMEOUT_MS,
            capture: CapturePolicy::default(),
            preview_bytes: 2_048,
            persist_script_writes: false,
            runtime_variables: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    #[serde(default)]
    pub mode: SelectionMode,
    #[serde(default)]
    pub request_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SelectionMode {
    #[default]
    All,
    Ids,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FailurePolicy {
    #[default]
    Continue,
    Bail,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CapturePolicy {
    #[default]
    None,
    Failures,
    All,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceSnapshot {
    #[serde(default)]
    pub globals: Vec<VariableEntry>,
    #[serde(default)]
    pub environments: Vec<EnvironmentDoc>,
    #[serde(default)]
    pub collections: Vec<CollectionDoc>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VariableEntry {
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub secret: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EnvironmentDoc {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub variables: Vec<VariableEntry>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionDoc {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub variables: Vec<VariableEntry>,
    #[serde(default)]
    pub requests: Vec<RequestDoc>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestDoc {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<HeaderPair>,
    #[serde(default)]
    pub scripts: Scripts,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Scripts {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub pre_request: String,
    #[serde(default)]
    pub tests: String,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeaderPair {
    pub key: String,
    #[serde(default)]
    pub value: String,
}

/// A stable, in-memory configuration rejection. Callers map it to exit code 2;
/// it is never wrapped in a run result that could be mistaken for a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub error_code: &'static str,
    pub message: String,
}

impl ConfigError {
    fn new(error_code: &'static str, message: impl Into<String>) -> Self {
        Self {
            error_code,
            message: message.into(),
        }
    }

    pub fn exit_code(&self) -> u8 {
        EXIT_CONFIG
    }
}

/// Request visible to a transport adapter. It is not a report type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunnerRequest {
    pub request_id: String,
    pub name: String,
    pub method: String,
    pub url: String,
    pub headers: Vec<HeaderPair>,
}

/// Identity of one attempt, used by deterministic mock transports and adapters.
#[derive(Debug, Clone, Copy)]
pub struct AttemptMeta<'a> {
    pub request_id: &'a str,
    pub iteration: u32,
    pub occurrence: u32,
    pub attempt: u32,
    pub cancel: &'a CancellationToken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportResponse {
    pub status: u16,
    pub headers: Vec<HeaderPair>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportFailure {
    pub code: String,
    pub message: String,
}

/// The kernel is transport-agnostic. A reqwest adapter and a deterministic mock
/// can implement this same synchronous boundary; cancellation is supplied to
/// the adapter through [`AttemptMeta::cancel`].
pub trait RunnerTransport {
    fn send(
        &self,
        request: &RunnerRequest,
        meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, TransportFailure>;
}

/// Injectable millisecond clock. Tests use a fixed clock; production callers
/// use [`SystemClock`].
pub trait RunnerClock {
    fn now_ms(&self) -> u64;

    /// Wait for `duration_ms` of run time. Return `false` if `cancel` was
    /// cancelled before the wait completed. The default performs a real wait;
    /// deterministic tests override this to advance a virtual clock.
    fn wait_ms(&self, duration_ms: u64, cancel: &CancellationToken) -> bool {
        let deadline = Instant::now() + Duration::from_millis(duration_ms);
        loop {
            if cancel.is_cancelled() {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            thread::sleep((deadline - now).min(Duration::from_millis(10)));
        }
    }

    /// Arm the run wall-clock deadline. The default clock has no background
    /// timer; callers still get deterministic boundary checks via `now_ms`.
    fn arm_deadline(
        &self,
        _deadline_ms: u64,
        _cancel: &CancellationToken,
    ) -> Option<RunDeadlineGuard> {
        None
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl RunnerClock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0)
    }

    fn arm_deadline(
        &self,
        deadline_ms: u64,
        cancel: &CancellationToken,
    ) -> Option<RunDeadlineGuard> {
        let now = self.now_ms();
        if deadline_ms <= now {
            cancel.cancel();
            return None;
        }
        let remaining = Duration::from_millis(deadline_ms - now);
        let signal = Arc::new((Mutex::new(false), Condvar::new()));
        let worker_signal = Arc::clone(&signal);
        let worker_cancel = cancel.clone();
        let worker = thread::Builder::new()
            .name("apilite-run-deadline".to_string())
            .spawn(move || {
                let (lock, wake) = &*worker_signal;
                let stopped = lock.lock().unwrap_or_else(|error| error.into_inner());
                let (stopped, _) = wake
                    .wait_timeout_while(stopped, remaining, |stopped| !*stopped)
                    .unwrap_or_else(|error| error.into_inner());
                if !*stopped {
                    worker_cancel.cancel();
                }
            })
            .ok()?;
        Some(RunDeadlineGuard {
            signal,
            worker: Some(worker),
        })
    }
}

/// Stops and joins the deadline worker when the run leaves `running`.
pub struct RunDeadlineGuard {
    signal: Arc<(Mutex<bool>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for RunDeadlineGuard {
    fn drop(&mut self) {
        let (lock, wake) = &*self.signal;
        let mut stopped = lock.lock().unwrap_or_else(|error| error.into_inner());
        *stopped = true;
        wake.notify_all();
        drop(stopped);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Passed,
    Failed,
    Cancelled,
    Error,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CaseStatus {
    Passed,
    Failed,
    Error,
    Skipped,
    Cancelled,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorPhase {
    PreRequest,
    Request,
    Tests,
    Control,
    Report,
    Persistence,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Termination {
    pub reason: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AssertionSummary {
    pub total: u32,
    pub passed: u32,
    pub failed: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    pub total: u32,
    pub passed: u32,
    pub failed: u32,
    pub error: u32,
    pub skipped: u32,
    pub cancelled: u32,
    pub attempts: u32,
    pub retries: u32,
    pub assertions: AssertionSummary,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AssertionResult {
    pub id: String,
    pub name: String,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResponseSummary {
    pub status: u16,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResponsePreview {
    pub text: String,
    pub bytes: u64,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ErrorInfo {
    pub code: String,
    pub phase: ErrorPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CaseResult {
    pub case_id: String,
    pub collection_id: String,
    pub request_id: String,
    pub iteration: u32,
    pub occurrence: u32,
    pub status: CaseStatus,
    pub reason: Option<String>,
    pub attempts: u32,
    pub retries: u32,
    pub duration_ms: u64,
    pub assertions: Vec<AssertionResult>,
    pub response: Option<ResponseSummary>,
    pub response_preview: Option<ResponsePreview>,
    pub preview_omitted_reason: Option<String>,
    pub error: Option<ErrorInfo>,
    /// In-memory taint marker; report writers use it to omit previews/messages.
    #[serde(skip)]
    pub secret_taint: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ObservedRequest {
    pub request_id: String,
    pub iteration: u32,
    pub occurrence: u32,
    pub attempt: u32,
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
}

/// Minimal in-memory result view. It has no report path, JUnit bytes, database
/// writes or persistence hooks; those belong to later approved slices.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub duration_ms: u64,
    pub status: RunStatus,
    pub exit_code: u8,
    pub termination: Termination,
    pub summary: RunSummary,
    pub cases: Vec<CaseResult>,
    pub warnings: Vec<RunWarning>,
    pub observed_requests: Vec<ObservedRequest>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunWarning {
    pub code: String,
    pub message: String,
}

impl RunResult {
    pub fn execution_status(&self) -> &RunStatus {
        &self.status
    }

    /// A failed run is not a panic and not a configuration error: it is a
    /// completed result with exit code 1. Errors are represented in cases.
    pub fn exit_code(&self) -> u8 {
        self.exit_code
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScopeValue {
    value: String,
    secret: bool,
}

/// `None` is a tombstone: the scope explicitly unset this key and lower scopes
/// must not be used as a fallback for the rest of this attempt.
type ScopeMap = BTreeMap<String, Option<ScopeValue>>;

#[derive(Debug, Clone, Default)]
struct RunScopes {
    runtime: ScopeMap,
    environment: ScopeMap,
    collection: ScopeMap,
    globals: ScopeMap,
}

impl RunScopes {
    fn from_inputs(
        plan: &RunPlan,
        environment: Option<&EnvironmentDoc>,
        collection: &CollectionDoc,
        workspace: &WorkspaceSnapshot,
    ) -> Self {
        let scope = |entries: &[VariableEntry]| -> ScopeMap {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry.key.clone(),
                        Some(ScopeValue {
                            value: entry.value.clone(),
                            secret: entry.secret,
                        }),
                    )
                })
                .collect()
        };
        let runtime = plan
            .runtime_variables
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    Some(ScopeValue {
                        value: value.clone(),
                        secret: false,
                    }),
                )
            })
            .collect();
        Self {
            runtime,
            environment: environment
                .map(|env| scope(&env.variables))
                .unwrap_or_default(),
            collection: scope(&collection.variables),
            globals: scope(&workspace.globals),
        }
    }

    fn get(&self, key: &str) -> Option<&ScopeValue> {
        for scope in [
            &self.runtime,
            &self.environment,
            &self.collection,
            &self.globals,
        ] {
            if let Some(slot) = scope.get(key) {
                return slot.as_ref();
            }
        }
        None
    }

    fn keys(&self) -> BTreeSet<String> {
        self.runtime
            .keys()
            .chain(self.environment.keys())
            .chain(self.collection.keys())
            .chain(self.globals.keys())
            .cloned()
            .collect()
    }

    fn effective_values(&self) -> BTreeMap<String, String> {
        let mut values = BTreeMap::new();
        for key in self.keys() {
            if let Some(found) = self.get(&key) {
                values.insert(key, found.value.clone());
            }
        }
        values
    }

    fn effective_script_map(&self) -> HashMap<String, String> {
        self.effective_values().into_iter().collect()
    }

    fn effective_secret_values(&self) -> Vec<String> {
        let mut values = BTreeSet::new();
        for key in self.keys() {
            if let Some(found) = self.get(&key) {
                if found.secret
                    && found.value.chars().count() >= crate::privacy::MIN_SECRET_SCRUB_LEN
                    && !found.value.trim().is_empty()
                {
                    values.insert(found.value.clone());
                }
            }
        }
        values.into_iter().collect()
    }

    fn plain_scope(map: &ScopeMap) -> HashMap<String, String> {
        map.iter()
            .filter_map(|(key, value)| {
                value
                    .as_ref()
                    .map(|value| (key.clone(), value.value.clone()))
            })
            .collect()
    }

    fn apply(&mut self, outcome: &ScriptOutcome) {
        apply_delta(
            &mut self.runtime,
            &outcome.variables,
            &outcome.removed_variables,
        );
        apply_delta(
            &mut self.environment,
            &outcome.env_vars,
            &outcome.removed_env_vars,
        );
        apply_delta(
            &mut self.collection,
            &outcome.collection_vars,
            &outcome.removed_collection_vars,
        );
        apply_delta(
            &mut self.globals,
            &outcome.global_vars,
            &outcome.removed_global_vars,
        );
    }
}

fn apply_delta(scope: &mut ScopeMap, values: &HashMap<String, String>, removed: &[String]) {
    for (key, value) in values {
        scope.insert(
            key.clone(),
            Some(ScopeValue {
                value: value.clone(),
                secret: false,
            }),
        );
    }
    for key in removed {
        scope.insert(key.clone(), None);
    }
}

fn resolve_with_scopes(input: &str, scopes: &RunScopes, depth: u8) -> String {
    if depth > 10 || !input.contains("{{") {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let token = &after_open[..end];
        let name = token.trim();
        let valid_name = !name.is_empty()
            && !name
                .chars()
                .any(|c| c.is_whitespace() || c == '{' || c == '}');
        if valid_name {
            if let Some(found) = scopes.get(name) {
                out.push_str(&resolve_with_scopes(&found.value, scopes, depth + 1));
            } else {
                out.push_str(&rest[start..start + 2 + end + 2]);
            }
        } else {
            out.push_str(&rest[start..start + 2 + end + 2]);
        }
        rest = &after_open[end + 2..];
    }
    out.push_str(rest);
    out
}

fn resolve(input: &str, scopes: &RunScopes) -> String {
    resolve_with_scopes(input, scopes, 0)
}

fn build_request(doc: &RequestDoc, scopes: &RunScopes) -> Result<RunnerRequest, String> {
    let method = resolve(&doc.method, scopes).trim().to_ascii_uppercase();
    let valid_method = !method.is_empty()
        && method
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
    if !valid_method {
        return Err(format!(
            "invalid HTTP method after variable resolution: {method}"
        ));
    }
    let url = resolve(&doc.url, scopes);
    if url.trim().is_empty() {
        return Err("request URL is empty after variable resolution".to_string());
    }
    let headers = doc
        .headers
        .iter()
        .map(|header| HeaderPair {
            key: resolve(&header.key, scopes),
            value: resolve(&header.value, scopes),
        })
        .collect();
    Ok(RunnerRequest {
        request_id: doc.id.clone(),
        name: doc.name.clone(),
        method,
        url,
        headers,
    })
}

fn request_json(request: &RunnerRequest) -> Value {
    json!({
        "method": request.method,
        "url": request.url,
        "headers": request.headers.iter().map(|header| json!({
            "key": header.key,
            "value": header.value,
            "enabled": true,
        })).collect::<Vec<_>>(),
    })
}

fn parse_request_headers(value: &Value) -> Result<Vec<HeaderPair>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "script returned non-array headers".to_string())?;
    let mut headers = Vec::with_capacity(items.len());
    for item in items {
        let enabled = item.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        if !enabled {
            continue;
        }
        let key = item.get("key").and_then(Value::as_str).unwrap_or("");
        let value = item.get("value").and_then(Value::as_str).unwrap_or("");
        headers.push(HeaderPair {
            key: key.to_string(),
            value: value.to_string(),
        });
    }
    Ok(headers)
}

fn apply_request_mutation(
    request: &mut RunnerRequest,
    initial: &Value,
    updated: &Value,
) -> Result<(), String> {
    let Some(updated) = updated.as_object() else {
        return Ok(());
    };
    if updated.get("method").is_some() && updated.get("method") != initial.get("method") {
        if let Some(method) = updated.get("method").and_then(Value::as_str) {
            let normalized = method.trim().to_ascii_uppercase();
            if normalized.is_empty() {
                return Err("pre-request script cleared the HTTP method".to_string());
            }
            request.method = normalized;
        }
    }
    if updated.get("url").is_some() && updated.get("url") != initial.get("url") {
        if let Some(url) = updated.get("url").and_then(Value::as_str) {
            if url.trim().is_empty() {
                return Err("pre-request script cleared the request URL".to_string());
            }
            request.url = url.to_string();
        }
    }
    if updated.get("headers").is_some() && updated.get("headers") != initial.get("headers") {
        request.headers = parse_request_headers(&updated["headers"])?;
    }
    Ok(())
}

fn script_error_outcome(
    outcome: &ScriptOutcome,
    phase: ErrorPhase,
    prefix: &str,
) -> AttemptOutcome {
    let assertions = assertion_results(&outcome.tests, prefix);
    let tainted = outcome.secret_read;
    let result = match outcome.error.as_deref() {
        Some(message) if message.contains("取消") => AttemptEnd::Cancelled,
        Some(message) if message.contains("超时") => AttemptEnd::Error {
            code: "script_timeout".to_string(),
            phase,
            message: message.to_string(),
        },
        Some(message) => AttemptEnd::Error {
            code: "script_error".to_string(),
            phase,
            message: message.to_string(),
        },
        // Callers only use this helper when outcome.error is present. Treat an
        // unexpected absence as an internal script failure, never as success.
        None => AttemptEnd::Error {
            code: "script_error".to_string(),
            phase,
            message: "script failed without an error message".to_string(),
        },
    };
    AttemptOutcome {
        end: result,
        assertions,
        response: None,
        tainted,
        committed_scope: None,
    }
}

fn assertion_results(tests: &[crate::models::TestResult], prefix: &str) -> Vec<AssertionResult> {
    tests
        .iter()
        .enumerate()
        .map(|(index, test)| AssertionResult {
            id: format!("{prefix}:a:{index}"),
            name: test.name.clone(),
            status: if test.passed { "passed" } else { "failed" }.to_string(),
            error: if test.passed {
                None
            } else {
                Some(
                    test.error
                        .clone()
                        .unwrap_or_else(|| "assertion failed".to_string()),
                )
            },
        })
        .collect()
}

fn response_json(response: &TransportResponse, text: &str) -> Value {
    json!({
        "code": response.status,
        "status": response.status.to_string(),
        "text": text,
        "json": serde_json::from_str::<Value>(text).ok(),
        "headers": response.headers.iter().map(|h| json!({"key": h.key, "value": h.value})).collect::<Vec<_>>(),
    })
}

enum AttemptEnd {
    Passed,
    Failed,
    Error {
        code: String,
        phase: ErrorPhase,
        message: String,
    },
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum NextRequest {
    Target(String),
    Stop,
}

fn apply_next_request(outcome: &ScriptOutcome, next_request: &mut Option<NextRequest>) {
    let Some(control) = outcome.runner_control.as_ref() else {
        return;
    };
    if control.next_request_set {
        *next_request = Some(match control.next_request.as_ref() {
            Some(target) => NextRequest::Target(target.clone()),
            None => NextRequest::Stop,
        });
    }
}

struct AttemptOutcome {
    end: AttemptEnd,
    assertions: Vec<AssertionResult>,
    response: Option<TransportResponse>,
    tainted: bool,
    committed_scope: Option<RunScopes>,
}

fn cancelled_outcome(
    assertions: Vec<AssertionResult>,
    response: Option<TransportResponse>,
    tainted: bool,
) -> AttemptOutcome {
    AttemptOutcome {
        end: AttemptEnd::Cancelled,
        assertions,
        response,
        tainted,
        committed_scope: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_attempt(
    doc: &RequestDoc,
    iteration: u32,
    occurrence: u32,
    attempt: u32,
    base_scope: &RunScopes,
    transport: &dyn RunnerTransport,
    cancel: &CancellationToken,
    observed: &mut Vec<ObservedRequest>,
    next_request: &mut Option<NextRequest>,
    legacy_postman_used: &mut bool,
) -> AttemptOutcome {
    *next_request = None;
    if cancel.is_cancelled() {
        return cancelled_outcome(Vec::new(), None, false);
    }
    let mut scopes = base_scope.clone();
    let mut tainted = false;

    // Pre-request scripts run before the final request is sent. Their writes
    // stay in this attempt and only commit if the final attempt completes.
    let mut preliminary = match build_request(doc, &scopes) {
        Ok(request) => request,
        Err(message) => {
            return AttemptOutcome {
                end: AttemptEnd::Error {
                    code: "invalid_request".to_string(),
                    phase: ErrorPhase::Request,
                    message,
                },
                assertions: Vec::new(),
                response: None,
                tainted: false,
                committed_scope: None,
            }
        }
    };
    if doc.scripts.enabled && !doc.scripts.pre_request.trim().is_empty() {
        let initial = request_json(&preliminary);
        let secret_values = scopes.effective_secret_values();
        let outcome = crate::scripts::execute_with_secrets_cancellable(
            "pre",
            &doc.scripts.pre_request,
            &initial,
            &json!({}),
            &scopes.effective_script_map(),
            &RunScopes::plain_scope(&scopes.environment),
            &RunScopes::plain_scope(&scopes.collection),
            &RunScopes::plain_scope(&scopes.globals),
            &secret_values,
            Some(cancel),
        );
        tainted |= outcome.secret_read;
        if outcome
            .runner_control
            .as_ref()
            .is_some_and(|control| control.legacy_postman_api)
        {
            *legacy_postman_used = true;
        }
        if outcome.error.is_some() {
            let mut result = script_error_outcome(&outcome, ErrorPhase::PreRequest, "pre");
            result.tainted = tainted;
            return result;
        }
        if cancel.is_cancelled() {
            return cancelled_outcome(assertion_results(&outcome.tests, "pre"), None, tainted);
        }
        apply_next_request(&outcome, next_request);
        scopes.apply(&outcome);
        preliminary = match build_request(doc, &scopes) {
            Ok(request) => request,
            Err(message) => {
                return AttemptOutcome {
                    end: AttemptEnd::Error {
                        code: "invalid_request".to_string(),
                        phase: ErrorPhase::Request,
                        message,
                    },
                    assertions: assertion_results(&outcome.tests, "pre"),
                    response: None,
                    tainted,
                    committed_scope: None,
                }
            }
        };
        if let Some(updated) = outcome.request.as_ref() {
            if let Err(message) = apply_request_mutation(&mut preliminary, &initial, updated) {
                return AttemptOutcome {
                    end: AttemptEnd::Error {
                        code: "script_error".to_string(),
                        phase: ErrorPhase::PreRequest,
                        message,
                    },
                    assertions: assertion_results(&outcome.tests, "pre"),
                    response: None,
                    tainted,
                    committed_scope: None,
                };
            }
        }
    }
    if cancel.is_cancelled() {
        return cancelled_outcome(Vec::new(), None, tainted);
    }

    let request = preliminary;
    observed.push(ObservedRequest {
        request_id: request.request_id.clone(),
        iteration,
        occurrence,
        attempt,
        method: request.method.clone(),
        url: request.url.clone(),
        headers: request
            .headers
            .iter()
            .map(|h| (h.key.clone(), h.value.clone()))
            .collect(),
    });
    let meta = AttemptMeta {
        request_id: &doc.id,
        iteration,
        occurrence,
        attempt,
        cancel,
    };
    let response = match transport.send(&request, &meta) {
        Ok(response) => response,
        Err(failure) => {
            return AttemptOutcome {
                end: AttemptEnd::Error {
                    code: failure.code,
                    phase: ErrorPhase::Request,
                    message: failure.message,
                },
                assertions: Vec::new(),
                response: None,
                tainted,
                committed_scope: None,
            }
        }
    };
    if cancel.is_cancelled() {
        return cancelled_outcome(Vec::new(), Some(response), tainted);
    }

    if !doc.scripts.enabled || doc.scripts.tests.trim().is_empty() {
        return AttemptOutcome {
            end: AttemptEnd::Passed,
            assertions: Vec::new(),
            response: Some(response),
            tainted,
            committed_scope: Some(scopes),
        };
    }

    let raw_text = String::from_utf8_lossy(&response.body).into_owned();
    let secret_values = scopes.effective_secret_values();
    let outcome = crate::scripts::execute_with_secrets_cancellable(
        "test",
        &doc.scripts.tests,
        &request_json(&request),
        &response_json(&response, &raw_text),
        &scopes.effective_script_map(),
        &RunScopes::plain_scope(&scopes.environment),
        &RunScopes::plain_scope(&scopes.collection),
        &RunScopes::plain_scope(&scopes.globals),
        &secret_values,
        Some(cancel),
    );
    tainted |= outcome.secret_read;
    if outcome
        .runner_control
        .as_ref()
        .is_some_and(|control| control.legacy_postman_api)
    {
        *legacy_postman_used = true;
    }
    let assertions = assertion_results(&outcome.tests, "test");
    if outcome.error.is_some() {
        let mut result = script_error_outcome(&outcome, ErrorPhase::Tests, "test");
        result.tainted = tainted;
        result.response = Some(response);
        return result;
    }
    if cancel.is_cancelled() {
        return cancelled_outcome(assertions, Some(response), tainted);
    }
    apply_next_request(&outcome, next_request);
    scopes.apply(&outcome);
    let failed = assertions
        .iter()
        .any(|assertion| assertion.status == "failed");
    AttemptOutcome {
        end: if failed {
            AttemptEnd::Failed
        } else {
            AttemptEnd::Passed
        },
        assertions,
        response: Some(response),
        tainted,
        committed_scope: Some(scopes),
    }
}

fn validate_workspace(workspace: &WorkspaceSnapshot) -> Result<(), ConfigError> {
    let mut seen = BTreeSet::new();
    for entry in &workspace.globals {
        if entry.key.is_empty() || !seen.insert(entry.key.clone()) {
            return Err(ConfigError::new(
                "INVALID_WORKSPACE",
                "global variables contain an empty or duplicate key",
            ));
        }
    }
    let mut environment_ids = BTreeSet::new();
    for environment in &workspace.environments {
        if environment.id.is_empty() || !environment_ids.insert(environment.id.clone()) {
            return Err(ConfigError::new(
                "INVALID_WORKSPACE",
                "environments contain an empty or duplicate id",
            ));
        }
        let mut keys = BTreeSet::new();
        for entry in &environment.variables {
            if entry.key.is_empty() || !keys.insert(entry.key.clone()) {
                return Err(ConfigError::new(
                    "INVALID_WORKSPACE",
                    format!(
                        "environment '{}' has an empty or duplicate variable key",
                        environment.id
                    ),
                ));
            }
        }
    }
    let mut collection_ids = BTreeSet::new();
    for collection in &workspace.collections {
        if collection.id.is_empty() || !collection_ids.insert(collection.id.clone()) {
            return Err(ConfigError::new(
                "INVALID_WORKSPACE",
                "collections contain an empty or duplicate id",
            ));
        }
        let mut keys = BTreeSet::new();
        for entry in &collection.variables {
            if entry.key.is_empty() || !keys.insert(entry.key.clone()) {
                return Err(ConfigError::new(
                    "INVALID_WORKSPACE",
                    format!(
                        "collection '{}' has an empty or duplicate variable key",
                        collection.id
                    ),
                ));
            }
        }
        let mut request_ids = BTreeSet::new();
        for request in &collection.requests {
            if request.id.is_empty() || !request_ids.insert(request.id.clone()) {
                return Err(ConfigError::new(
                    "INVALID_WORKSPACE",
                    format!(
                        "collection '{}' has an empty or duplicate request id",
                        collection.id
                    ),
                ));
            }
        }
    }
    Ok(())
}

struct ResolvedPlan<'a> {
    collection: &'a CollectionDoc,
    environment: Option<&'a EnvironmentDoc>,
    requests: Vec<&'a RequestDoc>,
}

fn validate_plan<'a>(
    plan: &RunPlan,
    workspace: &'a WorkspaceSnapshot,
) -> Result<ResolvedPlan<'a>, ConfigError> {
    if plan.concurrency != MAX_CONCURRENCY {
        return Err(ConfigError::new(
            "UNSUPPORTED_CONCURRENCY",
            "only concurrency=1 is supported",
        ));
    }
    if plan.collection_id.is_empty() {
        return Err(ConfigError::new("INVALID_PLAN", "collectionId is required"));
    }
    if plan.persist_script_writes {
        return Err(ConfigError::new(
            "INVALID_PLAN",
            "persistScriptWrites=true is not implemented in this kernel slice",
        ));
    }
    if !(1..=MAX_ITERATIONS).contains(&plan.iterations) {
        return Err(ConfigError::new(
            "INVALID_PLAN",
            "iterations must be in 1..=10000",
        ));
    }
    if !(1..=MAX_ATTEMPTS).contains(&plan.max_attempts) {
        return Err(ConfigError::new(
            "INVALID_PLAN",
            "maxAttempts must be in 1..=5",
        ));
    }
    if plan.delay_ms > MAX_DELAY_MS {
        return Err(ConfigError::new(
            "INVALID_PLAN",
            "delayMs must be in 0..=60000",
        ));
    }
    if !(1..=MAX_RUN_TIMEOUT_MS).contains(&plan.run_timeout_ms) {
        return Err(ConfigError::new(
            "INVALID_PLAN",
            "runTimeoutMs must be in 1..=1800000",
        ));
    }
    if plan.preview_bytes > MAX_PREVIEW_BYTES {
        return Err(ConfigError::new(
            "INVALID_PLAN",
            "previewBytes must be in 0..=4096",
        ));
    }
    for key in plan.runtime_variables.keys() {
        if key.is_empty() {
            return Err(ConfigError::new(
                "INVALID_PLAN",
                "runtimeVariables contains an empty key",
            ));
        }
    }
    validate_workspace(workspace)?;

    let collection = workspace
        .collections
        .iter()
        .find(|collection| collection.id == plan.collection_id)
        .ok_or_else(|| ConfigError::new("INVALID_PLAN", "unknown collectionId"))?;
    let environment = match plan.environment_id.as_deref() {
        None => None,
        Some("") => {
            return Err(ConfigError::new(
                "INVALID_PLAN",
                "environmentId cannot be empty",
            ))
        }
        Some(id) => Some(
            workspace
                .environments
                .iter()
                .find(|environment| environment.id == id)
                .ok_or_else(|| ConfigError::new("INVALID_PLAN", "unknown environmentId"))?,
        ),
    };

    let requests: Vec<&RequestDoc> = match plan.selection.mode {
        SelectionMode::All => collection.requests.iter().collect(),
        SelectionMode::Ids => {
            let mut wanted = BTreeSet::new();
            for id in &plan.selection.request_ids {
                if id.is_empty() || !collection.requests.iter().any(|request| &request.id == id) {
                    return Err(ConfigError::new(
                        "INVALID_PLAN",
                        "selection contains an empty or unknown request id",
                    ));
                }
                wanted.insert(id.as_str());
            }
            collection
                .requests
                .iter()
                .filter(|request| wanted.contains(request.id.as_str()))
                .collect()
        }
    };
    if requests.is_empty() {
        return Err(ConfigError::new(
            "NO_CASES",
            "selection resolved to no requests",
        ));
    }
    if requests.len().saturating_mul(plan.iterations as usize) > MAX_PLAN_CASES {
        return Err(ConfigError::new(
            "PLAN_TOO_LARGE",
            "static case count exceeds 10000",
        ));
    }
    for request in &requests {
        let method = request.method.trim();
        if method.is_empty()
            || !method
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        {
            return Err(ConfigError::new(
                "INVALID_PLAN",
                format!("request '{}' has an invalid HTTP method", request.id),
            ));
        }
        if request.url.trim().is_empty() {
            return Err(ConfigError::new(
                "INVALID_PLAN",
                format!("request '{}' has an empty URL", request.id),
            ));
        }
    }
    Ok(ResolvedPlan {
        collection,
        environment,
        requests,
    })
}

fn case_id(collection_id: &str, request_id: &str, iteration: u32, occurrence: u32) -> String {
    format!("c:{collection_id}:r:{request_id}:i:{iteration}:k:{occurrence}")
}

fn response_summary(response: &TransportResponse) -> ResponseSummary {
    ResponseSummary {
        status: response.status,
        bytes: response.body.len() as u64,
        sha256: hex::encode(Sha256::digest(&response.body)),
    }
}

fn compute_preview(
    response: &TransportResponse,
    status: &CaseStatus,
    plan: &RunPlan,
    tainted: bool,
    secret_values: &[String],
) -> (Option<ResponsePreview>, Option<String>) {
    let wanted = match plan.capture {
        CapturePolicy::None => false,
        CapturePolicy::All => true,
        CapturePolicy::Failures => matches!(status, CaseStatus::Failed | CaseStatus::Error),
    };
    if !wanted || plan.preview_bytes == 0 {
        return (None, Some("capture_policy".to_string()));
    }
    if tainted {
        return (None, Some("secret_taint".to_string()));
    }
    let Ok(text) = std::str::from_utf8(&response.body) else {
        return (None, Some("non_text".to_string()));
    };
    let scrubbed = crate::privacy::scrub_secret_text(text, secret_values);
    let limit = plan.preview_bytes as usize;
    let end = if scrubbed.len() > limit {
        let mut boundary = limit;
        while boundary > 0 && !scrubbed.is_char_boundary(boundary) {
            boundary -= 1;
        }
        boundary
    } else {
        scrubbed.len()
    };
    let truncated = end < scrubbed.len();
    let shown = scrubbed[..end].to_string();
    let bytes = shown.len() as u64;
    (
        Some(ResponsePreview {
            text: shown,
            bytes,
            truncated,
        }),
        None,
    )
}

/// Execute one already-parsed plan against a snapshot. Validation is complete
/// before any transport call or script evaluation. The returned value is an
/// in-memory result model only; no report is written by this function.
pub fn execute_plan(
    plan: &RunPlan,
    workspace: &WorkspaceSnapshot,
    transport: &dyn RunnerTransport,
    clock: &dyn RunnerClock,
    cancel: &CancellationToken,
) -> Result<RunResult, ConfigError> {
    let resolved = validate_plan(plan, workspace)?;
    let started_ms = clock.now_ms();
    let deadline_ms = started_ms.saturating_add(plan.run_timeout_ms);
    let run_cancel = cancel.child_token();
    let _deadline_guard = clock.arm_deadline(deadline_ms, &run_cancel);
    let mut scopes =
        RunScopes::from_inputs(plan, resolved.environment, resolved.collection, workspace);
    let mut cases: Vec<CaseResult> = Vec::new();
    let mut observed: Vec<ObservedRequest> = Vec::new();
    let mut occurrences: BTreeMap<(String, u32), u32> = BTreeMap::new();
    let mut legacy_postman_used = false;
    let request_count = resolved.requests.len();
    let mut iteration: u32 = 0;
    let mut cursor: usize = 0;
    let mut positions = vec![PositionState::Unseen; request_count];
    let mut executed_cases: usize = 0;
    let mut termination_reason: &'static str = "completed";
    let mut pending: Option<(u32, usize, &'static str)> = None;

    'run: while iteration < plan.iterations {
        if cursor >= request_count {
            iteration += 1;
            if iteration >= plan.iterations {
                break;
            }
            cursor = 0;
            positions.fill(PositionState::Unseen);
            continue;
        }
        if cancel.is_cancelled() {
            termination_reason = "cancelled";
            pending = Some((iteration, cursor, "run_cancelled"));
            break 'run;
        }
        if run_cancel.is_cancelled() || clock.now_ms() >= deadline_ms {
            termination_reason = "time_limit";
            pending = Some((iteration, cursor, "run_time_limit"));
            break 'run;
        }
        if executed_cases >= MAX_PLAN_CASES {
            termination_reason = "case_limit";
            pending = Some((iteration, cursor, "case_limit"));
            break 'run;
        }
        if executed_cases > 0 && plan.delay_ms > 0 {
            let now = clock.now_ms();
            if now >= deadline_ms {
                termination_reason = "time_limit";
                pending = Some((iteration, cursor, "run_time_limit"));
                break 'run;
            }
            let wait_ms = plan.delay_ms.min(deadline_ms.saturating_sub(now));
            let completed = clock.wait_ms(wait_ms, &run_cancel);
            if cancel.is_cancelled() {
                termination_reason = "cancelled";
                pending = Some((iteration, cursor, "run_cancelled"));
                break 'run;
            }
            if !completed || run_cancel.is_cancelled() || clock.now_ms() >= deadline_ms {
                termination_reason = "time_limit";
                pending = Some((iteration, cursor, "run_time_limit"));
                break 'run;
            }
        }

        let request = &resolved.requests[cursor];
        let key = (request.id.clone(), iteration);
        let occurrence = *occurrences.get(&key).unwrap_or(&0);
        occurrences.insert(key, occurrence + 1);
        let case_id = case_id(&resolved.collection.id, &request.id, iteration, occurrence);
        positions[cursor] = PositionState::Executed;
        executed_cases += 1;

        let case_started = clock.now_ms();
        let base_scope = scopes.clone();
        let mut attempt: u32 = 0;
        let mut attempt_flow: Option<NextRequest>;
        let mut final_outcome = loop {
            attempt += 1;
            attempt_flow = None;
            let outcome = run_attempt(
                request,
                iteration,
                occurrence,
                attempt,
                &base_scope,
                transport,
                &run_cancel,
                &mut observed,
                &mut attempt_flow,
                &mut legacy_postman_used,
            );
            let retryable = matches!(outcome.end, AttemptEnd::Failed | AttemptEnd::Error { .. });
            if retryable
                && attempt < plan.max_attempts
                && !cancel.is_cancelled()
                && !run_cancel.is_cancelled()
                && clock.now_ms() < deadline_ms
            {
                continue;
            }
            break outcome;
        };
        let now = clock.now_ms();
        let duration_ms = now.saturating_sub(case_started);
        let deadline_expired =
            !cancel.is_cancelled() && (run_cancel.is_cancelled() || now >= deadline_ms);
        let (mut status, mut reason, mut error) = if deadline_expired {
            (
                CaseStatus::Error,
                Some("run_time_limit".to_string()),
                Some(ErrorInfo {
                    code: "run_time_limit".to_string(),
                    phase: ErrorPhase::Control,
                    message: Some("run wall-clock budget exceeded".to_string()),
                }),
            )
        } else {
            match final_outcome.end {
                AttemptEnd::Passed => (CaseStatus::Passed, None, None),
                AttemptEnd::Failed => (
                    CaseStatus::Failed,
                    Some("assertion_failed".to_string()),
                    None,
                ),
                AttemptEnd::Error {
                    code,
                    phase,
                    message,
                } => (
                    CaseStatus::Error,
                    Some(code.clone()),
                    Some(ErrorInfo {
                        code,
                        phase,
                        message: Some(message),
                    }),
                ),
                AttemptEnd::Cancelled => {
                    (CaseStatus::Cancelled, Some("cancelled".to_string()), None)
                }
            }
        };
        let tainted = final_outcome.tainted;
        let response_summary = final_outcome.response.as_ref().map(response_summary);

        let mut next_cursor = cursor + 1;
        let mut stop_requested = false;
        if matches!(status, CaseStatus::Passed | CaseStatus::Failed) {
            if let Some(flow) = attempt_flow.take() {
                match flow {
                    NextRequest::Stop => stop_requested = true,
                    NextRequest::Target(target) => {
                        let by_id = resolved
                            .requests
                            .iter()
                            .position(|candidate| candidate.id == target);
                        let matched = match by_id {
                            Some(index) => Ok(index),
                            None => {
                                let mut named = resolved
                                    .requests
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, candidate)| candidate.name == target)
                                    .map(|(index, _)| index);
                                match (named.next(), named.next()) {
                                    (Some(index), None) => Ok(index),
                                    (Some(_), Some(_)) => Err("next_request_ambiguous"),
                                    _ => Err("next_request_not_found"),
                                }
                            }
                        };
                        match matched {
                            Ok(index) => next_cursor = index,
                            Err(code) => {
                                let message = if code == "next_request_ambiguous" {
                                    "setNextRequest matched multiple requests by display name"
                                } else {
                                    "setNextRequest did not match any request id or display name"
                                };
                                status = CaseStatus::Error;
                                reason = Some(code.to_string());
                                error = Some(ErrorInfo {
                                    code: code.to_string(),
                                    phase: ErrorPhase::Control,
                                    message: Some(message.to_string()),
                                });
                                next_cursor = cursor + 1;
                            }
                        }
                    }
                }
            }
        }

        let (response_preview, preview_reason) =
            if let Some(response) = final_outcome.response.as_ref() {
                let secret_values = base_scope.effective_secret_values();
                compute_preview(response, &status, plan, tainted, &secret_values)
            } else {
                (None, Some("capture_policy".to_string()))
            };
        if matches!(status, CaseStatus::Passed | CaseStatus::Failed) {
            if let Some(committed) = final_outcome.committed_scope.take() {
                scopes = committed;
            }
        }
        cases.push(CaseResult {
            case_id,
            collection_id: resolved.collection.id.clone(),
            request_id: request.id.clone(),
            iteration,
            occurrence,
            status: status.clone(),
            reason: reason.clone(),
            attempts: attempt,
            retries: attempt.saturating_sub(1),
            duration_ms,
            assertions: final_outcome.assertions,
            response: response_summary,
            response_preview,
            preview_omitted_reason: preview_reason,
            error,
            secret_taint: tainted,
        });

        if status == CaseStatus::Error && reason.as_deref() == Some("run_time_limit") {
            termination_reason = "time_limit";
            pending = Some((iteration, cursor + 1, "run_time_limit"));
            break 'run;
        }
        let has_remaining = cursor + 1 < request_count || iteration + 1 < plan.iterations;
        if cancel.is_cancelled() && (status == CaseStatus::Cancelled || has_remaining) {
            termination_reason = "cancelled";
            pending = Some((iteration, cursor + 1, "run_cancelled"));
            break 'run;
        }
        if matches!(status, CaseStatus::Failed | CaseStatus::Error)
            && plan.failure_policy == FailurePolicy::Bail
        {
            termination_reason = "bail";
            pending = Some((iteration, cursor + 1, "bail"));
            break 'run;
        }
        if stop_requested {
            termination_reason = "next_request_stop";
            break 'run;
        }
        if next_cursor > cursor + 1 {
            for position in &mut positions[cursor + 1..next_cursor] {
                if *position == PositionState::Unseen {
                    *position = PositionState::JumpedOver;
                }
            }
        }
        cursor = next_cursor;
    }

    if let Some((fill_iteration, fill_start, fill_reason)) = pending {
        for (request, position) in resolved.requests.iter().zip(&positions).skip(fill_start) {
            if *position == PositionState::Unseen {
                let materialized = materialize_skipped(
                    &mut occurrences,
                    &resolved.collection.id,
                    &request.id,
                    fill_iteration,
                    fill_reason,
                );
                cases.push(materialized);
            }
        }
        for future_iteration in fill_iteration + 1..plan.iterations {
            for request in &resolved.requests {
                let materialized = materialize_skipped(
                    &mut occurrences,
                    &resolved.collection.id,
                    &request.id,
                    future_iteration,
                    fill_reason,
                );
                cases.push(materialized);
            }
        }
    }

    let status = if termination_reason == "cancelled" {
        RunStatus::Cancelled
    } else if matches!(termination_reason, "bail" | "case_limit" | "time_limit")
        || cases
            .iter()
            .any(|case| matches!(case.status, CaseStatus::Failed | CaseStatus::Error))
    {
        RunStatus::Failed
    } else {
        RunStatus::Passed
    };
    let exit_code = match status {
        RunStatus::Passed => 0,
        RunStatus::Failed => 1,
        RunStatus::Cancelled => 3,
        RunStatus::Error => 4,
    };
    let mut summary = RunSummary {
        total: cases.len() as u32,
        passed: 0,
        failed: 0,
        error: 0,
        skipped: 0,
        cancelled: 0,
        attempts: 0,
        retries: 0,
        assertions: AssertionSummary {
            total: 0,
            passed: 0,
            failed: 0,
        },
    };
    for case in &cases {
        match case.status {
            CaseStatus::Passed => summary.passed += 1,
            CaseStatus::Failed => summary.failed += 1,
            CaseStatus::Error => summary.error += 1,
            CaseStatus::Skipped => summary.skipped += 1,
            CaseStatus::Cancelled => summary.cancelled += 1,
        }
        summary.attempts += case.attempts;
        summary.retries += case.retries;
        summary.assertions.total += case.assertions.len() as u32;
        summary.assertions.passed += case
            .assertions
            .iter()
            .filter(|assertion| assertion.status == "passed")
            .count() as u32;
        summary.assertions.failed += case
            .assertions
            .iter()
            .filter(|assertion| assertion.status == "failed")
            .count() as u32;
    }
    let duration_ms = clock.now_ms().saturating_sub(started_ms);
    let warnings = if legacy_postman_used {
        vec![RunWarning {
            code: "legacy_postman_api".to_string(),
            message: "postman.setNextRequest is a legacy alias; prefer pm.execution.setNextRequest"
                .to_string(),
        }]
    } else {
        Vec::new()
    };
    Ok(RunResult {
        duration_ms,
        status,
        exit_code,
        termination: Termination {
            reason: termination_reason.to_string(),
            message: None,
        },
        summary,
        cases,
        warnings,
        observed_requests: observed,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PositionState {
    Unseen,
    Executed,
    JumpedOver,
}

fn materialize_skipped(
    occurrences: &mut BTreeMap<(String, u32), u32>,
    collection_id: &str,
    request_id: &str,
    iteration: u32,
    reason: &str,
) -> CaseResult {
    let key = (request_id.to_string(), iteration);
    let occurrence = *occurrences.get(&key).unwrap_or(&0);
    occurrences.insert(key, occurrence + 1);
    skipped_case(
        case_id(collection_id, request_id, iteration, occurrence),
        collection_id,
        request_id,
        iteration,
        occurrence,
        reason,
    )
}

fn skipped_case(
    case_id: String,
    collection_id: &str,
    request_id: &str,
    iteration: u32,
    occurrence: u32,
    reason: &str,
) -> CaseResult {
    CaseResult {
        case_id,
        collection_id: collection_id.to_string(),
        request_id: request_id.to_string(),
        iteration,
        occurrence,
        status: CaseStatus::Skipped,
        reason: Some(reason.to_string()),
        attempts: 0,
        retries: 0,
        duration_ms: 0,
        assertions: Vec::new(),
        response: None,
        response_preview: None,
        preview_omitted_reason: Some("capture_policy".to_string()),
        error: None,
        secret_taint: false,
    }
}
