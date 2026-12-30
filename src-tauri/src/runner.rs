//! Shared Runner execution kernel — first independently verifiable slice (v0.3.0).
//!
//! This module owns plan validation, variable resolution, request construction,
//! QuickJS pre-request/test execution, stable case/assertion ids and the minimal
//! in-memory result model. It deliberately has no Tauri, UI, CLI, database or
//! report-file code. `reportCommitted`, JUnit and report writers belong to the
//! later report slice; a successful return here only means the execution result
//! model was produced in memory.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::models::ScriptOutcome;
use crate::runner_progress::{RunProgress, RunProgressEventKind};

/// Hard execution bounds from ADR-0005. They are not configurable by callers.
pub const MAX_PLAN_CASES: usize = 10_000;
pub const MAX_ITERATIONS: u32 = 10_000;
pub const MAX_ATTEMPTS: u32 = 5;
pub const MAX_DELAY_MS: u64 = 60_000;
pub const MAX_RUN_TIMEOUT_MS: u64 = 1_800_000;
pub const MAX_CONCURRENCY: u32 = 1;
pub const MAX_PREVIEW_BYTES: u32 = 4_096;

/// Fixed replacement for free-text diagnostics produced by a case whose final
/// attempt read a secret (ADR-0005 §7.1). Stable ids, statuses, reason codes
/// and response metadata are intentionally kept.
pub const TAINTED_FREE_TEXT: &str = "[REDACTED: secret read]";

/// Per-string byte bound for names, errors and warnings after secret scrubbing.
pub const MAX_DIAGNOSTIC_TEXT_BYTES: usize = 1_024;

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
    /// Optional request-level authentication. The same rules as the desktop
    /// single-send path are applied to this snapshot; OAuth2 is not implemented
    /// by the runner and is rejected before transport.
    #[serde(default)]
    pub auth: RequestAuth,
    /// Optional UTF-8 body builder. Unsupported modes are rejected explicitly,
    /// never silently omitted.
    #[serde(default)]
    pub body: RequestBody,
    /// Explicit cookies declared with the snapshot. They are merged into one
    /// Cookie request header; a browser/persistent cookie jar is outside the
    /// pure kernel and must be supplied by an adapter in a later slice.
    #[serde(default)]
    pub cookies: Vec<CookiePair>,
    #[serde(default)]
    pub scripts: Scripts,
}

/// Auth fields mirror the single-send `AuthConfig` so a snapshot can be taken
/// without dropping fields. Only none/basic/bearer/apikey are implemented.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestAuth {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub add_to: Option<String>,
    #[serde(default)]
    pub token_url: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub audience: Option<String>,
}

