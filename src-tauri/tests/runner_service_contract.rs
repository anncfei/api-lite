//! Contract tests for the Tauri-facing Runner service adapter.
//!
//! These exercise the real shared kernel through background workers: a normal
//! completion, synchronous validation, busy/cancel/replace identity and panic
//! containment. Progress is the kernel's bounded ring; the service never
//! rewrites results or terminal states.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use apilite_lib::runner::{
    AttemptMeta, RunPlan, RunStatus, RunnerRequest, RunnerTransport, TransportFailure,
    TransportResponse, WorkspaceSnapshot,
};
use apilite_lib::runner_progress::RunProgressEventKind;
use apilite_lib::runner_service::{
    RunnerPhase, RunnerReportOptions, RunnerService, RunnerSnapshot,
};
use serde_json::json;

fn workspace() -> WorkspaceSnapshot {
    serde_json::from_value(json!({
        "collections": [{
            "id": "col",
            "name": "Contract",
            "requests": [{
                "id": "req",
                "name": "Ping",
                "method": "GET",
                "url": "http://example.invalid/ping"
            }]
        }]
    }))
    .expect("workspace fixture")
}

fn plan() -> RunPlan {
    serde_json::from_value(json!({ "collectionId": "col" })).expect("plan fixture")
}

struct ImmediateTransport;

impl RunnerTransport for ImmediateTransport {
    fn send(
        &self,
        _request: &RunnerRequest,
        _meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, TransportFailure> {
        Ok(TransportResponse {
            status: 200,
            headers: Vec::new(),
            body: b"ok".to_vec(),
        })
    }
}

struct BlockingTransport {
    entered: Arc<Mutex<Option<Sender<()>>>>,
}

impl RunnerTransport for BlockingTransport {
    fn send(
        &self,
        _request: &RunnerRequest,
        meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, TransportFailure> {
        if let Some(entered) = self.entered.lock().expect("entered lock").take() {
            let _ = entered.send(());
        }
        loop {
            if meta.cancel.is_cancelled() {
                return Ok(TransportResponse {
                    status: 0,
                    headers: Vec::new(),
                    body: Vec::new(),
                });
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}

struct PanickingTransport;

impl RunnerTransport for PanickingTransport {
    fn send(
        &self,
        _request: &RunnerRequest,
        _meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, TransportFailure> {
        panic!("transport panic used to verify worker containment");
    }
}

fn wait_terminal(service: &RunnerService, run_id: &str) -> RunnerSnapshot {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let snapshot = service.poll(run_id).expect("current run");
        if snapshot.phase == RunnerPhase::Completed {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "runner did not reach a terminal state"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn completed_run_exposes_kernel_result_progress_and_idempotent_cancel() {
    let service = RunnerService::with_transport(|| Ok(Box::new(ImmediateTransport)));
    let started = service.start(plan(), workspace()).expect("start");
    assert_eq!(started.run_id, "run-0000000000000001");

    let done = wait_terminal(&service, &started.run_id);
    assert!(done.failure.is_none());
    let result = done.result.expect("terminal kernel result");
    assert_eq!(result.status, RunStatus::Passed);
    assert_eq!(result.exit_code, 0);
    assert_eq!(result.summary.total, 1);
    assert!(
        matches!(
            done.progress.events.last().map(|event| &event.event),
            Some(RunProgressEventKind::RunFinished { .. })
        ),
        "progress must include the kernel terminal event"
    );

    let cancelled = service.cancel(&started.run_id).expect("cancel lookup");
    assert!(
        !cancelled.accepted,
        "a terminal run cannot be cancelled again"
    );
}

#[test]
fn busy_cancel_and_replacement_never_relabel_a_run() {
    let (entered_tx, entered_rx) = mpsc::channel::<()>();
    let entered = Arc::new(Mutex::new(Some(entered_tx)));
    let calls = Arc::new(AtomicUsize::new(0));
    let factory_calls = Arc::clone(&calls);
    let service = RunnerService::with_transport(move || {
        if factory_calls.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(Box::new(BlockingTransport {
                entered: Arc::clone(&entered),
            }))
        } else {
            Ok(Box::new(ImmediateTransport))
        }
    });

    let first = service.start(plan(), workspace()).expect("first start");
    entered_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("worker reached transport");

    let busy = service
        .start(plan(), workspace())
        .expect_err("second start");
    assert_eq!(busy.code, "runner_busy");

    let cancel = service.cancel(&first.run_id).expect("cancel running run");
    assert!(cancel.accepted);
    let first_done = wait_terminal(&service, &first.run_id);
    assert_eq!(
        first_done.result.expect("cancelled result").status,
        RunStatus::Cancelled
    );
    assert!(!service.cancel(&first.run_id).expect("late cancel").accepted);

    let second = service
        .start(plan(), workspace())
        .expect("replacement start");
    assert_ne!(second.run_id, first.run_id);
    let second_done = wait_terminal(&service, &second.run_id);
    assert_eq!(
        second_done.result.expect("second result").status,
        RunStatus::Passed
    );
    assert_eq!(
        service
            .poll(&first.run_id)
            .expect_err("replaced id is stale")
            .code,
        "runner_not_found"
    );
}

#[test]
fn invalid_plan_is_rejected_before_spawning_or_consuming_an_id() {
    let service = RunnerService::with_transport(|| Ok(Box::new(ImmediateTransport)));
    let error = service
        .start(RunPlan::default(), workspace())
        .expect_err("missing collection must be rejected");
    assert!(!error.code.is_empty());
    assert_eq!(
        service
            .poll("run-0000000000000001")
            .expect_err("no worker was created")
            .code,
        "runner_not_found"
    );
    let started = service.start(plan(), workspace()).expect("valid start");
    assert_eq!(started.run_id, "run-0000000000000001");
}

#[test]
fn worker_panic_is_contained_as_a_stable_failure_not_a_live_run() {
    let service = RunnerService::with_transport(|| Ok(Box::new(PanickingTransport)));
    let started = service.start(plan(), workspace()).expect("start");
    let done = wait_terminal(&service, &started.run_id);
    assert!(done.result.is_none());
    let failure = done.failure.expect("contained failure");
    assert_eq!(failure.code, "runner_panic");
    assert_eq!(failure.exit_code, 4);
    assert!(
        !failure.message.contains("transport panic"),
        "panic payload must not be copied into the diagnostic"
    );
}

#[test]
fn report_commit_writes_all_targets_and_records_history_once() {
    let directory = tempfile::tempdir().expect("tempdir");
    let json_path = directory.path().join("report.json");
    let junit_path = directory.path().join("report.xml");
    let html_path = directory.path().join("report.html");
    let service = RunnerService::with_transport(|| Ok(Box::new(ImmediateTransport)));
    let started = service
        .start_with_reports(
            plan(),
            workspace(),
            RunnerReportOptions {
                json_path: Some(json_path.to_string_lossy().into_owned()),
                junit_path: Some(junit_path.to_string_lossy().into_owned()),
                html_path: Some(html_path.to_string_lossy().into_owned()),
            },
        )
        .expect("start with reports");

    let done = wait_terminal(&service, &started.run_id);
    let result = done.result.expect("terminal result");
    assert_eq!(result.status, RunStatus::Passed);
    assert!(result.report_committed);
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&json_path).expect("JSON report")).expect("JSON");
    assert_eq!(json["runId"], started.run_id);
    assert!(json.get("reportCommitted").is_none());
    assert!(std::fs::read_to_string(&junit_path)
        .expect("JUnit report")
        .starts_with("<?xml"));
    let html = std::fs::read_to_string(&html_path).expect("HTML report");
    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("Content-Security-Policy"));
    assert!(!html.to_ascii_lowercase().contains("<script"));

    let history = service.history();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].run_id, started.run_id);
    assert_eq!(history[0].status, RunStatus::Passed);
    assert_eq!(history[0].exit_code, 0);
    assert_eq!(history[0].summary.total, 1);

    // Polling is observational and never appends a duplicate summary.
    let _ = service.poll(&started.run_id).expect("poll");
    assert_eq!(service.history().len(), 1);

    // A later run with no report targets still crosses the commit boundary;
    // history keeps both summaries newest-first.
    let second = service.start(plan(), workspace()).expect("second run");
    let second_done = wait_terminal(&service, &second.run_id);
    assert!(second_done.result.expect("second result").report_committed);
    let history = service.history();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].run_id, second.run_id);
    assert_eq!(history[1].run_id, started.run_id);
}

