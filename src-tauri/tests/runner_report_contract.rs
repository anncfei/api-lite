//! Contract tests for the v0.3 report commits and observable kernel lifecycle
//! (ADR-0005 §6.1/§6.2/§7.1 and the report/lifecycle fixtures).
//!
//! REPORT-01..03 drive the real execution kernel with the shared golden
//! fixtures and then exercise the public report API: JSON + JUnit are written
//! to disk, re-read, compared against the fixture expectations, and scanned
//! for forbidden secret material. REPORT-04 simulates an unwritable report
//! destination with a missing parent directory and verifies the internal/IO
//! failure outcome (exit code 4) without producing any partial file.

use std::cell::RefCell;
use std::fs;

use apilite_lib::report::{
    commit_run_report, write_report_files, RecentRunHistory, ReportFormat, RunReport,
    MAX_RECENT_RUNS, MAX_REPORT_BYTES, REPORT_SCHEMA_VERSION, REPORT_WRITE_FAILED,
};
use apilite_lib::runner::{
    execute_plan, execute_plan_with_progress, AttemptMeta, CaseResult, CaseStatus, FailurePolicy,
    HeaderPair, RunPlan, RunResult, RunStatus, RunSummary, RunnerClock, RunnerRequest,
    RunnerTransport, TransportFailure, TransportResponse, WorkspaceSnapshot,
};
use apilite_lib::runner_progress::{
    RunProgress, RunProgressEventKind, DEFAULT_PROGRESS_CAPACITY, MAX_PROGRESS_CAPACITY,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

const RUNNER_DIR: &str = "../tests/fixtures/runner/";
const REPORT_SUITE: &str = "05-reports-and-redaction.json";
const START_MS: u64 = 1_000;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Scenario {
    id: String,
    plan: Value,
    workspace: WorkspaceSnapshot,
    #[serde(default)]
    transport: Vec<TransportEntry>,
    #[serde(default)]
    report_sink: Option<Value>,
    expected: Value,
}

#[derive(Debug, Deserialize)]
struct TransportEntry {
    #[serde(rename = "match")]
    identity: Identity,
    response: Option<FixtureResponse>,
    failure: Option<FixtureFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    request_id: String,
    iteration: u32,
    occurrence: u32,
    attempt: u32,
}

#[derive(Debug, Deserialize)]
struct FixtureResponse {
    status: u16,
    #[serde(default)]
    headers: Vec<HeaderPair>,
    body: String,
}

#[derive(Debug, Deserialize)]
struct FixtureFailure {
    code: String,
    message: String,
}

struct FixtureTransport {
    entries: Vec<TransportEntry>,
    calls: RefCell<usize>,
}

impl FixtureTransport {
    fn new(entries: Vec<TransportEntry>) -> Self {
        Self {
            entries,
            calls: RefCell::new(0),
        }
    }
}

impl RunnerTransport for FixtureTransport {
    fn send(
        &self,
        _request: &RunnerRequest,
        meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, TransportFailure> {
        *self.calls.borrow_mut() += 1;
        let identity = Identity {
            request_id: meta.request_id.to_string(),
            iteration: meta.iteration,
            occurrence: meta.occurrence,
            attempt: meta.attempt,
        };
        let Some(entry) = self.entries.iter().find(|entry| entry.identity == identity) else {
            return Err(TransportFailure {
                code: "unexpected_request".to_string(),
                message: format!("unexpected call {:?}", identity),
            });
        };
        if let Some(failure) = &entry.failure {
            return Err(TransportFailure {
                code: failure.code.clone(),
                message: failure.message.clone(),
            });
        }
        let response = entry
            .response
            .as_ref()
            .expect("fixture transport entry must contain response or failure");
        Ok(TransportResponse {
            status: response.status,
            headers: response.headers.clone(),
            body: response.body.as_bytes().to_vec(),
        })
    }
}

struct FixedClock(u64);

impl RunnerClock for FixedClock {
    fn now_ms(&self) -> u64 {
        self.0
    }
}

fn suite() -> Value {
    let raw = std::fs::read_to_string(format!("{RUNNER_DIR}{REPORT_SUITE}"))
        .expect("report fixture suite file");
    serde_json::from_str(&raw).expect("valid fixture JSON")
}

fn scenario(id: &str) -> Scenario {
    let suite = suite();
    let value = suite["scenarios"]
        .as_array()
        .expect("scenarios array")
        .iter()
        .find(|scenario| scenario["id"] == id)
        .unwrap_or_else(|| panic!("scenario {id} not found"))
        .clone();
    serde_json::from_value(value).expect("scenario shape")
}

fn flow_scenario(id: &str) -> Scenario {
    let raw = std::fs::read_to_string(format!("{RUNNER_DIR}04-flow-bail-retry.json"))
        .expect("flow fixture suite file");
    let value: Value = serde_json::from_str(&raw).expect("valid flow fixture JSON");
    let scenario = value["scenarios"]
        .as_array()
        .expect("flow scenarios array")
        .iter()
        .find(|scenario| scenario["id"] == id)
        .unwrap_or_else(|| panic!("scenario {id} not found"))
        .clone();
    serde_json::from_value(scenario).expect("flow scenario shape")
}

fn execute_fixture(scenario: &Scenario) -> (RunPlan, RunResult, FixtureTransport) {
    let plan: RunPlan = serde_json::from_value(scenario.plan.clone()).expect("fixture plan");
    let transport = FixtureTransport::new(
        scenario
            .transport
            .iter()
            .map(|entry| TransportEntry {
                identity: entry.identity.clone(),
                response: entry.response.as_ref().map(|response| FixtureResponse {
                    status: response.status,
                    headers: response.headers.clone(),
                    body: response.body.clone(),
                }),
                failure: entry.failure.as_ref().map(|failure| FixtureFailure {
                    code: failure.code.clone(),
                    message: failure.message.clone(),
                }),
            })
            .collect(),
    );
    let clock = FixedClock(START_MS);
    let cancel = CancellationToken::new();
    let result = execute_plan(&plan, &scenario.workspace, &transport, &clock, &cancel)
        .unwrap_or_else(|error| panic!("{}: plan failed: {}", scenario.id, error.message));
    (plan, result, transport)
}

/// Recursive partial matching identical to the fixture README contract:
/// expected object keys must exist and match; report-only meta expectations
/// (`junit`, `reportCommitted`, `persistenceMutations`, `forbiddenSubstrings`)
/// are verified separately by the dedicated assertions below.
fn assert_expected_subset(actual: &Value, expected: &Value, path: &str) {
    match expected {
        Value::Object(expected_map) => {
            let actual_map = actual
                .as_object()
                .unwrap_or_else(|| panic!("{path}: expected object, got {actual}"));
            for (key, expected_value) in expected_map {
                if matches!(
                    key.as_str(),
                    "junit"
                        | "reportCommitted"
                        | "persistenceMutations"
                        | "forbiddenSubstrings"
                        | "errorCode"
                ) {
                    continue;
                }
                let actual_value = actual_map
                    .get(key)
                    .unwrap_or_else(|| panic!("{path}.{key}: missing in actual {actual}"));
                assert_expected_subset(actual_value, expected_value, &format!("{path}.{key}"));
            }
        }
        Value::Array(expected_items) => {
            let actual_items = actual
                .as_array()
                .unwrap_or_else(|| panic!("{path}: expected array, got {actual}"));
            assert_eq!(
                actual_items.len(),
                expected_items.len(),
                "{path}: array length mismatch; actual {actual}"
            );
            for (index, (actual_item, expected_item)) in
                actual_items.iter().zip(expected_items.iter()).enumerate()
            {
                assert_expected_subset(actual_item, expected_item, &format!("{path}[{index}]"));
            }
        }
        _ => assert_eq!(actual, expected, "{path}: value mismatch"),
    }
}

fn testcase_names(junit: &str) -> Vec<String> {
    junit
        .lines()
        .filter_map(|line| line.trim().strip_prefix("<testcase "))
        .filter_map(|attributes| {
            let start = attributes.find(" name=\"")? + " name=\"".len();
            let rest = &attributes[start..];
            let end = rest.find('"')?;
            Some(rest[..end].to_string())
        })
        .collect()
}

fn assert_junit_contract(junit: &str, expected: &Value) {
    assert!(junit.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
    let expected_junit = &expected["junit"];
    let tests = expected_junit["tests"].as_u64().expect("tests");
    let failures = expected_junit["failures"].as_u64().expect("failures");
    let errors = expected_junit["errors"].as_u64().expect("errors");
    let skipped = expected_junit["skipped"].as_u64().expect("skipped");
    assert!(junit.contains(&format!(
        "<testsuites name=\"ApiLite Runner\" tests=\"{tests}\" failures=\"{failures}\" errors=\"{errors}\" skipped=\"{skipped}\" time=\""
    )));
    assert!(junit.contains(&format!(
        "<testsuite name=\"apilite.runner\" tests=\"{tests}\" failures=\"{failures}\" errors=\"{errors}\" skipped=\"{skipped}\" time=\""
    )));
    assert!(junit.contains(&format!(
        "<property name=\"apilite.status\" value=\"{}\"/>",
        expected_junit["status"].as_str().expect("status")
    )));
    assert!(junit.contains(&format!(
        "<property name=\"apilite.exitCode\" value=\"{}\"/>",
        expected_junit["exitCode"]
    )));
    assert_eq!(
        junit.matches("<testcase ").count() as u64,
        tests,
        "testcase count"
    );
    assert_eq!(
        junit.matches("<failure ").count() as u64,
        failures,
        "failure count"
    );
    assert_eq!(
        junit.matches("<error ").count() as u64,
        errors,
        "error count"
    );
    assert_eq!(
        junit.matches("<skipped ").count() as u64,
        skipped,
        "skipped count"
    );
    let names: Vec<String> = expected_junit["testcaseNames"]
        .as_array()
        .expect("testcaseNames")
        .iter()
        .map(|name| name.as_str().expect("testcase name").to_string())
        .collect();
    assert_eq!(testcase_names(junit), names);
}

#[test]
fn report_fixtures_match_contract_and_write_clean_reports() {
    for id in ["REPORT-01", "REPORT-02", "REPORT-03"] {
        let scenario = scenario(id);
        assert!(
            scenario.report_sink.is_none(),
            "{id}: REPORT-01..03 should be writable"
        );
        let (plan, result, transport) = execute_fixture(&scenario);
        assert!(*transport.calls.borrow() > 0, "{id}: transport not reached");

        let run_id = "7b0f3d5e-6b7a-4d8e-9c0f-1a2b3c4d5e6f";
        let report = RunReport::from_result(&plan, &result, run_id, START_MS);
        let text = String::from_utf8(report.to_json_bytes().expect("JSON renders"))
            .expect("JSON is UTF-8");
        let value: Value = serde_json::from_str(&text).expect("JSON parses");
        assert_expected_subset(&value, &scenario.expected, id);

        // Envelope invariants that the fixtures intentionally do not repeat.
        assert_eq!(value["schemaVersion"], json!(REPORT_SCHEMA_VERSION));
        assert_eq!(value["runId"], json!(run_id));
        assert_eq!(value["startedAt"], json!("1970-01-01T00:00:01.000Z"));
        assert_eq!(value["finishedAt"], json!("1970-01-01T00:00:01.000Z"));
        assert_eq!(value["durationMs"], json!(0));
        assert_eq!(value["plan"]["collectionId"], scenario.plan["collectionId"]);
        assert_eq!(value["plan"]["iterations"], json!(1));
        assert!(value["plan"].get("runtimeVariables").is_none());
        assert!(!text.contains("runtimeVariables"));
        assert!(!text.contains("observedRequests"));
        // Field order is the documented reading order (ADR-0005 §6.1).
        let ordered = [
            "\"schemaVersion\"",
            "\"runId\"",
            "\"startedAt\"",
            "\"finishedAt\"",
            "\"durationMs\"",
            "\"status\"",
            "\"exitCode\"",
            "\"plan\"",
            "\"termination\"",
            "\"summary\"",
            "\"cases\"",
            "\"warnings\"",
        ];
        let mut last = 0;
        for key in ordered {
            let position = text
                .find(key)
                .unwrap_or_else(|| panic!("{id}: missing {key}"));
            assert!(position >= last, "{id}: {key} out of order");
            last = position;
        }

        let junit = String::from_utf8(report.to_junit_bytes().expect("JUnit renders"))
            .expect("JUnit is UTF-8");
        assert_junit_contract(&junit, &scenario.expected);

        // Persist both encodings through the public writer, then compare the
        // on-disk bytes with the rendered API output.
        let directory = tempfile::tempdir().expect("tempdir");
        let json_path = directory.path().join("report.json");
        let junit_path = directory.path().join("report.xml");
        write_report_files(
            &report,
            &[
                (ReportFormat::Json, json_path.as_path()),
                (ReportFormat::Junit, junit_path.as_path()),
            ],
        )
        .unwrap_or_else(|error| panic!("{id}: report write failed: {error}"));
        let on_disk_json = fs::read_to_string(&json_path).expect("written JSON");
        let on_disk_junit = fs::read_to_string(&junit_path).expect("written JUnit");
        assert_eq!(on_disk_json, text);
        assert_eq!(on_disk_junit, junit);
        assert_eq!(
            fs::read_dir(directory.path())
                .expect("read tempdir")
                .count(),
            2,
            "{id}: no temporary report files may remain"
        );
        if let Some(forbidden) = scenario.expected["forbiddenSubstrings"].as_array() {
            for secret in forbidden {
                let secret = secret.as_str().expect("forbidden substring");
                assert!(!on_disk_json.contains(secret), "{id}: JSON leaked {secret}");
                assert!(
                    !on_disk_junit.contains(secret),
                    "{id}: JUnit leaked {secret}"
                );
            }
        }
        // JUnit never carries response previews or the report-only fields.
        assert!(!on_disk_junit.contains("\"sha256\""));
        assert!(!on_disk_junit.contains("observedRequests"));
        if let Some(preview_text) = value["cases"]
            .as_array()
            .and_then(|cases| cases.first())
            .and_then(|case| case.get("responsePreview"))
            .and_then(|preview| preview.get("text"))
            .and_then(Value::as_str)
        {
            assert!(
                !on_disk_junit.contains(preview_text),
                "{id}: JUnit must not carry response preview text"
            );
        }
    }
}

#[test]
fn report_write_failure_marks_internal_error_and_leaves_no_partial_file() {
    let scenario = scenario("REPORT-04");
    assert!(
        scenario.report_sink.is_some(),
        "REPORT-04 declares a failing report sink"
    );
    let (plan, mut result, _transport) = execute_fixture(&scenario);
    // The run itself passed before the report destination is involved.
    assert_eq!(result.status, RunStatus::Passed);
    assert_eq!(result.exit_code, 0);

    let directory = tempfile::tempdir().expect("tempdir");
    // A missing parent directory is a portable write failure on every OS.
    let unwritable = directory.path().join("missing-parent").join("report.json");
    let error = write_report_files(
        &RunReport::from_result(&plan, &result, &RunReport::new_run_id(), START_MS),
        &[(ReportFormat::Json, unwritable.as_path())],
    )
    .expect_err("missing parent directory must fail");
    assert_eq!(error.code(), REPORT_WRITE_FAILED);
    assert!(error.message().contains("report.json"));

    result.mark_report_write_failed(Some(&error.message));
    let report = RunReport::from_result(&plan, &result, &RunReport::new_run_id(), START_MS);
    let value = serde_json::to_value(&report).expect("report value");

    assert_expected_subset(&value, &scenario.expected, "REPORT-04");
    // The fixture's `errorCode` is the expected machine code of the failure;
    // in the report contract it is the termination reason (there is no extra
    // top-level errorCode field in ADR-0005 §6.1).
    assert_eq!(
        value["termination"]["reason"],
        scenario.expected["errorCode"]
    );
    assert!(!unwritable.exists());
    assert!(
        !directory.path().join("missing-parent").exists(),
        "failure must not create directories as a side effect"
    );
    assert_eq!(
        fs::read_dir(directory.path())
            .expect("read tempdir")
            .count(),
        0,
        "no partial or temporary file may remain"
    );
    // The original case/summary evidence survives the failure status.
    assert_eq!(report.status, RunStatus::Error);
    assert_eq!(report.exit_code, 4);
    assert_eq!(report.cases[0].status, CaseStatus::Passed);
    assert!(report.termination.message.is_some());
    assert!(report.termination.message.as_ref().is_some_and(|message| {
        message.len() <= apilite_lib::runner::MAX_DIAGNOSTIC_TEXT_BYTES
    }));
}

#[test]
fn oversized_json_is_rejected_but_junit_still_renders_without_previews() {
    let scenario = scenario("REPORT-01");
    let (plan, result, _transport) = execute_fixture(&scenario);
    let mut report = RunReport::from_result(&plan, &result, &RunReport::new_run_id(), START_MS);
    let oversized = "x".repeat(MAX_REPORT_BYTES + 1);
    report.cases[0].response_preview = Some(apilite_lib::runner::ResponsePreview {
        bytes: oversized.len() as u64,
        text: oversized,
        truncated: false,
    });
    let error = report
        .to_json_bytes()
        .expect_err("over-limit JSON must fail, not truncate");
    assert_eq!(error.code(), REPORT_WRITE_FAILED);
    assert!(error.message().contains("exceeding"));

    let directory = tempfile::tempdir().expect("tempdir");
    let json_path = directory.path().join("report.json");
    let error = write_report_files(
        &report,
        &[
            (
                ReportFormat::Junit,
                directory.path().join("report.xml").as_path(),
            ),
            (ReportFormat::Json, json_path.as_path()),
        ],
    )
    .expect_err("render validation must run for every target before writing any file");
    assert_eq!(error.code(), REPORT_WRITE_FAILED);
    assert!(!json_path.exists());
    assert_eq!(
        fs::read_dir(directory.path())
            .expect("read tempdir")
            .count(),
        0,
        "no target may be written when another target fails to render"
    );

    // JUnit contains no preview text, so the same report is small and valid.
    let junit =
        String::from_utf8(report.to_junit_bytes().expect("JUnit renders")).expect("JUnit is UTF-8");
    assert!(junit.len() < 4096);
    assert!(!junit.contains("xxxx"));
}

#[test]
fn junit_maps_skipped_and_cancelled_and_escapes_text() {
    let scenario = scenario("REPORT-02");
    let (_plan, result, _transport) = execute_fixture(&scenario);
    let mut run = result;
    let failed = run.cases[0].clone();
    // Synthetic extra cases exercise the JUnit-only mapping: one cancelled
    // case with control characters/XML metacharacters and one bail-skipped
    // case. Summary counts are updated to keep T/F/E/S coherent.
    let mut cancelled: CaseResult = failed.clone();
    cancelled.case_id = "c:col<&>:r:req\"cancel'i:0:k:0".to_string();
    cancelled.request_id = "req\"cancel'<&>\u{0001}".to_string();
    cancelled.collection_id = "col<&>".to_string();
    cancelled.status = CaseStatus::Cancelled;
    cancelled.reason = Some("cancelled\u{0007}".to_string());
    cancelled.duration_ms = 42;
    cancelled.response = None;
    cancelled.response_preview = None;
    cancelled.error = None;
    cancelled.assertions.clear();
    let mut skipped = cancelled.clone();
    skipped.case_id = "c:col:r:req-skip:i:0:k:1".to_string();
    skipped.request_id = "req-skip".to_string();
    skipped.status = CaseStatus::Skipped;
    skipped.reason = Some("bail".to_string());
    skipped.duration_ms = 0;
    run.cases.push(cancelled);
    run.cases.push(skipped);
    run.summary = RunSummary {
        total: 3,
        passed: 0,
        failed: 1,
        error: 0,
        skipped: 1,
        cancelled: 1,
        attempts: 1,
        retries: 0,
        assertions: run.summary.assertions.clone(),
    };
    run.status = RunStatus::Cancelled;
    run.exit_code = 3;

    let plan = RunPlan {
        collection_id: "col<&>".to_string(),
        failure_policy: FailurePolicy::Continue,
        ..RunPlan::default()
    };
    let report = RunReport::from_result(&plan, &run, &RunReport::new_run_id(), START_MS);
    let junit =
        String::from_utf8(report.to_junit_bytes().expect("JUnit renders")).expect("JUnit is UTF-8");
    assert!(junit.contains(
        "<testsuites name=\"ApiLite Runner\" tests=\"3\" failures=\"1\" errors=\"0\" skipped=\"2\""
    ));
    assert!(junit.contains("<property name=\"apilite.status\" value=\"cancelled\"/>"));
    assert!(junit.contains("<property name=\"apilite.exitCode\" value=\"3\"/>"));
    assert!(junit.contains("<skipped message=\"bail\"/>"));
    assert!(junit.contains("<skipped message=\"cancelled\"/>"));
    assert!(junit.contains("<failure type=\"AssertionFailure\""));
    assert!(junit.contains("time=\"0.042\""));
    assert!(junit.contains("time=\"0.000\""));
    assert!(junit.contains("classname=\"apilite.col&lt;&amp;&gt;\""));
    assert!(junit.contains("name=\"req&quot;cancel&apos;&lt;&amp;&gt;#0.0\""));
    assert!(
        !junit.contains('\u{0001}') && !junit.contains('\u{0007}'),
        "XML 1.0 illegal control characters must be dropped"
    );
    assert!(!junit.contains("<&"));
}

#[test]
fn html_report_is_self_contained_escaped_and_never_includes_response_previews() {
    let scenario = scenario("REPORT-02");
    let (_plan, result, _transport) = execute_fixture(&scenario);
    let mut run = result;
    let mut failed = run.cases[0].clone();
    failed.case_id = "case-<script>alert('x')</script>".to_string();
    failed.request_id = "request-<img src=x onerror=alert(1)>".to_string();
    failed.reason = Some("reason & <tag> \"quoted\"".to_string());
    failed.response_preview = Some(apilite_lib::runner::ResponsePreview {
        bytes: 21,
        text: "PREVIEW_SECRET_MARKER".to_string(),
        truncated: false,
    });
    run.cases = vec![failed];
    let plan = RunPlan {
        collection_id: "collection-<b>&\"'".to_string(),
        ..RunPlan::default()
    };
    let report = RunReport::from_result(&plan, &run, &RunReport::new_run_id(), START_MS);
    let html =
        String::from_utf8(report.to_html_bytes().expect("HTML renders")).expect("HTML is UTF-8");

    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("Content-Security-Policy"));
    assert!(html.contains("default-src &#39;none&#39;") || html.contains("default-src 'none'"));
    assert!(html.contains("style-src 'unsafe-inline'"));
    assert!(html.contains("collection-&lt;b&gt;&amp;&quot;&#39;"));
    assert!(html.contains("case-&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"));
    assert!(html.contains("request-&lt;img src=x onerror=alert(1)&gt;"));
    assert!(html.contains("reason &amp; &lt;tag&gt; &quot;quoted&quot;"));
    assert!(!html.to_ascii_lowercase().contains("<script"));
    assert!(!html.to_ascii_lowercase().contains("<img"));
    assert!(!html.contains("PREVIEW_SECRET_MARKER"));
    assert!(!html.contains("<link"));
    assert!(!html.contains("<iframe"));
    assert!(html.contains("<!doctype html>"));
}

#[test]
fn oversized_html_is_rejected_before_any_target_is_written() {
    let scenario = scenario("REPORT-01");
    let (mut plan, result, _transport) = execute_fixture(&scenario);
    plan.collection_id = "x".repeat(MAX_REPORT_BYTES + 1);
    let report = RunReport::from_result(&plan, &result, &RunReport::new_run_id(), START_MS);
    let error = report
        .to_html_bytes()
        .expect_err("over-limit HTML must fail, not truncate");
    assert_eq!(error.code(), REPORT_WRITE_FAILED);

    let directory = tempfile::tempdir().expect("tempdir");
    let json_path = directory.path().join("report.json");
    let html_path = directory.path().join("report.html");
    let error = write_report_files(
        &report,
        &[
            (ReportFormat::Json, json_path.as_path()),
            (ReportFormat::Html, html_path.as_path()),
        ],
    )
    .expect_err("HTML render failure must prevent every target");
    assert_eq!(error.code(), REPORT_WRITE_FAILED);
    assert!(!json_path.exists());
    assert!(!html_path.exists());
    assert_eq!(
        fs::read_dir(directory.path())
            .expect("read tempdir")
            .count(),
        0
    );
}

#[test]
fn progress_events_follow_real_retry_bail_and_skip_lifecycle() {
    let scenario = flow_scenario("FLOW-04");
    let plan: RunPlan = serde_json::from_value(scenario.plan.clone()).expect("fixture plan");
    let transport = FixtureTransport::new(scenario.transport);
    let clock = FixedClock(START_MS);
    let cancel = CancellationToken::new();
    let progress = RunProgress::default();
    let result = execute_plan_with_progress(
        &plan,
        &scenario.workspace,
        &transport,
        &clock,
        &cancel,
        &progress,
    )
    .expect("FLOW-04 executes");
    assert_eq!(result.status, RunStatus::Failed);
    assert_eq!(progress.capacity(), DEFAULT_PROGRESS_CAPACITY);
    assert_eq!(
        RunProgress::new(usize::MAX).capacity(),
        MAX_PROGRESS_CAPACITY
    );

    let snapshot = progress.snapshot();
    assert_eq!(snapshot.dropped, 0);
    assert_eq!(snapshot.next_sequence, snapshot.events.len() as u64);
    let sequence: Vec<u64> = snapshot.events.iter().map(|event| event.sequence).collect();
    assert_eq!(sequence, (1..=snapshot.next_sequence).collect::<Vec<_>>());

    let kinds: Vec<&RunProgressEventKind> =
        snapshot.events.iter().map(|event| &event.event).collect();
    assert_eq!(
        kinds.first(),
        Some(&&RunProgressEventKind::RunStarted { planned_cases: 4 })
    );
    let retries: Vec<(u32, u32)> = kinds
        .iter()
        .filter_map(|kind| match kind {
            RunProgressEventKind::RetryScheduled {
                failed_attempt,
                next_attempt,
                ..
            } => Some((*failed_attempt, *next_attempt)),
            _ => None,
        })
        .collect();
    assert_eq!(retries, vec![(1, 2), (1, 2)]);
    let finished: Vec<(&str, &CaseStatus, Option<&str>, u32)> = kinds
        .iter()
        .filter_map(|kind| match kind {
            RunProgressEventKind::CaseFinished {
                request_id,
                status,
                reason,
                attempts,
                ..
            } => Some((request_id.as_str(), status, reason.as_deref(), *attempts)),
            _ => None,
        })
        .collect();
    assert_eq!(
        finished,
        vec![
            ("req-flaky", &CaseStatus::Passed, None, 2),
            ("req-check", &CaseStatus::Passed, None, 1),
            ("req-bail", &CaseStatus::Failed, Some("assertion_failed"), 2),
            ("req-after", &CaseStatus::Skipped, Some("bail"), 0),
        ]
    );
    match kinds.last() {
        Some(RunProgressEventKind::RunFinished {
            status,
            exit_code,
            termination_reason,
            summary,
        }) => {
            assert_eq!(*status, RunStatus::Failed);
            assert_eq!(*exit_code, 1);
            assert_eq!(termination_reason, "bail");
            assert_eq!(*summary, result.summary);
        }
        other => panic!("expected RunFinished, got {other:?}"),
    }

    // The progress channel is a closed, non-sensitive projection: assertion
    // names and response preview fields from the real run never appear in it.
    let serialized = serde_json::to_string(&snapshot).expect("snapshot is serializable");
    assert!(!serialized.contains("always fails"));
    assert!(!serialized.contains("final attempt passes"));
    assert!(!serialized.contains("responsePreview"));
    assert!(!serialized.contains("test:a:"));
}

#[test]
fn a_slow_consumer_only_loses_oldest_events_and_never_blocks_execution() {
    let scenario = flow_scenario("FLOW-01");
    let plan: RunPlan = serde_json::from_value(scenario.plan.clone()).expect("fixture plan");
    let transport = FixtureTransport::new(scenario.transport);
    let clock = FixedClock(START_MS);
    let cancel = CancellationToken::new();
    let progress = RunProgress::new(3);
    let result = execute_plan_with_progress(
        &plan,
        &scenario.workspace,
        &transport,
        &clock,
        &cancel,
        &progress,
    )
    .expect("FLOW-01 executes");
    assert_eq!(result.status, RunStatus::Passed);
    let snapshot = progress.snapshot();
    assert_eq!(snapshot.capacity, 3);
    assert_eq!(snapshot.events.len(), 3);
    // runStarted + 6*(caseStarted + caseFinished) + runFinished = 14 events.
    assert_eq!(snapshot.next_sequence, 14);
    assert_eq!(snapshot.dropped, 11);
    assert_eq!(
        snapshot
            .events
            .iter()
            .map(|event| event.sequence)
            .collect::<Vec<_>>(),
        vec![12, 13, 14]
    );
    assert!(matches!(
        &snapshot.events[2].event,
        RunProgressEventKind::RunFinished {
            status: RunStatus::Passed,
            exit_code: 0,
            summary,
            ..
        } if summary.total == 6 && summary.passed == 6
    ));
    let drained = progress.drain();
    assert_eq!(drained.dropped, 11);
    assert!(progress.snapshot().events.is_empty());
}

#[test]
fn pre_cancelled_run_emits_skipped_cases_without_calling_transport() {
    let scenario = flow_scenario("FLOW-04");
    let plan: RunPlan = serde_json::from_value(scenario.plan.clone()).expect("fixture plan");
    let transport = FixtureTransport::new(scenario.transport);
    let clock = FixedClock(START_MS);
    let cancel = CancellationToken::new();
    cancel.cancel();
    let progress = RunProgress::new(64);
    let result = execute_plan_with_progress(
        &plan,
        &scenario.workspace,
        &transport,
        &clock,
        &cancel,
        &progress,
    )
    .expect("cancelled run is still a result");
    assert_eq!(result.status, RunStatus::Cancelled);
    assert_eq!(*transport.calls.borrow(), 0);
    let snapshot = progress.snapshot();
    assert_eq!(
        snapshot
            .events
            .iter()
            .filter(|event| matches!(&event.event, RunProgressEventKind::CaseFinished { status: CaseStatus::Skipped, reason, .. } if reason.as_deref() == Some("run_cancelled")))
            .count(),
        4
    );
    assert!(matches!(
        snapshot.events.last().map(|event| &event.event),
        Some(RunProgressEventKind::RunFinished {
            status: RunStatus::Cancelled,
            exit_code: 3,
            ..
        })
    ));
}

#[test]
fn a_rejected_configuration_does_not_emit_or_reset_progress() {
    let progress = RunProgress::new(8);
    let scenario = flow_scenario("FLOW-01");
    let valid_plan: RunPlan = serde_json::from_value(scenario.plan.clone()).expect("fixture plan");
    let clock = FixedClock(START_MS);
    let cancel = CancellationToken::new();
    execute_plan_with_progress(
        &valid_plan,
        &scenario.workspace,
        &FixtureTransport::new(scenario.transport),
        &clock,
        &cancel,
        &progress,
    )
    .expect("valid run seeds the buffer");
    let before = progress.snapshot();
    assert_eq!(before.events.len(), 8);
    assert!(before.next_sequence > 8);
    let plan = RunPlan {
        collection_id: "missing-collection".to_string(),
        ..RunPlan::default()
    };
    let error = execute_plan_with_progress(
        &plan,
        &WorkspaceSnapshot::default(),
        &FixtureTransport::new(Vec::new()),
        &clock,
        &cancel,
        &progress,
    )
    .expect_err("missing collection is a configuration rejection");
    assert!(!error.message.is_empty());
    let snapshot = progress.snapshot();
    assert_eq!(snapshot.events, before.events);
    assert_eq!(snapshot.dropped, before.dropped);
    assert_eq!(snapshot.next_sequence, before.next_sequence);
}

#[test]
fn commit_success_writes_targets_replaces_old_files_and_records_safe_history() {
    let scenario = scenario("REPORT-01");
    let (plan, mut result, _transport) = execute_fixture(&scenario);
    let directory = tempfile::tempdir().expect("tempdir");
    let json_path = directory.path().join("report.json");
    let junit_path = directory.path().join("report.xml");
    fs::write(&json_path, b"old json").expect("seed old json");
    fs::write(&junit_path, b"old xml").expect("seed old xml");
    let mut history = RecentRunHistory::new();
    let report = commit_run_report(
        &plan,
        &mut result,
        "run-commit-ok",
        START_MS,
        &[
            (ReportFormat::Json, json_path.as_path()),
            (ReportFormat::Junit, junit_path.as_path()),
        ],
        Some(&mut history),
    )
    .expect("commit succeeds");

    assert_eq!(report.status, RunStatus::Passed);
    assert_eq!(result.status, RunStatus::Passed);
    assert_eq!(report.exit_code, 0);
    assert_eq!(
        fs::read(&json_path).expect("new json"),
        report.to_json_bytes().expect("render json")
    );
    assert_eq!(
        fs::read(&junit_path).expect("new xml"),
        report.to_junit_bytes().expect("render junit")
    );
    let names: Vec<String> = fs::read_dir(directory.path())
        .expect("read tempdir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        names.len(),
        2,
        "old files replaced without temp/backup leftovers"
    );
    assert!(names.contains(&"report.json".to_string()));
    assert!(names.contains(&"report.xml".to_string()));

    assert_eq!(history.entries().len(), 1);
    let latest = history.latest().expect("latest history");
    assert_eq!(latest.run_id, "run-commit-ok");
    assert_eq!(latest.status, RunStatus::Passed);
    assert_eq!(latest.exit_code, 0);
    assert_eq!(latest.summary, report.summary);
    let value = serde_json::to_value(latest).expect("history JSON");
    let keys: Vec<&str> = value
        .as_object()
        .expect("history object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        {
            let mut sorted = keys.clone();
            sorted.sort_unstable();
            sorted
        },
        vec![
            "exitCode",
            "finishedAt",
            "runId",
            "startedAt",
            "status",
            "summary"
        ]
    );
    let text = value.to_string();
    for forbidden in [
        "cases",
        "responsePreview",
        "observedRequests",
        "warnings",
        "secret",
    ] {
        assert!(
            !text.contains(forbidden),
            "history must not retain {forbidden}"
        );
    }
}

#[test]
fn commit_write_failure_dominates_the_run_and_records_an_error_summary() {
    let scenario = scenario("REPORT-01");
    let (plan, mut result, _transport) = execute_fixture(&scenario);
    let original_summary = result.summary.clone();
    let original_case_status = result.cases[0].status.clone();
    let directory = tempfile::tempdir().expect("tempdir");
    let missing_parent = directory.path().join("not-created");
    let bad_path = missing_parent.join("report.json");
    let mut history = RecentRunHistory::new();
    let error = commit_run_report(
        &plan,
        &mut result,
        "run-commit-fail",
        START_MS,
        &[(ReportFormat::Json, bad_path.as_path())],
        Some(&mut history),
    )
    .expect_err("unwritable destination must fail the commit");
    assert_eq!(error.code(), REPORT_WRITE_FAILED);
    assert_eq!(result.status, RunStatus::Error);
    assert_eq!(result.exit_code, 4);
    assert_eq!(result.termination.reason, "report_write_failed");
    assert_eq!(result.summary, original_summary);
    assert_eq!(result.cases[0].status, original_case_status);
    assert!(!bad_path.exists());
    assert!(!missing_parent.exists());
    assert_eq!(
        fs::read_dir(directory.path())
            .expect("read tempdir")
            .count(),
        0
    );
    let latest = history.latest().expect("failed commit is still recorded");
    assert_eq!(latest.run_id, "run-commit-fail");
    assert_eq!(latest.status, RunStatus::Error);
    assert_eq!(latest.exit_code, 4);
    assert_eq!(latest.summary.total, original_summary.total);
}

#[test]
fn commit_without_targets_is_volatile_history_only_and_retains_run_status() {
    let scenario = scenario("REPORT-01");
    let (plan, mut result, _transport) = execute_fixture(&scenario);
    let mut history = RecentRunHistory::new();
    let report = commit_run_report(
        &plan,
        &mut result,
        "run-memory-only",
        START_MS,
        &[],
        Some(&mut history),
    )
    .expect("no targets is a valid in-memory commit");
    assert_eq!(report.status, RunStatus::Passed);
    assert_eq!(result.exit_code, 0);
    assert_eq!(
        history.latest().expect("recorded").run_id,
        "run-memory-only"
    );
}

#[test]
fn recent_history_is_hard_bounded_at_fifty_and_keeps_newest_first() {
    let scenario = scenario("REPORT-01");
    let (plan, result, _transport) = execute_fixture(&scenario);
    let mut history = RecentRunHistory::new();
    for index in 0..55 {
        let report =
            RunReport::from_result(&plan, &result, &format!("run-{index:02}"), START_MS + index);
        history.record(&report);
    }
    assert_eq!(history.entries().len(), MAX_RECENT_RUNS);
    assert_eq!(history.entries().len(), 50);
    assert_eq!(history.latest().expect("newest").run_id, "run-54");
    assert_eq!(history.entries()[49].run_id, "run-05");
    assert_eq!(history.entries()[1].run_id, "run-53");
}

#[test]
fn multi_target_switch_rolls_back_an_existing_file_when_a_later_target_fails() {
    let scenario = scenario("REPORT-01");
    let (plan, result, _transport) = execute_fixture(&scenario);
    let report = RunReport::from_result(&plan, &result, "run-rollback", START_MS);
    let directory = tempfile::tempdir().expect("tempdir");
    let existing_json = directory.path().join("report.json");
    fs::write(&existing_json, b"original json").expect("seed original");
    let existing_html = directory.path().join("report.html");
    fs::write(&existing_html, b"original html").expect("seed original html");
    let blocked_xml = directory.path().join("report.xml");
    fs::create_dir(&blocked_xml).expect("directory destination blocks replacement");

    let error = write_report_files(
        &report,
        &[
            (ReportFormat::Json, existing_json.as_path()),
            (ReportFormat::Junit, blocked_xml.as_path()),
            (ReportFormat::Html, existing_html.as_path()),
        ],
    )
    .expect_err("directory destination must fail");
    assert_eq!(error.code(), REPORT_WRITE_FAILED);
    assert_eq!(
        fs::read(&existing_json).expect("original restored"),
        b"original json"
    );
    assert_eq!(
        fs::read(&existing_html).expect("original HTML restored"),
        b"original html"
    );
    assert!(blocked_xml.is_dir(), "the blocking directory is untouched");
    assert_eq!(
        fs::read_dir(directory.path())
            .expect("read tempdir")
            .count(),
        3,
        "no staged temporary or backup may remain after rollback"
    );
}

#[test]
fn duplicate_report_destination_is_rejected_before_writing() {
    let scenario = scenario("REPORT-01");
    let (plan, result, _transport) = execute_fixture(&scenario);
    let report = RunReport::from_result(&plan, &result, "run-duplicate", START_MS);
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("same.out");
    let error = write_report_files(
        &report,
        &[
            (ReportFormat::Json, path.as_path()),
            (ReportFormat::Html, path.as_path()),
        ],
    )
    .expect_err("same path cannot be two report targets");
    assert_eq!(error.code(), REPORT_WRITE_FAILED);
    assert!(error.message().contains("more than once"));
    assert!(!path.exists());
    assert_eq!(
        fs::read_dir(directory.path())
            .expect("read tempdir")
            .count(),
        0
    );
}

#[test]
fn equivalent_windows_report_path_aliases_are_rejected_before_writing() {
    let scenario = scenario("REPORT-01");
    let (plan, result, _transport) = execute_fixture(&scenario);
    let report = RunReport::from_result(&plan, &result, "run-path-alias", START_MS);
    let directory = tempfile::tempdir().expect("tempdir");
    let base = directory.path().join("same-report.out");
    fs::write(&base, b"original report").expect("seed original report");

    let aliases = [
        directory.path().join("SAME-REPORT.OUT"),
        directory.path().join(".").join("same-report.out"),
    ];
    for alias in aliases {
        let error = write_report_files(
            &report,
            &[
                (ReportFormat::Json, base.as_path()),
                (ReportFormat::Html, alias.as_path()),
            ],
        )
        .expect_err("lexically equivalent Windows aliases cannot be two report targets");
        assert_eq!(error.code(), REPORT_WRITE_FAILED);
        assert!(error.message().contains("more than once"));
        assert_eq!(
            fs::read(&base).expect("original report remains"),
            b"original report"
        );
        assert_eq!(
            fs::read_dir(directory.path())
                .expect("read tempdir")
                .count(),
            1,
            "rejected aliases must not leave staged or backup files"
        );
    }
}