/// Request body input mirroring the single-send body configuration.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestBody {
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub fields: Vec<KeyValue>,
    #[serde(default)]
    pub form: Vec<FormField>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub variables: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeyValue {
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormField {
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_form_kind")]
    pub kind: String,
    #[serde(default)]
    pub file_name: Option<String>,
}

fn default_form_kind() -> String {
    "text".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CookiePair {
    pub key: String,
    #[serde(default)]
    pub value: String,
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
    /// UTF-8 body bytes built from the documented request-body subset. It is
    /// intentionally omitted from the in-memory observed-request view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<Vec<u8>>,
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
    /// True once the adapter's report boundary completes successfully. A
    /// report write failure marks the result as Error/exit 4 and leaves this
    /// false. Results that have not crossed an adapter boundary start false.
    pub report_committed: bool,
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

    /// Mark the run after report serialization or file I/O failed. Internal/IO
    /// failures dominate every earlier outcome with exit code 4, while the
    /// original cases and summary stay observable for diagnosis. No report
    /// bytes are produced by this call.
    pub fn mark_report_write_failed(&mut self, message: Option<&str>) {
        self.status = RunStatus::Error;
        self.exit_code = 4;
        self.termination = Termination {
            reason: "report_write_failed".to_string(),
            message: message.map(|text| truncate_diagnostic(text, MAX_DIAGNOSTIC_TEXT_BYTES)),
        };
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
        self.lookup(key).flatten()
    }

    /// Distinguishes a missing key from an explicit tombstone. Dynamic
    /// variables are only generated for the former; a tombstone must suppress
    /// both lower scopes and the built-in dynamic fallback.
    fn lookup(&self, key: &str) -> Option<Option<&ScopeValue>> {
        for scope in [
            &self.runtime,
            &self.environment,
            &self.collection,
            &self.globals,
        ] {
            if let Some(slot) = scope.get(key) {
                return Some(slot.as_ref());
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

static DYNAMIC_RUN_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
struct DynamicState {
    seed: u64,
    counter: u64,
    now_ms: u64,
}

impl DynamicState {
    fn new(now_ms: u64) -> Self {
        let sequence = DYNAMIC_RUN_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        Self {
            // SplitMix64 below is deterministic for a given clock value and
            // process sequence; this keeps FixedClock tests repeatable in shape
            // while two runs do not intentionally reuse random values.
            seed: now_ms ^ sequence.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            counter: 0,
            now_ms,
        }
    }

    fn next_random(&mut self) -> u64 {
        self.counter = self.counter.wrapping_add(1);
        let mut z = self
            .seed
            .wrapping_add(self.counter.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// The same dynamic names understood by the desktop variable resolver.
    /// Unknown names are left untouched (not replaced with an empty string).
    fn generate(&mut self, name: &str) -> Option<String> {
        let value = match name {
            "$guid" | "$randomUUID" => uuid::Uuid::new_v4().to_string(),
            "$timestamp" => (self.now_ms / 1000).to_string(),
            "$isoTimestamp" => iso_timestamp(self.now_ms),
            "$randomInt" => (self.next_random() % 1000).to_string(),
            "$randomAlphaNumeric" => {
                const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
                let mut number = self.next_random();
                let mut out = String::with_capacity(8);
                for _ in 0..8 {
                    out.push(ALPHABET[(number % ALPHABET.len() as u64) as usize] as char);
                    number /= ALPHABET.len() as u64;
                }
                out
            }
            "$randomBoolean" => {
                if self.next_random() & 1 == 0 {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            "$randomEmail" => {
                let mut number = self.next_random();
                let mut suffix = String::with_capacity(6);
                for _ in 0..6 {
                    suffix.push(
                        b"abcdefghijklmnopqrstuvwxyz0123456789"[(number % 36) as usize] as char,
                    );
                    number /= 36;
                }
                format!("test_{suffix}@example.com")
            }
            "$randomFirstName" => {
                const VALUES: [&str; 5] = ["Alex", "Jordan", "Taylor", "Morgan", "Casey"];
                VALUES[(self.next_random() as usize) % VALUES.len()].to_string()
            }
            "$randomLastName" => {
                const VALUES: [&str; 5] = ["Lee", "Chen", "Smith", "Wang", "Garcia"];
                VALUES[(self.next_random() as usize) % VALUES.len()].to_string()
            }
            "$randomCity" => {
                const VALUES: [&str; 5] =
                    ["Shanghai", "Beijing", "Shenzhen", "Hangzhou", "Chengdu"];
                VALUES[(self.next_random() as usize) % VALUES.len()].to_string()
            }
            "$randomCountry" => {
                const VALUES: [&str; 5] = ["China", "Japan", "Germany", "Canada", "Brazil"];
                VALUES[(self.next_random() as usize) % VALUES.len()].to_string()
            }
            "$randomPhoneNumber" => {
                let prefix = 3 + self.next_random() % 6;
                let suffix = self.next_random() % 1_000_000_000;
                format!("1{prefix}{suffix:09}")
            }
            _ => return None,
        };
        Some(value)
    }
}

/// UTC ISO-8601 with millisecond precision, matching `Date.toISOString()` for
/// the non-negative Unix timestamps supported by the runner clock.
fn iso_timestamp(ms: u64) -> String {
    let seconds = ms / 1000;
    let days = (seconds / 86_400) as i64;
    let day_seconds = seconds % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        day_seconds / 3600,
        (day_seconds % 3600) / 60,
        day_seconds % 60,
        ms % 1000
    )
}

fn resolve_with_scopes(
    input: &str,
    scopes: &RunScopes,
    depth: u8,
    dynamic: &mut DynamicState,
) -> String {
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
            let original = &rest[start..start + 2 + end + 2];
            match scopes.lookup(name) {
                Some(Some(found)) => {
                    out.push_str(&resolve_with_scopes(
                        &found.value,
                        scopes,
                        depth + 1,
                        dynamic,
                    ));
                }
                Some(None) => out.push_str(original),
                None => {
                    if let Some(generated) = dynamic.generate(name) {
                        out.push_str(&generated);
                    } else {
                        out.push_str(original);
                    }
                }
            }
        } else {
            out.push_str(&rest[start..start + 2 + end + 2]);
        }
        rest = &after_open[end + 2..];
    }
    out.push_str(rest);
    out
}

fn resolve(input: &str, scopes: &RunScopes, dynamic: &mut DynamicState) -> String {
    resolve_with_scopes(input, scopes, 0, dynamic)
}

const URI_COMPONENT_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

struct BuiltRequest {
    request: RunnerRequest,
    /// Resolved credentials derived by auth/cookie construction. These are not
    /// written to variables; they only feed observation/preview redaction.
    derived_secrets: Vec<String>,
}

fn valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

fn valid_header_value(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b == b'\t' || (b >= 0x20 && b != 0x7f))
}

fn validate_headers(headers: &[HeaderPair]) -> Result<(), String> {
    for header in headers {
        if !valid_header_name(&header.key) {
            return Err("request contains an invalid HTTP header name".to_string());
        }
        if !valid_header_value(&header.value) {
            return Err(format!(
                "request header '{}' contains a control character",
                header.key
            ));
        }
    }
    Ok(())
}

fn has_header(headers: &[HeaderPair], name: &str) -> bool {
    headers
        .iter()
        .any(|header| header.key.eq_ignore_ascii_case(name))
}

fn set_header(headers: &mut Vec<HeaderPair>, name: &str, value: String) {
    if let Some(existing) = headers
        .iter_mut()
        .find(|header| header.key.eq_ignore_ascii_case(name))
    {
        existing.value = value;
    } else {
        headers.push(HeaderPair {
            key: name.to_string(),
            value,
        });
    }
}

fn ensure_content_type(headers: &mut Vec<HeaderPair>, content_type: &str) {
    if !content_type.is_empty() && !has_header(headers, "content-type") {
        headers.push(HeaderPair {
            key: "Content-Type".to_string(),
            value: content_type.to_string(),
        });
    }
}

/// Percent-encode one query component the same way as JavaScript's
/// `encodeURIComponent`, preserving any existing fragment after the query.
fn append_query_pair(url: &str, key: &str, value: &str) -> String {
    let (base, hash) = match url.find('#') {
        Some(index) => (&url[..index], &url[index..]),
        None => (url, ""),
    };
    let separator = if base.contains('?') {
        if base.ends_with('?') || base.ends_with('&') {
            ""
        } else {
            "&"
        }
    } else {
        "?"
    };
    format!(
        "{base}{separator}{}={}{hash}",
        utf8_percent_encode(key, URI_COMPONENT_SET),
        utf8_percent_encode(value, URI_COMPONENT_SET)
    )
}

/// Apply the single-send auth precedence: an existing header is replaced in
/// place (case-insensitively), API keys can instead be appended to the query.
/// Returns the credentials derived by this step for redaction only.
fn apply_auth(
    auth: &RequestAuth,
    scopes: &RunScopes,
    dynamic: &mut DynamicState,
    headers: &mut Vec<HeaderPair>,
    url: &mut String,
) -> Result<Vec<String>, String> {
    let kind = if auth.kind.trim().is_empty() {
        "none"
    } else {
        auth.kind.as_str()
    };
    let mut secrets = Vec::new();
    match kind {
        "none" => {}
        "basic" => {
            let username = resolve(auth.username.as_deref().unwrap_or(""), scopes, dynamic);
            let password = resolve(auth.password.as_deref().unwrap_or(""), scopes, dynamic);
            let raw = format!("{username}:{password}");
            let encoded = STANDARD.encode(raw.as_bytes());
            set_header(headers, "Authorization", format!("Basic {encoded}"));
            if !raw.is_empty() && (!username.is_empty() || !password.is_empty()) {
                secrets.push(raw);
            }
            if !password.is_empty() {
                secrets.push(password);
            }
            secrets.push(encoded);
        }
        "bearer" => {
            let token = resolve(auth.token.as_deref().unwrap_or(""), scopes, dynamic);
            set_header(headers, "Authorization", format!("Bearer {token}"));
            if !token.is_empty() {
                secrets.push(token);
            }
        }
        "apikey" => {
            let key = resolve(auth.key.as_deref().unwrap_or(""), scopes, dynamic);
            let value = resolve(auth.value.as_deref().unwrap_or(""), scopes, dynamic);
            if !key.is_empty() {
                if auth.add_to.as_deref() == Some("query") {
                    *url = append_query_pair(url, &key, &value);
                } else {
                    set_header(headers, &key, value.clone());
                }
                if !value.is_empty() {
                    secrets.push(value);
                }
            }
        }
        "oauth2" => {
            return Err(
                "unsupported authentication type 'oauth2': interactive token acquisition is not implemented in the runner kernel"
                    .to_string(),
            );
        }
        other => {
            return Err(format!(
                "unsupported authentication type: {other}; supported types: none, basic, bearer, apikey"
            ));
        }
    }
    Ok(secrets)
}

/// Merge explicit cookie declarations with any existing Cookie headers into
/// one deterministic `name=value; name2=value2` header. This is a header
/// construction rule only: cookie-jar persistence and Set-Cookie handling are
/// transport/adapter responsibilities outside this kernel slice.
fn apply_cookies(
    cookies: &[CookiePair],
    scopes: &RunScopes,
    dynamic: &mut DynamicState,
    headers: &mut Vec<HeaderPair>,
) -> Result<Vec<String>, String> {
    let mut secrets = Vec::new();
    for header in headers
        .iter()
        .filter(|h| h.key.eq_ignore_ascii_case("cookie"))
    {
        for segment in header.value.split(';') {
            if let Some((_, value)) = segment.trim().split_once('=') {
                if !value.trim().is_empty() {
                    secrets.push(value.trim().to_string());
                }
            }
        }
    }
    let mut declared = Vec::with_capacity(cookies.len());
    for cookie in cookies {
        let resolved_key = resolve(&cookie.key, scopes, dynamic);
        let key = resolved_key.trim();
        if !valid_header_name(key) {
            return Err(format!(
                "cookie name '{}' is not a valid cookie token",
                resolved_key
            ));
        }
        let value = resolve(&cookie.value, scopes, dynamic);
        if value
            .bytes()
            .any(|b| b == b';' || b == b'\r' || b == b'\n' || b == 0)
        {
            return Err(format!(
                "cookie '{}' contains a forbidden delimiter or control character",
                key
            ));
        }
        if !value.is_empty() {
            secrets.push(value.clone());
        }
        declared.push(format!("{key}={value}"));
    }
    if declared.is_empty() {
        return Ok(secrets);
    }
    let mut first_index = None;
    let mut merged = Vec::new();
    for (index, header) in headers.iter().enumerate() {
        if header.key.eq_ignore_ascii_case("cookie") {
            if first_index.is_none() {
                first_index = Some(index);
            }
            if !header.value.trim().is_empty() {
                merged.push(header.value.trim().to_string());
            }
        }
    }
    merged.extend(declared);
    let combined = merged.join("; ");
    if let Some(index) = first_index {
        let mut rebuilt = Vec::with_capacity(headers.len());
        for (position, header) in headers.drain(..).enumerate() {
            if position == index {
                rebuilt.push(HeaderPair {
                    key: "Cookie".to_string(),
                    value: combined.clone(),
                });
            } else if !header.key.eq_ignore_ascii_case("cookie") {
                rebuilt.push(header);
            }
        }
        *headers = rebuilt;
    } else {
        headers.push(HeaderPair {
            key: "Cookie".to_string(),
            value: combined,
        });
    }
    Ok(secrets)
}

fn build_body(
    body: &RequestBody,
    scopes: &RunScopes,
    dynamic: &mut DynamicState,
    headers: &mut Vec<HeaderPair>,
) -> Result<Option<Vec<u8>>, String> {
    let mode = if body.mode.is_empty() {
        "none"
    } else {
        body.mode.as_str()
    };
    let text_body = |content: &Option<String>,
                     scopes: &RunScopes,
                     dynamic: &mut DynamicState|
     -> String { resolve(content.as_deref().unwrap_or(""), scopes, dynamic) };
    let bytes = match mode {
        "none" => return Ok(None),
        "raw" => {
            let source = body
                .content_type
                .as_deref()
                .filter(|value| !value.is_empty())
                .unwrap_or("text/plain");
            let content_type = resolve(source, scopes, dynamic);
            let content = text_body(&body.content, scopes, dynamic);
            ensure_content_type(headers, &content_type);
            content
        }
        "json" | "xml" | "html" => {
            let content_type = match mode {
                "json" => "application/json",
                "xml" => "application/xml",
                _ => "text/html",
            };
            let content = text_body(&body.content, scopes, dynamic);
            ensure_content_type(headers, content_type);
            content
        }
        "urlencoded" => {
            let mut serializer = url::form_urlencoded::Serializer::new(String::new());
            for field in body.fields.iter().filter(|field| field.enabled) {
                let key = resolve(&field.key, scopes, dynamic);
                let value = resolve(&field.value, scopes, dynamic);
                serializer.append_pair(&key, &value);
            }
            ensure_content_type(headers, "application/x-www-form-urlencoded");
            serializer.finish()
        }
        "formdata" | "binary" | "graphql" => {
            return Err(format!(
                "unsupported request body mode '{mode}': file/multipart/binary/GraphQL bodies are outside the runner request-construction slice"
            ));
        }
        other => {
            return Err(format!("unknown request body mode: {other}"));
        }
    };
    Ok(Some(bytes.into_bytes()))
}

fn build_request(
    doc: &RequestDoc,
    scopes: &RunScopes,
    dynamic: &mut DynamicState,
) -> Result<BuiltRequest, String> {
    let method = resolve(&doc.method, scopes, dynamic)
        .trim()
        .to_ascii_uppercase();
    let valid_method = !method.is_empty()
        && method
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
    if !valid_method {
        return Err(format!(
            "invalid HTTP method after variable resolution: {method}"
        ));
    }
    let mut url = resolve(&doc.url, scopes, dynamic);
    if url.trim().is_empty() {
        return Err("request URL is empty after variable resolution".to_string());
    }
    if url.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return Err("request URL contains a control character".to_string());
    }
    let mut headers: Vec<HeaderPair> = doc
        .headers
        .iter()
        .map(|header| HeaderPair {
            key: resolve(&header.key, scopes, dynamic),
            value: resolve(&header.value, scopes, dynamic),
        })
        .collect();
    validate_headers(&headers)?;
    let mut derived_secrets = apply_auth(&doc.auth, scopes, dynamic, &mut headers, &mut url)?;
    derived_secrets.extend(apply_cookies(&doc.cookies, scopes, dynamic, &mut headers)?);
    let body = build_body(&doc.body, scopes, dynamic, &mut headers)?;
    validate_headers(&headers)?;
    Ok(BuiltRequest {
        request: RunnerRequest {
            request_id: doc.id.clone(),
            name: doc.name.clone(),
            method,
            url,
            headers,
            body,
        },
        derived_secrets,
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

fn is_sensitive_header_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "authorization" | "proxy-authorization" | "cookie" | "set-cookie"
    )
}

fn redact_observed_url(url: &str, secrets: &[String], derived: &[String]) -> String {
    let mut redacted = crate::privacy::scrub_secret_text(url, secrets);
    // The shared privacy scrubber deliberately skips secrets shorter than four
    // characters. Auth-derived values must never leak even when short, so
    // remove those only from the query portion to avoid corrupting the host.
    for secret in derived.iter().filter(|value| {
        !value.is_empty() && value.chars().count() < crate::privacy::MIN_SECRET_SCRUB_LEN
    }) {
        if let Some(query_start) = redacted.find('?') {
            let encoded = utf8_percent_encode(secret, URI_COMPONENT_SET).to_string();
            let (head, tail) = redacted.split_at(query_start);
            let scrubbed_tail = tail.replace(encoded.as_str(), "[REDACTED]");
            redacted = format!("{head}{scrubbed_tail}");
        }
    }
    redacted
}

fn redact_observed_header(
    name: &str,
    value: &str,
    secrets: &[String],
    derived: &[String],
) -> String {
    if is_sensitive_header_name(name) {
        return "[REDACTED]".to_string();
    }
    if derived.iter().any(|secret| secret == value) {
        return "[REDACTED]".to_string();
    }
    crate::privacy::scrub_secret_text(value, secrets)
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
    if request
        .url
        .bytes()
        .any(|b| b == b'\r' || b == b'\n' || b == 0)
    {
        return Err("pre-request script set a request URL with a control character".to_string());
    }
    validate_headers(&request.headers)?;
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
    attempt_started_ms: u64,
    cancel: &CancellationToken,
    observed: &mut Vec<ObservedRequest>,
    next_request: &mut Option<NextRequest>,
    legacy_postman_used: &mut bool,
    derived_out: &mut Vec<String>,
) -> AttemptOutcome {
    *next_request = None;
    derived_out.clear();
    // Use the case's already-sampled start timestamp instead of reading the
    // clock again here: existing cancellation tests model a cancel arriving
    // in exact clock-read gaps between attempts.
    let mut dynamic = DynamicState::new(attempt_started_ms);
    if cancel.is_cancelled() {
        return cancelled_outcome(Vec::new(), None, false);
    }
    let mut scopes = base_scope.clone();
    let mut tainted = false;

    // Pre-request scripts run before the final request is sent. Their writes
    // stay in this attempt and only commit if the final attempt completes.
    let mut preliminary = match build_request(doc, &scopes, &mut dynamic) {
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
        let initial = request_json(&preliminary.request);
        let mut secret_values = scopes.effective_secret_values();
        secret_values.extend(preliminary.derived_secrets.iter().cloned());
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
        preliminary = match build_request(doc, &scopes, &mut dynamic) {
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
            if let Err(message) =
                apply_request_mutation(&mut preliminary.request, &initial, updated)
            {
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

    let BuiltRequest {
        request,
        derived_secrets,
    } = preliminary;
    *derived_out = derived_secrets.clone();
    let mut observed_secrets = scopes.effective_secret_values();
    observed_secrets.extend(derived_secrets.iter().cloned());
    let observed_url = redact_observed_url(&request.url, &observed_secrets, &derived_secrets);
    observed.push(ObservedRequest {
        request_id: request.request_id.clone(),
        iteration,
        occurrence,
        attempt,
        method: request.method.clone(),
        url: observed_url,
        headers: request
            .headers
            .iter()
            .map(|h| {
                (
                    h.key.clone(),
                    redact_observed_header(&h.key, &h.value, &observed_secrets, &derived_secrets),
                )
            })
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
    let mut secret_values = scopes.effective_secret_values();
    secret_values.extend(derived_secrets.iter().cloned());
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

/// Truncate to at most `limit` bytes without splitting a UTF-8 code point.
pub(crate) fn truncate_diagnostic(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_string();
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn scrub_free_text(text: &str, secret_values: &[String], tainted: bool) -> String {
    if tainted {
        return TAINTED_FREE_TEXT.to_string();
    }
    let scrubbed = crate::privacy::scrub_secret_text(text, secret_values);
    truncate_diagnostic(&scrubbed, MAX_DIAGNOSTIC_TEXT_BYTES)
}

/// Apply ADR-0005 §7.1 to the free-text fields of one final case result. The
/// scrubbing list is the one effective for the final attempt (scope secrets and
/// credentials derived from them); it is applied before the 1024-byte bound.
fn sanitize_free_text(
    assertions: &mut [AssertionResult],
    error: &mut Option<ErrorInfo>,
    tainted: bool,
    secret_values: &[String],
) {
    for assertion in assertions.iter_mut() {
        assertion.name = scrub_free_text(&assertion.name, secret_values, tainted);
        if let Some(message) = assertion.error.as_mut() {
            *message = scrub_free_text(message, secret_values, tainted);
        }
    }
    if let Some(info) = error.as_mut() {
        if let Some(message) = info.message.as_mut() {
            *message = scrub_free_text(message, secret_values, tainted);
        }
    }
}

/// Execute one already-parsed plan against a snapshot. Validation is complete
/// before any transport call or script evaluation. The returned value is an
/// in-memory result model only; no report is written by this function.
pub fn validate_run_plan(plan: &RunPlan, workspace: &WorkspaceSnapshot) -> Result<(), ConfigError> {
    validate_plan(plan, workspace).map(|_| ())
}

pub fn execute_plan(
    plan: &RunPlan,
    workspace: &WorkspaceSnapshot,
    transport: &dyn RunnerTransport,
    clock: &dyn RunnerClock,
    cancel: &CancellationToken,
) -> Result<RunResult, ConfigError> {
    execute_plan_inner(plan, workspace, transport, clock, cancel, None)
}

/// Execute a plan while publishing sanitized lifecycle events to a bounded
/// progress buffer. The buffer is observation only: the kernel never blocks
/// on or calls a consumer, and a slow consumer causes only oldest-event loss.
pub fn execute_plan_with_progress(
    plan: &RunPlan,
    workspace: &WorkspaceSnapshot,
    transport: &dyn RunnerTransport,
    clock: &dyn RunnerClock,
    cancel: &CancellationToken,
    progress: &RunProgress,
) -> Result<RunResult, ConfigError> {
    execute_plan_inner(plan, workspace, transport, clock, cancel, Some(progress))
}

fn execute_plan_inner(
    plan: &RunPlan,
    workspace: &WorkspaceSnapshot,
    transport: &dyn RunnerTransport,
    clock: &dyn RunnerClock,
    cancel: &CancellationToken,
    progress: Option<&RunProgress>,
) -> Result<RunResult, ConfigError> {
    let resolved = validate_plan(plan, workspace)?;
    if let Some(progress) = progress {
        let planned_cases = resolved
            .requests
            .len()
            .saturating_mul(plan.iterations as usize);
        progress.begin_run(u32::try_from(planned_cases).unwrap_or(u32::MAX));
    }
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
    let mut seen_secret_values: Vec<String> = Vec::new();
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
        if let Some(progress) = progress {
            progress.push(RunProgressEventKind::CaseStarted {
                case_id: case_id.clone(),
                request_id: request.id.clone(),
                iteration,
                occurrence,
            });
        }
        let base_scope = scopes.clone();
        let mut attempt: u32 = 0;
        let mut attempt_flow: Option<NextRequest>;
        let mut final_derived_secrets: Vec<String> = Vec::new();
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
                case_started,
                &run_cancel,
                &mut observed,
                &mut attempt_flow,
                &mut legacy_postman_used,
                &mut final_derived_secrets,
            );
            let retryable = matches!(outcome.end, AttemptEnd::Failed | AttemptEnd::Error { .. });
            if retryable
                && attempt < plan.max_attempts
                && !cancel.is_cancelled()
                && !run_cancel.is_cancelled()
                && clock.now_ms() < deadline_ms
            {
                if let Some(progress) = progress {
                    progress.push(RunProgressEventKind::RetryScheduled {
                        case_id: case_id.clone(),
                        request_id: request.id.clone(),
                        iteration,
                        occurrence,
                        failed_attempt: attempt,
                        next_attempt: attempt + 1,
                    });
                }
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

        let mut secret_values = base_scope.effective_secret_values();
        secret_values.extend(final_derived_secrets.iter().cloned());
        seen_secret_values.extend(secret_values.iter().cloned());
        // All free-text diagnostics are scrubbed before their UTF-8 byte
        // truncation. A tainted case replaces them with one fixed marker so a
        // script cannot leak a sliced/concatenated secret through a name, an
        // assertion error or an error message.
        sanitize_free_text(
            &mut final_outcome.assertions,
            &mut error,
            tainted,
            &secret_values,
        );
        let (response_preview, preview_reason) =
            if let Some(response) = final_outcome.response.as_ref() {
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
        if let Some(progress) = progress {
            emit_case_finished(progress, cases.last().expect("just pushed case"));
        }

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
                if let Some(progress) = progress {
                    emit_case_finished(progress, &materialized);
                }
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
                if let Some(progress) = progress {
                    emit_case_finished(progress, &materialized);
                }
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
    let mut warnings = if legacy_postman_used {
        vec![RunWarning {
            code: "legacy_postman_api".to_string(),
            message: "postman.setNextRequest is a legacy alias; prefer pm.execution.setNextRequest"
                .to_string(),
        }]
    } else {
        Vec::new()
    };
    for warning in &mut warnings {
        warning.message = scrub_free_text(&warning.message, &seen_secret_values, false);
    }
    let result = RunResult {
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
        report_committed: false,
    };
    if let Some(progress) = progress {
        progress.push(RunProgressEventKind::RunFinished {
            status: result.status.clone(),
            exit_code: result.exit_code,
            termination_reason: result.termination.reason.clone(),
            summary: result.summary.clone(),
        });
    }
    Ok(result)
}

/// Only a fixed, closed set of reason codes is exposed through progress
/// events. Anything else (including transport error codes supplied by a
/// caller) is grouped under `error`, so this channel cannot become a path for
/// arbitrary diagnostics or secret text to leave the kernel.
fn emit_case_finished(progress: &RunProgress, case: &CaseResult) {
    let reason = progress_reason(&case.status, case.reason.as_deref());
    progress.push(RunProgressEventKind::CaseFinished {
        case_id: case.case_id.clone(),
        request_id: case.request_id.clone(),
        iteration: case.iteration,
        occurrence: case.occurrence,
        status: case.status.clone(),
        reason: reason.map(str::to_string),
        attempts: case.attempts,
    });
}

fn progress_reason(status: &CaseStatus, reason: Option<&str>) -> Option<&'static str> {
    match reason {
        Some("assertion_failed") => Some("assertion_failed"),
        Some("cancelled") => Some("cancelled"),
        Some("run_time_limit") => Some("run_time_limit"),
        Some("run_cancelled") => Some("run_cancelled"),
        Some("bail") => Some("bail"),
        Some("case_limit") => Some("case_limit"),
        Some("persistence_failed") => Some("persistence_failed"),
        Some("invalid_request") => Some("invalid_request"),
        Some("script_error") => Some("script_error"),
        Some("script_timeout") => Some("script_timeout"),
        Some("next_request_not_found") => Some("next_request_not_found"),
        Some("next_request_ambiguous") => Some("next_request_ambiguous"),
        None if *status == CaseStatus::Passed => None,
        Some("error") | None => match status {
            CaseStatus::Passed => None,
            CaseStatus::Error => Some("error"),
            CaseStatus::Failed => Some("assertion_failed"),
            CaseStatus::Cancelled => Some("cancelled"),
            CaseStatus::Skipped => Some("skipped"),
        },
        Some(_) => Some("error"),
    }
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