#[test]
fn report_write_failure_is_terminal_error_exit_four_and_is_recorded() {
    let directory = tempfile::tempdir().expect("tempdir");
    let impossible = directory
        .path()
        .join("missing-parent")
        .join("nested")
        .join("report.json");
    let service = RunnerService::with_transport(|| Ok(Box::new(ImmediateTransport)));
    let started = service
        .start_with_reports(
            plan(),
            workspace(),
            RunnerReportOptions {
                json_path: Some(impossible.to_string_lossy().into_owned()),
                junit_path: None,
                html_path: None,
            },
        )
        .expect("start with invalid runtime destination");
    let done = wait_terminal(&service, &started.run_id);
    let result = done.result.expect("diagnostic result");
    assert_eq!(result.status, RunStatus::Error);
    assert_eq!(result.exit_code, 4);
    assert_eq!(result.termination.reason, "report_write_failed");
    assert!(result.termination.message.is_some());
    assert!(!result.report_committed);
    assert_eq!(
        result.summary.passed, 1,
        "original case counts stay visible"
    );
    assert!(!impossible.exists());

    let history = service.history();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].status, RunStatus::Error);
    assert_eq!(history[0].exit_code, 4);
}

#[test]
fn invalid_report_destinations_fail_before_the_worker_or_transport_is_created() {
    let calls = Arc::new(AtomicUsize::new(0));
    let factory_calls = Arc::clone(&calls);
    let service = RunnerService::with_transport(move || {
        factory_calls.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(ImmediateTransport))
    });

    let duplicate = service
        .start_with_reports(
            plan(),
            workspace(),
            RunnerReportOptions {
                json_path: Some(r"C:\Reports\same-report.out".to_string()),
                junit_path: Some(r"c:/reports/./SAME-REPORT.OUT".to_string()),
                html_path: None,
            },
        )
        .expect_err("duplicate destination");
    assert_eq!(duplicate.code, "runner_report_path_duplicate");

    let duplicate_html = service
        .start_with_reports(
            plan(),
            workspace(),
            RunnerReportOptions {
                json_path: Some(r"C:\Reports\same-report.out".to_string()),
                junit_path: None,
                html_path: Some(r"c:/reports/./SAME-REPORT.OUT".to_string()),
            },
        )
        .expect_err("duplicate destination");
    assert_eq!(duplicate_html.code, "runner_report_path_duplicate");

    let empty = service
        .start_with_reports(
            plan(),
            workspace(),
            RunnerReportOptions {
                json_path: Some("  ".to_string()),
                junit_path: None,
                html_path: None,
            },
        )
        .expect_err("empty destination");
    assert_eq!(empty.code, "runner_report_path_empty");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(service.history().is_empty());
    assert_eq!(
        service
            .poll("run-0000000000000001")
            .expect_err("no run")
            .code,
        "runner_not_found"
    );
}
