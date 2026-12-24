//! Contract tests for the v0.3 run report slice (ADR-0005 §6.1/§6.2/§7.1).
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
    write_report_files, ReportFormat, RunReport, MAX_REPORT_BYTES, REPORT_SCHEMA_VERSION,
    REPORT_WRITE_FAILED,
};
use apilite_lib::runner::{
    execute_plan, AttemptMeta, CaseResult, CaseStatus, FailurePolicy, HeaderPair, RunPlan,
    RunResult, RunStatus, RunSummary, RunnerClock, RunnerRequest, RunnerTransport,
    TransportFailure, TransportResponse, WorkspaceSnapshot,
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
