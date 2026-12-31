//! Tauri-facing owner for background Runner executions.
//!
//! The service only schedules and observes the shared kernel. Request
//! construction, cancellation, retry, time bounds and redaction stay in the
//! kernel; the service never duplicates that state machine. At most one run is
//! active at a time. Completed runs are retained until a replacement run
//! starts, so polling a run id cannot observe another run's progress.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::report::{commit_run_report, RecentRunHistory, RecentRunSummary, ReportFormat};
use crate::runner::{
    execute_plan_with_progress, validate_run_plan, RunPlan, RunResult, RunnerClock,
    RunnerTransport, SystemClock, WorkspaceSnapshot,
};
use crate::runner_progress::{RunProgress, RunProgressSnapshot, DEFAULT_PROGRESS_CAPACITY};

const RUNNER_INTERNAL_EXIT: u8 = 4;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunnerStartError {
    pub code: String,
    pub message: String,
}

impl RunnerStartError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for RunnerStartError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for RunnerStartError {}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunnerStarted {
    pub run_id: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunnerCancelled {
    pub run_id: String,
    /// `true` when this call requested cancellation of a still-running run;
    /// `false` when the run was already terminal (idempotent no-op).
    pub accepted: bool,
}

/// Optional report destinations for one GUI run. Paths are supplied by the
/// user through a native save dialog; they are not stored in application data.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct RunnerReportOptions {
    pub json_path: Option<String>,
    pub junit_path: Option<String>,
    pub html_path: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunnerPhase {
    Running,
    Cancelling,
    Completed,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunnerFailure {
    pub code: String,
    pub message: String,
    pub exit_code: u8,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunnerSnapshot {
    pub run_id: String,
    pub phase: RunnerPhase,
    pub progress: RunProgressSnapshot,
    pub result: Option<RunResult>,
    pub failure: Option<RunnerFailure>,
}

type OutcomeSlot = Arc<Mutex<Option<Result<RunResult, RunnerFailure>>>>;
type TransportFactory =
    Arc<dyn Fn() -> Result<Box<dyn RunnerTransport>, String> + Send + Sync + 'static>;

struct ActiveRun {
    run_id: String,
    cancel: CancellationToken,
    progress: Arc<RunProgress>,
    outcome: OutcomeSlot,
    worker: Option<JoinHandle<()>>,
}

impl ActiveRun {
    fn is_finished(&self) -> bool {
        self.worker
            .as_ref()
            .is_none_or(|worker| worker.is_finished())
    }

    fn outcome(&self) -> Option<Result<RunResult, RunnerFailure>> {
        lock_recover(&self.outcome).clone()
    }
}

impl Drop for ActiveRun {
    fn drop(&mut self) {
        // Dropping the service or replacing a finished run must not leave an
        // HTTP worker behind. Cancellation is idempotent for a finished run.
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Default)]
struct ServiceState {
    active: Option<ActiveRun>,
    next_run_number: u64,
}

/// Thread-safe background runner owner. It is cheap to place behind an `Arc`
/// or clone into Tauri application state.
pub struct RunnerService {
    state: Mutex<ServiceState>,
    transport_factory: TransportFactory,
    history: Arc<Mutex<RecentRunHistory>>,
}

impl Default for RunnerService {
    fn default() -> Self {
        Self::new()
    }
}

impl RunnerService {
    /// Production service using the same bounded HTTP adapter as the CLI.
    pub fn new() -> Self {
        Self::with_transport(crate::cli::new_runner_transport)
    }

    /// Testable constructor. The factory is invoked once on the runner worker
    /// thread for every accepted run, never on a Tauri command thread.
    pub fn with_transport<F>(factory: F) -> Self
    where
        F: Fn() -> Result<Box<dyn RunnerTransport>, String> + Send + Sync + 'static,
    {
        Self {
            state: Mutex::new(ServiceState::default()),
            transport_factory: Arc::new(factory),
            history: Arc::new(Mutex::new(RecentRunHistory::new())),
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, ServiceState> {
        lock_recover(&self.state)
    }

    /// Validate synchronously before any thread or transport is created, then
    /// start one detached worker. The returned run id is the only handle for
    /// progress, cancellation and the terminal result.
    pub fn start(
        &self,
        plan: RunPlan,
        workspace: WorkspaceSnapshot,
    ) -> Result<RunnerStarted, RunnerStartError> {
        self.start_with_reports(plan, workspace, RunnerReportOptions::default())
    }

    /// Start with optional report destinations. Path validation happens before
    /// the busy check or worker spawn. The report boundary and volatile history
    /// run in the worker before its terminal outcome becomes observable.
    pub fn start_with_reports(
        &self,
        plan: RunPlan,
        workspace: WorkspaceSnapshot,
        reports: RunnerReportOptions,
    ) -> Result<RunnerStarted, RunnerStartError> {
        validate_run_plan(&plan, &workspace)
            .map_err(|error| RunnerStartError::new(error.error_code, error.message))?;
        let report_targets = normalize_report_options(&reports)?;

        let mut state = self.lock_state();
        if let Some(active) = state.active.as_ref() {
            if !active.is_finished() {
                return Err(RunnerStartError::new(
                    "runner_busy",
                    "another runner execution is still active",
                ));
            }
        }
        // Replacing a terminal run joins its already-finished worker.
        drop(state.active.take());

        state.next_run_number = state.next_run_number.wrapping_add(1);
        let run_number = state.next_run_number;
        let run_id = format!("run-{run_number:016x}");
        let cancel = CancellationToken::new();
        let progress = Arc::new(RunProgress::new(DEFAULT_PROGRESS_CAPACITY));
        let outcome: OutcomeSlot = Arc::new(Mutex::new(None));

        let worker_cancel = cancel.clone();
        let worker_progress = Arc::clone(&progress);
        let worker_outcome = Arc::clone(&outcome);
        let worker_history = Arc::clone(&self.history);
        let worker_run_id = run_id.clone();
        let factory = Arc::clone(&self.transport_factory);
        let started_at_ms = SystemClock.now_ms();
        let worker = thread::Builder::new()
            .name("apilite-runner".to_string())
            .spawn(move || {
                let execution = catch_unwind(AssertUnwindSafe(|| {
                    let transport = match factory() {
                        Ok(transport) => transport,
                        Err(message) => {
                            return Err(RunnerFailure {
                                code: "runner_unavailable".to_string(),
                                message,
                                exit_code: RUNNER_INTERNAL_EXIT,
                            });
                        }
                    };
                    let mut result = execute_plan_with_progress(
                        &plan,
                        &workspace,
                        transport.as_ref(),
                        &SystemClock,
                        &worker_cancel,
                        &worker_progress,
                    )
                    .map_err(|error| RunnerFailure {
                        exit_code: error.exit_code(),
                        code: error.error_code.to_string(),
                        message: error.message,
                    })?;
                    let refs: Vec<(ReportFormat, &Path)> = report_targets
                        .iter()
                        .map(|(format, path)| (*format, path.as_path()))
                        .collect();
                    let mut history = lock_recover(&worker_history);
                    // Failure is already reflected in the result as
                    // Error/exit 4/report_write_failed and in history; the
                    // worker still completes with that diagnostic result.
                    let _ = commit_run_report(
                        &plan,
                        &mut result,
                        &worker_run_id,
                        started_at_ms,
                        &refs,
                        Some(&mut history),
                    );
                    drop(history);
                    Ok(result)
                }));
                let terminal = execution.unwrap_or_else(|_| {
                    Err(RunnerFailure {
                        code: "runner_panic".to_string(),
                        message: "runner execution failed unexpectedly".to_string(),
                        exit_code: RUNNER_INTERNAL_EXIT,
                    })
                });
                *lock_recover(&worker_outcome) = Some(terminal);
            })
            .map_err(|_| RunnerStartError::new("runner_unavailable", "failed to start runner"))?;

        state.active = Some(ActiveRun {
            run_id: run_id.clone(),
            cancel,
            progress,
            outcome,
            worker: Some(worker),
        });
        Ok(RunnerStarted { run_id })
    }

    /// Non-blocking snapshot of the identified run. `Err` is returned for a
    /// missing or replaced run id; an old terminal result is never relabelled.
    pub fn poll(&self, run_id: &str) -> Result<RunnerSnapshot, RunnerStartError> {
        let state = self.lock_state();
        let active = state.active.as_ref().ok_or_else(|| {
            RunnerStartError::new("runner_not_found", "no runner execution is available")
        })?;
        if active.run_id != run_id {
            return Err(RunnerStartError::new(
                "runner_not_found",
                "runner execution id is not current",
            ));
        }
        let outcome = active.outcome();
        let phase = if outcome.is_some() {
            RunnerPhase::Completed
        } else if active.cancel.is_cancelled() {
            RunnerPhase::Cancelling
        } else {
            RunnerPhase::Running
        };
        let (result, failure) = match outcome {
            Some(Ok(result)) => (Some(result), None),
            Some(Err(failure)) => (None, Some(failure)),
            None => (None, None),
        };
        Ok(RunnerSnapshot {
            run_id: active.run_id.clone(),
            phase,
            progress: active.progress.snapshot(),
            result,
            failure,
        })
    }

    /// Request cancellation. This only sets the kernel's cooperative token;
    /// the terminal state and exit code come from the kernel result.
    pub fn cancel(&self, run_id: &str) -> Result<RunnerCancelled, RunnerStartError> {
        let state = self.lock_state();
        let active = state.active.as_ref().ok_or_else(|| {
            RunnerStartError::new("runner_not_found", "no runner execution is available")
        })?;
        if active.run_id != run_id {
            return Err(RunnerStartError::new(
                "runner_not_found",
                "runner execution id is not current",
            ));
        }
        if active.outcome().is_some() {
            return Ok(RunnerCancelled {
                run_id: run_id.to_string(),
                accepted: false,
            });
        }
        active.cancel.cancel();
        Ok(RunnerCancelled {
            run_id: run_id.to_string(),
            accepted: true,
        })
    }

    /// Volatile, newest-first, bounded run summaries. Only completed report
    /// boundaries are recorded; polling never appends duplicate entries.
    pub fn history(&self) -> Vec<RecentRunSummary> {
        lock_recover(&self.history)
            .entries()
            .iter()
            .cloned()
            .collect()
    }

    /// Best-effort cancellation used during window close and process exit.
    pub fn cancel_all(&self) {
        if let Some(active) = self.lock_state().active.as_ref() {
            active.cancel.cancel();
        }
    }
}

impl Drop for RunnerService {
    fn drop(&mut self) {
        let active = self.lock_state().active.take();
        drop(active); // ActiveRun::drop cancels and joins outside the state lock.
    }
}

fn normalize_report_options(
    options: &RunnerReportOptions,
) -> Result<Vec<(ReportFormat, PathBuf)>, RunnerStartError> {
    let mut targets = Vec::with_capacity(3);
    for (format, path) in [
        (ReportFormat::Json, options.json_path.as_deref()),
        (ReportFormat::Junit, options.junit_path.as_deref()),
        (ReportFormat::Html, options.html_path.as_deref()),
    ] {
        let Some(path) = path else {
            continue;
        };
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Err(RunnerStartError::new(
                "runner_report_path_empty",
                "report destination path is empty",
            ));
        }
        if Path::new(trimmed).file_name().is_none() {
            return Err(RunnerStartError::new(
                "runner_report_path_invalid",
                "report destination must include a file name",
            ));
        }
        if targets
            .iter()
            .any(|(_, existing): &(ReportFormat, PathBuf)| {
                path_key(&existing.to_string_lossy()) == path_key(trimmed)
            })
        {
            return Err(RunnerStartError::new(
                "runner_report_path_duplicate",
                "report destinations must be distinct",
            ));
        }
        targets.push((format, PathBuf::from(trimmed)));
    }
    Ok(targets)
}

fn path_key(path: &str) -> String {
    // Windows destinations are case-insensitive and accept either separator;
    // lexical normalization catches equivalent spellings before the worker.
    let normalized = path.trim().replace('/', "\\");
    let prefix = if normalized.starts_with("\\\\") {
        "\\\\"
    } else if normalized.starts_with('\\') {
        "\\"
    } else {
        ""
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in normalized.split('\\') {
        match part {
            "" | "." => {}
            ".." if parts.len() > 1 && !parts.last().is_some_and(|p| p.ends_with(':')) => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    format!("{prefix}{}", parts.join("\\").to_lowercase())
}

fn lock_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
