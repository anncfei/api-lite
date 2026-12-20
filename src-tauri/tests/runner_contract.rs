//! Contract-driven tests for the real v0.3 shared execution kernel (slice A).
//!
//! The same golden scenarios used by the contract-only frontend check now
//! drive `apilite_lib::runner` through a deterministic mock transport. Report
//! files, JUnit and persistence switches are deliberately outside this slice:
//! their expected fields (`junit`, `reportCommitted`, `persistenceMutations`)
//! are observed separately and are not claimed as delivered here.

use std::cell::RefCell;

use apilite_lib::runner::{
    execute_plan, AttemptMeta, CapturePolicy, ConfigError, FailurePolicy, HeaderPair, RunPlan,
    RunnerClock, RunnerRequest, RunnerTransport, TransportFailure, TransportResponse,
    WorkspaceSnapshot,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

const RUNNER_DIR: &str = "../tests/fixtures/runner/";

#[derive(Debug, Deserialize)]
struct Scenario {
    id: String,
    plan: Value,
    workspace: WorkspaceSnapshot,
    #[serde(default)]
    transport: Vec<TransportEntry>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
struct SentCall {
    identity: Identity,
    request: RunnerRequest,
}

struct MockTransport {
    entries: Vec<TransportEntry>,
    calls: RefCell<Vec<SentCall>>,
}

impl MockTransport {
    fn new(entries: Vec<TransportEntry>) -> Self {
        Self {
            entries,
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl RunnerTransport for MockTransport {
    fn send(
        &self,
        request: &RunnerRequest,
        meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, TransportFailure> {
        let identity = Identity {
            request_id: meta.request_id.to_string(),
            iteration: meta.iteration,
            occurrence: meta.occurrence,
            attempt: meta.attempt,
        };
        self.calls.borrow_mut().push(SentCall {
            identity: identity.clone(),
            request: request.clone(),
        });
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

fn suite(name: &str) -> Value {
    let raw = std::fs::read_to_string(format!("{RUNNER_DIR}{name}")).expect("fixture suite file");
    serde_json::from_str(&raw).expect("valid fixture JSON")
}

fn scenario(suite_name: &str, id: &str) -> Scenario {
    let suite = suite(suite_name);
    let value = suite["scenarios"]
        .as_array()
        .expect("scenarios array")
        .iter()
        .find(|scenario| scenario["id"] == id)
        .unwrap_or_else(|| panic!("scenario {id} not found"))
        .clone();
    let scenario: Scenario = serde_json::from_value(value).expect("scenario shape");
    assert_eq!(scenario.id, id);
    scenario
}

fn parse_plan(value: &Value) -> Result<RunPlan, ConfigError> {
    serde_json::from_value(value.clone()).map_err(|err| ConfigError {
        error_code: "INVALID_PLAN",
        message: err.to_string(),
    })
}

/// The fixture README defines recursive partial matching: expected object keys
/// must exist and match; actual objects may carry extra in-memory fields
/// (e.g. durationMs). Only report-file fields outside this slice are excluded.
fn assert_expected_subset(actual: &Value, expected: &Value, path: &str) {
    match expected {
        Value::Object(expected_map) => {
            let actual_map = actual
                .as_object()
                .unwrap_or_else(|| panic!("{path}: expected object, got {actual}"));
            for (key, expected_value) in expected_map {
                if matches!(
                    key.as_str(),
                    "junit" | "reportCommitted" | "persistenceMutations"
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

fn run_scenario(
    scenario: &Scenario,
) -> (
    Result<apilite_lib::runner::RunResult, ConfigError>,
    MockTransport,
) {
    let plan = parse_plan(&scenario.plan);
    let transport = MockTransport::new(scenario.transport.iter().map(clone_entry).collect());
    let result = plan.and_then(|plan| {
        execute_plan(
            &plan,
            &scenario.workspace,
            &transport,
            &FixedClock(1_000),
            &CancellationToken::new(),
        )
    });
    (result, transport)
}

fn clone_entry(entry: &TransportEntry) -> TransportEntry {
    TransportEntry {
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
    }
}

#[test]
fn enabled_fixture_scenarios_execute_through_the_real_kernel() {
    let enabled = [
        ("01-variable-precedence.json", "VAR-01"),
        ("02-assertions-and-ids.json", "ASSERT-01"),
        ("02-assertions-and-ids.json", "ASSERT-02"),
        ("03-failures-and-cancellation.json", "ERR-01"),
        ("03-failures-and-cancellation.json", "ERR-02"),
    ];
    for (suite_name, id) in enabled {
        let scenario = scenario(suite_name, id);
        let (result, transport) = run_scenario(&scenario);
        let result = result.unwrap_or_else(|err| panic!("{id}: rejected: {err:?}"));
        let actual = serde_json::to_value(&result).expect("serialize in-memory view");
        assert_expected_subset(&actual, &scenario.expected, id);
        assert_eq!(
            transport.calls.borrow().len(),
            scenario.transport.len(),
            "{id}: every fixture transport entry must be exercised"
        );
        assert_eq!(
            result.exit_code(),
            scenario.expected["exitCode"].as_u64().unwrap() as u8,
            "{id}: exit code is derived from the real result"
        );
        // No report writer or persistence hook exists in this slice; the test
        // never fabricates a persisted report as proof of delivery.
        assert!(actual.get("junit").is_none_or(Value::is_null));
    }
}

#[test]
fn invalid_plans_are_rejected_before_any_transport_or_script_side_effect() {
    for id in ["CONFIG-01", "CONFIG-02", "CONFIG-03", "CONFIG-04"] {
        let scenario = scenario("06-limits-and-config.json", id);
        let (result, transport) = run_scenario(&scenario);
        let error = result.expect_err("invalid plan must not produce a run result");
        assert_eq!(error.exit_code(), 2, "{id}: configuration exit code");
        assert_eq!(
            error.error_code,
            scenario.expected["errorCode"].as_str().unwrap(),
            "{id}: stable error code"
        );
        assert!(
            transport.calls.borrow().is_empty(),
            "{id}: no request may be sent"
        );
        // The fixture expects zero executed cases and no persistence mutations.
        // execute_plan has no persistence parameter and returns Err directly, so
        // neither an in-memory result view nor a report can be mistaken for a run.
        assert_eq!(scenario.expected["casesExecuted"], 0);
        assert_eq!(scenario.expected["persistenceMutations"], 0);
    }
}

#[test]
fn concurrency_two_and_unknown_fields_are_configuration_errors() {
    let plan: RunPlan = parse_plan(&json!({
        "collectionId": "c",
        "concurrency": 2
    }))
    .unwrap();
    let mut workspace = WorkspaceSnapshot::default();
    workspace
        .collections
        .push(apilite_lib::runner::CollectionDoc {
            id: "c".to_string(),
            requests: vec![apilite_lib::runner::RequestDoc {
                id: "r".to_string(),
                method: "GET".to_string(),
                url: "http://runner.invalid".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });
    let transport = MockTransport::new(Vec::new());
    let error = execute_plan(
        &plan,
        &workspace,
        &transport,
        &FixedClock(0),
        &CancellationToken::new(),
    )
    .expect_err("concurrency > 1 must be rejected");
    assert_eq!(error.error_code, "UNSUPPORTED_CONCURRENCY");
    assert!(transport.calls.borrow().is_empty());

    assert_eq!(
        parse_plan(&json!({"collectionId": "c", "sneakyField": true}))
            .expect_err("unknown plan field")
            .error_code,
        "INVALID_PLAN"
    );
    assert!(serde_json::from_value::<WorkspaceSnapshot>(json!({
        "collections": [],
        "unexpectedSnapshotField": 1
    }))
    .is_err());
}

#[test]
fn template_depth_is_bounded_and_unknown_placeholders_survive() {
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "globals": [
            {"key": "one", "value": "{{two}}"},
            {"key": "two", "value": "{{one}}"},
            {"key": "deep", "value": "{{deep}}"}
        ],
        "collections": [{
            "id": "c",
            "requests": [{
                "id": "r",
                "method": "GET",
                "url": "http://runner.invalid/{{one}}/{{missing}}/{{deep}}",
                "headers": [],
                "scripts": {"enabled": false, "preRequest": "", "tests": ""}
            }]
        }]
    }))
    .unwrap();
    let plan: RunPlan = serde_json::from_value(json!({"collectionId": "c"})).unwrap();
    let transport = MockTransport::new(vec![TransportEntry {
        identity: Identity {
            request_id: "r".to_string(),
            iteration: 0,
            occurrence: 0,
            attempt: 1,
        },
        response: Some(FixtureResponse {
            status: 200,
            headers: Vec::new(),
            body: "ok".to_string(),
        }),
        failure: None,
    }]);
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &FixedClock(0),
        &CancellationToken::new(),
    )
    .expect("valid plan");
    assert_eq!(result.exit_code(), 0);
    let calls = transport.calls.borrow();
    // Mutual recursion is cut off at depth 10 and the innermost unresolved
    // token is preserved instead of recursing forever or becoming empty.
    assert_eq!(
        calls[0].request.url,
        "http://runner.invalid/{{two}}/{{missing}}/{{deep}}"
    );
    assert!(calls[0].request.url.len() < 300);
}

#[test]
fn retries_restart_from_case_scope_and_only_final_assertions_are_reported() {
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "globals": [{"key": "base", "value": "original"}],
        "collections": [{
            "id": "c",
            "requests": [{
                "id": "r",
                "method": "GET",
                "url": "http://runner.invalid/{{base}}",
                "headers": [],
                "scripts": {
                    "enabled": true,
                    "preRequest": "",
                    "tests": "pm.variables.set('attemptTouched', 'yes'); pm.test('base is pristine', function(){ pm.expect(pm.variables.get('base')).to.equal('original'); pm.variables.set('base', 'mutated'); });"
                }
            }]
        }]
    }))
    .unwrap();
    let plan: RunPlan = serde_json::from_value(json!({
        "collectionId": "c", "maxAttempts": 2, "capture": "none"
    }))
    .unwrap();
    let entries = vec![
        TransportEntry {
            identity: Identity {
                request_id: "r".to_string(),
                iteration: 0,
                occurrence: 0,
                attempt: 1,
            },
            response: None,
            failure: Some(FixtureFailure {
                code: "connection_failed".to_string(),
                message: "first".to_string(),
            }),
        },
        TransportEntry {
            identity: Identity {
                request_id: "r".to_string(),
                iteration: 0,
                occurrence: 0,
                attempt: 2,
            },
            response: Some(FixtureResponse {
                status: 200,
                headers: Vec::new(),
                body: "ok".to_string(),
            }),
            failure: None,
        },
    ];
    let transport = MockTransport::new(entries);
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &FixedClock(0),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(result.exit_code(), 0);
    let case = &result.cases[0];
    assert_eq!(case.attempts, 2);
    assert_eq!(case.retries, 1);
    assert_eq!(
        case.assertions.len(),
        1,
        "intermediate error's assertions must not leak"
    );
    assert_eq!(result.summary.assertions.total, 1);
    // Second attempt saw the pristine case scope (base still original), and
    // request URL was built before test-script writes.
    assert_eq!(
        transport.calls.borrow()[1].request.url,
        "http://runner.invalid/original"
    );
}

#[test]
fn bail_materializes_remaining_cases_as_skipped_without_running_them() {
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "collections": [{
            "id": "c",
            "requests": [
                {"id": "r1", "method": "GET", "url": "http://runner.invalid/1", "scripts": {"enabled": true, "preRequest": "", "tests": "pm.test('fails', function(){ pm.expect(1).to.equal(2); });"}},
                {"id": "r2", "method": "GET", "url": "http://runner.invalid/2", "scripts": {"enabled": false, "preRequest": "", "tests": ""}}
            ]
        }]
    }))
    .unwrap();
    let plan: RunPlan =
        serde_json::from_value(json!({"collectionId": "c", "failurePolicy": "bail"})).unwrap();
    let transport = MockTransport::new(vec![TransportEntry {
        identity: Identity {
            request_id: "r1".to_string(),
            iteration: 0,
            occurrence: 0,
            attempt: 1,
        },
        response: Some(FixtureResponse {
            status: 200,
            headers: Vec::new(),
            body: "{}".to_string(),
        }),
        failure: None,
    }]);
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &FixedClock(0),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(result.exit_code(), 1);
    assert_eq!(result.termination.reason, "bail");
    assert_eq!(result.cases.len(), 2);
    assert_eq!(
        result.cases[1].status,
        apilite_lib::runner::CaseStatus::Skipped
    );
    assert_eq!(result.cases[1].reason.as_deref(), Some("bail"));
    assert_eq!(result.cases[1].attempts, 0);
    assert_eq!(transport.calls.borrow().len(), 1);
}

#[test]
fn defaults_match_the_contract_and_preview_is_opt_in() {
    let plan: RunPlan = serde_json::from_value(json!({"collectionId": "c"})).unwrap();
    assert_eq!(plan.iterations, 1);
    assert_eq!(plan.max_attempts, 1);
    assert_eq!(plan.concurrency, 1);
    assert_eq!(plan.run_timeout_ms, 1_800_000);
    assert_eq!(plan.capture, CapturePolicy::None);
    assert_eq!(plan.preview_bytes, 2_048);
    assert_eq!(plan.failure_policy, FailurePolicy::Continue);
    assert!(!plan.persist_script_writes);

    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "collections": [{"id": "c", "requests": [{"id": "r", "method": "GET", "url": "http://runner.invalid/secret-value", "scripts": {"enabled": false, "preRequest": "", "tests": ""}}]}]
    }))
    .unwrap();
    let transport = MockTransport::new(vec![TransportEntry {
        identity: Identity {
            request_id: "r".to_string(),
            iteration: 0,
            occurrence: 0,
            attempt: 1,
        },
        response: Some(FixtureResponse {
            status: 500,
            headers: Vec::new(),
            body: "echo secret-value".to_string(),
        }),
        failure: None,
    }]);
    let mut all_plan = plan.clone();
    all_plan.capture = CapturePolicy::Failures;
    all_plan.preview_bytes = 8;
    let result = execute_plan(
        &all_plan,
        &workspace,
        &transport,
        &FixedClock(0),
        &CancellationToken::new(),
    )
    .unwrap();
    // HTTP 500 is not an automatic assertion failure: no tests means passed.
    assert_eq!(result.exit_code(), 0);
    assert_eq!(result.cases[0].response_preview, None);
    assert_eq!(
        result.cases[0].preview_omitted_reason.as_deref(),
        Some("capture_policy")
    );
    assert!(!result.cases[0].secret_taint);
    let _ = HeaderPair {
        key: String::new(),
        value: String::new(),
    };
}
