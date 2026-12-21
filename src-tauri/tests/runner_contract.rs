//! Contract-driven tests for the real v0.3 shared execution kernel (slice A).
//!
//! The same golden scenarios used by the contract-only frontend check now
//! drive `apilite_lib::runner` through a deterministic mock transport. Report
//! files, JUnit and persistence switches are deliberately outside this slice:
//! their expected fields (`junit`, `reportCommitted`, `persistenceMutations`)
//! are observed separately and are not claimed as delivered here.

use std::cell::{Cell, RefCell};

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
    events: Vec<FixtureEvent>,
    #[serde(default)]
    transport: Vec<TransportEntry>,
    expected: Value,
}

#[derive(Debug, Deserialize)]
struct FixtureEvent {
    when: String,
    target: Identity,
    action: String,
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

/// Deterministic clock for `attempt_started` cancellation events: the third
/// `now_ms` read happens immediately before `run_attempt` starts its first
/// attempt, so the token flips exactly at the event's logical timestamp.
struct EventClock {
    now: Cell<u64>,
    reads: Cell<usize>,
    cancel: Option<CancellationToken>,
}

impl EventClock {
    const ATTEMPT_STARTED_READ: usize = 3;

    fn new(now: u64, cancel: Option<CancellationToken>) -> Self {
        Self {
            now: Cell::new(now),
            reads: Cell::new(0),
            cancel,
        }
    }
}

impl RunnerClock for EventClock {
    fn now_ms(&self) -> u64 {
        let read = self.reads.get() + 1;
        self.reads.set(read);
        if read == Self::ATTEMPT_STARTED_READ {
            if let Some(cancel) = &self.cancel {
                cancel.cancel();
            }
        }
        self.now.get()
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
    assert!(
        scenario.events.len() <= 1
            && scenario
                .events
                .iter()
                .all(|event| event.when == "attempt_started" && event.action == "cancel"),
        "{}: unsupported fixture event",
        scenario.id
    );
    let cancel = CancellationToken::new();
    let clock = EventClock::new(1_000, scenario.events.first().map(|_| cancel.clone()));
    let event = scenario.events.first();
    let result =
        plan.and_then(|plan| execute_plan(&plan, &scenario.workspace, &transport, &clock, &cancel));
    if let (Some(event), Ok(result)) = (event, &result) {
        let first = result
            .cases
            .first()
            .expect("attempt_started cancellation needs an executed case");
        assert_eq!(
            first.request_id, event.target.request_id,
            "event target request"
        );
        assert_eq!(
            first.iteration, event.target.iteration,
            "event target iteration"
        );
        assert_eq!(
            first.occurrence, event.target.occurrence,
            "event target occurrence"
        );
        assert_eq!(first.attempts, event.target.attempt, "event target attempt");
        assert!(
            transport.calls.borrow().is_empty(),
            "cancellation must precede transport"
        );
    }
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
        ("03-failures-and-cancellation.json", "ERR-03"),
        ("04-flow-bail-retry.json", "FLOW-01"),
        ("04-flow-bail-retry.json", "FLOW-02"),
        ("04-flow-bail-retry.json", "FLOW-03"),
        ("04-flow-bail-retry.json", "FLOW-04"),
    ];
    for (suite_name, id) in enabled {
        let scenario = scenario(suite_name, id);
        let (result, transport) = run_scenario(&scenario);
        let result = result.unwrap_or_else(|err| panic!("{id}: rejected: {err:?}"));
        let actual = serde_json::to_value(&result).expect("serialize in-memory view");
        assert_expected_subset(&actual, &scenario.expected, id);
        // Flow scenarios may carry a response for a jumped-over or stopped
        // request; that entry must stay unused. The mock rejects any sent
        // request that has no matching entry, so at-most is the safe bound.
        assert!(
            transport.calls.borrow().len() <= scenario.transport.len(),
            "{id}: transport calls exceeded fixture entries"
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

/// Deterministic virtual clock that advances only when the runner asks to
/// wait. `cancel_on_wait` models an external cancellation arriving in the gap
/// between two cases rather than during an attempt.
struct VirtualClock {
    now: Cell<u64>,
    waits: RefCell<Vec<u64>>,
    cancel_on_wait: Option<CancellationToken>,
}

impl VirtualClock {
    fn advancing() -> Self {
        Self {
            now: Cell::new(0),
            waits: RefCell::new(Vec::new()),
            cancel_on_wait: None,
        }
    }

    fn cancelling_on_wait(cancel: CancellationToken) -> Self {
        Self {
            now: Cell::new(0),
            waits: RefCell::new(Vec::new()),
            cancel_on_wait: Some(cancel),
        }
    }
}

impl RunnerClock for VirtualClock {
    fn now_ms(&self) -> u64 {
        self.now.get()
    }

    fn wait_ms(&self, duration_ms: u64, _cancel: &CancellationToken) -> bool {
        self.waits.borrow_mut().push(duration_ms);
        self.now.set(self.now.get() + duration_ms);
        if let Some(cancel) = &self.cancel_on_wait {
            cancel.cancel();
            return false;
        }
        true
    }
}

fn ok_entry(request_id: &str, iteration: u32, occurrence: u32, attempt: u32) -> TransportEntry {
    TransportEntry {
        identity: Identity {
            request_id: request_id.to_string(),
            iteration,
            occurrence,
            attempt,
        },
        response: Some(FixtureResponse {
            status: 200,
            headers: Vec::new(),
            body: "ok".to_string(),
        }),
        failure: None,
    }
}

#[test]
fn delay_is_between_cases_and_budget_can_stop_in_the_gap() {
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "collections": [{"id": "c", "requests": [
            {"id": "r", "method": "GET", "url": "http://runner.invalid/", "scripts": {"enabled": false}}
        ]}]
    }))
    .unwrap();
    let entries = || {
        MockTransport::new(vec![
            ok_entry("r", 0, 0, 1),
            ok_entry("r", 1, 0, 1),
            ok_entry("r", 2, 0, 1),
        ])
    };

    let plan: RunPlan = serde_json::from_value(json!({
        "collectionId": "c", "iterations": 3, "delayMs": 25, "runTimeoutMs": 1_000
    }))
    .unwrap();
    let clock = VirtualClock::advancing();
    let transport = entries();
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &clock,
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(result.exit_code(), 0);
    assert_eq!(result.termination.reason, "completed");
    assert_eq!(result.cases.len(), 3);
    assert_eq!(result.cases.len(), transport.calls.borrow().len());
    assert_eq!(
        *clock.waits.borrow(),
        vec![25, 25],
        "no delay before first or after last"
    );
    assert_eq!(result.duration_ms, 50);
    assert!(result.cases.iter().all(|case| case.duration_ms == 0));

    // 50 ms budget: two 25 ms waits consume it exactly after the second case;
    // the third iteration is never started and is materialized as skipped.
    let deadline_plan: RunPlan = serde_json::from_value(json!({
        "collectionId": "c", "iterations": 3, "delayMs": 25, "runTimeoutMs": 50
    }))
    .unwrap();
    let deadline_clock = VirtualClock::advancing();
    let deadline_transport = entries();
    let timed = execute_plan(
        &deadline_plan,
        &workspace,
        &deadline_transport,
        &deadline_clock,
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(timed.exit_code(), 1);
    assert_eq!(timed.termination.reason, "time_limit");
    assert_eq!(timed.cases.len(), 3);
    assert_eq!(
        timed.cases[0].status,
        apilite_lib::runner::CaseStatus::Passed
    );
    assert_eq!(
        timed.cases[1].status,
        apilite_lib::runner::CaseStatus::Passed
    );
    assert_eq!(
        timed.cases[2].status,
        apilite_lib::runner::CaseStatus::Skipped
    );
    assert_eq!(timed.cases[2].reason.as_deref(), Some("run_time_limit"));
    assert_eq!(timed.cases[2].attempts, 0);
    assert_eq!(deadline_transport.calls.borrow().len(), 2);
    assert_eq!(*deadline_clock.waits.borrow(), vec![25, 25]);

    // External cancellation during the wait is a cancellation, not a timeout.
    let cancel = CancellationToken::new();
    let cancel_clock = VirtualClock::cancelling_on_wait(cancel.clone());
    let cancel_transport = entries();
    let cancelled =
        execute_plan(&plan, &workspace, &cancel_transport, &cancel_clock, &cancel).unwrap();
    assert_eq!(cancelled.exit_code(), 3);
    assert_eq!(cancelled.status, apilite_lib::runner::RunStatus::Cancelled);
    assert_eq!(cancelled.termination.reason, "cancelled");
    assert_eq!(cancelled.cases.len(), 3);
    assert_eq!(
        cancelled.cases[0].status,
        apilite_lib::runner::CaseStatus::Passed
    );
    for case in &cancelled.cases[1..] {
        assert_eq!(case.status, apilite_lib::runner::CaseStatus::Skipped);
        assert_eq!(case.reason.as_deref(), Some("run_cancelled"));
    }
    assert_eq!(*cancel_clock.waits.borrow(), vec![25]);
    assert_eq!(cancel_transport.calls.borrow().len(), 1);
}

struct LoopingTransport {
    calls: Cell<usize>,
}

impl RunnerTransport for LoopingTransport {
    fn send(
        &self,
        _request: &apilite_lib::runner::RunnerRequest,
        _meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, TransportFailure> {
        self.calls.set(self.calls.get() + 1);
        Ok(TransportResponse {
            status: 200,
            headers: Vec::new(),
            body: b"ok".to_vec(),
        })
    }
}

#[test]
fn runtime_case_limit_stops_a_self_looping_script() {
    let mut requests: Vec<Value> = (0..9_999)
        .map(|index| {
            json!({
                "id": format!("r{index}"), "method": "GET", "url": "http://runner.invalid/",
                "scripts": {"enabled": false}
            })
        })
        .collect();
    requests.push(json!({
        "id": "looper", "method": "GET", "url": "http://runner.invalid/", "scripts": {
            "enabled": true, "preRequest": "",
            "tests": "pm.execution.setNextRequest('looper');"
        }
    }));
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "collections": [{"id": "c", "requests": requests}]
    }))
    .unwrap();
    let plan: RunPlan = serde_json::from_value(json!({"collectionId": "c"})).unwrap();
    let transport = LoopingTransport {
        calls: Cell::new(0),
    };
    let clock = VirtualClock::advancing();
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &clock,
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(result.exit_code(), 1);
    assert_eq!(result.status, apilite_lib::runner::RunStatus::Failed);
    assert_eq!(result.termination.reason, "case_limit");
    assert_eq!(transport.calls.get(), 10_000);
    assert_eq!(result.cases.len(), 10_000);
    assert!(result
        .cases
        .iter()
        .all(|case| case.status == apilite_lib::runner::CaseStatus::Passed));
    assert!(
        clock.waits.borrow().is_empty(),
        "no delay is needed between looped cases"
    );
}

/// Cancels when the runner checks the budget after a failed attempt, before
/// the next retry starts. This models a cancel arriving exactly in that gap.
struct RetryGapClock {
    now: Cell<u64>,
    reads: Cell<usize>,
    cancel: CancellationToken,
}

impl RunnerClock for RetryGapClock {
    fn now_ms(&self) -> u64 {
        let read = self.reads.get() + 1;
        self.reads.set(read);
        if read == 4 {
            self.cancel.cancel();
        }
        self.now.get()
    }
}

#[test]
fn explicit_cancel_in_the_retry_gap_prevents_the_second_attempt() {
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "collections": [{"id": "c", "requests": [
            {"id": "r1", "method": "GET", "url": "http://runner.invalid/1", "scripts": {
                "enabled": true, "preRequest": "",
                "tests": "pm.test('fails', function(){ pm.expect(1).to.equal(2); });"
            }},
            {"id": "r2", "method": "GET", "url": "http://runner.invalid/2", "scripts": {"enabled": false}}
        ]}]
    }))
    .unwrap();
    let plan: RunPlan = serde_json::from_value(json!({
        "collectionId": "c", "maxAttempts": 2, "runTimeoutMs": 1_000
    }))
    .unwrap();
    let mut failed = ok_entry("r1", 0, 0, 1);
    failed.response.as_mut().unwrap().status = 500;
    let transport = MockTransport::new(vec![failed]);
    let cancel = CancellationToken::new();
    let clock = RetryGapClock {
        now: Cell::new(0),
        reads: Cell::new(0),
        cancel: cancel.clone(),
    };
    let result = execute_plan(&plan, &workspace, &transport, &clock, &cancel).unwrap();
    assert_eq!(result.exit_code(), 3);
    assert_eq!(result.status, apilite_lib::runner::RunStatus::Cancelled);
    assert_eq!(result.termination.reason, "cancelled");
    assert_eq!(
        transport.calls.borrow().len(),
        1,
        "the cancelled retry must not be sent"
    );
    assert_eq!(
        result.cases[0].status,
        apilite_lib::runner::CaseStatus::Cancelled
    );
    assert_eq!(result.cases[0].attempts, 2);
    assert!(
        result.cases[0].assertions.is_empty(),
        "cancelled attempt exposes no stale failure"
    );
    assert_eq!(
        result.cases[1].status,
        apilite_lib::runner::CaseStatus::Skipped
    );
    assert_eq!(result.cases[1].reason.as_deref(), Some("run_cancelled"));
}

struct SlowTransport {
    delay: std::time::Duration,
    calls: Cell<usize>,
}

impl RunnerTransport for SlowTransport {
    fn send(
        &self,
        _request: &apilite_lib::runner::RunnerRequest,
        _meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, TransportFailure> {
        self.calls.set(self.calls.get() + 1);
        std::thread::sleep(self.delay);
        // Even if the transport returns a late response, the runner must
        // ignore it after the deadline/explicit cancellation.
        Ok(TransportResponse {
            status: 200,
            headers: Vec::new(),
            body: b"late".to_vec(),
        })
    }
}

fn two_request_workspace() -> WorkspaceSnapshot {
    serde_json::from_value(json!({
        "collections": [{"id": "c", "requests": [
            {"id": "r1", "method": "GET", "url": "http://runner.invalid/1", "scripts": {"enabled": false}},
            {"id": "r2", "method": "GET", "url": "http://runner.invalid/2", "scripts": {"enabled": false}}
        ]}]
    }))
    .unwrap()
}

#[test]
fn real_deadline_interrupts_an_in_flight_case_as_time_limit() {
    let workspace = two_request_workspace();
    let plan: RunPlan = serde_json::from_value(json!({
        "collectionId": "c", "runTimeoutMs": 30
    }))
    .unwrap();
    let transport = SlowTransport {
        delay: std::time::Duration::from_millis(160),
        calls: Cell::new(0),
    };
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &apilite_lib::runner::SystemClock,
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(result.exit_code(), 1);
    assert_eq!(result.status, apilite_lib::runner::RunStatus::Failed);
    assert_eq!(result.termination.reason, "time_limit");
    assert_eq!(transport.calls.get(), 1, "second request must not start");
    let first = &result.cases[0];
    assert_eq!(first.status, apilite_lib::runner::CaseStatus::Error);
    assert_eq!(first.reason.as_deref(), Some("run_time_limit"));
    assert_eq!(first.error.as_ref().unwrap().code, "run_time_limit");
    assert_eq!(
        first.error.as_ref().unwrap().phase,
        apilite_lib::runner::ErrorPhase::Control
    );
    assert!(
        first.response.is_some(),
        "late transport response is summarized but cannot pass"
    );
    let second = &result.cases[1];
    assert_eq!(second.status, apilite_lib::runner::CaseStatus::Skipped);
    assert_eq!(second.reason.as_deref(), Some("run_time_limit"));
    assert_eq!(result.summary.error, 1);
    assert_eq!(result.summary.skipped, 1);
}

#[test]
fn real_explicit_cancel_interrupts_an_in_flight_case_as_cancelled() {
    let workspace = two_request_workspace();
    let plan: RunPlan = serde_json::from_value(json!({
        "collectionId": "c", "runTimeoutMs": 5_000
    }))
    .unwrap();
    let transport = SlowTransport {
        delay: std::time::Duration::from_millis(120),
        calls: Cell::new(0),
    };
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    let canceler = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        trigger.cancel();
    });
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &apilite_lib::runner::SystemClock,
        &cancel,
    )
    .unwrap();
    canceler.join().unwrap();
    assert_eq!(result.exit_code(), 3);
    assert_eq!(result.status, apilite_lib::runner::RunStatus::Cancelled);
    assert_eq!(result.termination.reason, "cancelled");
    assert_eq!(transport.calls.get(), 1, "second request must not start");
    let first = &result.cases[0];
    assert_eq!(first.status, apilite_lib::runner::CaseStatus::Cancelled);
    assert_eq!(first.reason.as_deref(), Some("cancelled"));
    assert!(first.error.is_none());
    let second = &result.cases[1];
    assert_eq!(second.status, apilite_lib::runner::CaseStatus::Skipped);
    assert_eq!(second.reason.as_deref(), Some("run_cancelled"));
    assert_eq!(result.summary.cancelled, 1);
    assert_eq!(result.summary.skipped, 1);
}

#[test]
fn failed_retry_discards_its_flow_and_a_later_attempt_can_override_pre_request_flow() {
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "collections": [{"id": "c", "requests": [
            {"id": "r1", "method": "GET", "url": "http://runner.invalid/1", "scripts": {
                "enabled": true,
                "preRequest": "pm.execution.setNextRequest('r3');",
                "tests": "if (pm.response.code === 500) { pm.execution.setNextRequest('r3'); pm.test('first attempt fails', function(){ pm.expect(1).to.equal(2); }); } else { pm.execution.setNextRequest('r2'); pm.test('second attempt passes', function(){ pm.expect(1).to.equal(1); }); }"
            }},
            {"id": "r3", "method": "GET", "url": "http://runner.invalid/3", "scripts": {"enabled": false}},
            {"id": "r2", "method": "GET", "url": "http://runner.invalid/2", "scripts": {"enabled": false}}
        ]}]
    }))
    .unwrap();
    let plan: RunPlan = serde_json::from_value(json!({
        "collectionId": "c", "maxAttempts": 2
    }))
    .unwrap();
    let mut first = ok_entry("r1", 0, 0, 1);
    first.response.as_mut().unwrap().status = 500;
    let transport = MockTransport::new(vec![
        first,
        ok_entry("r1", 0, 0, 2),
        ok_entry("r2", 0, 0, 1),
    ]);
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &FixedClock(0),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(
        result.exit_code(),
        0,
        "unexpected result: {}",
        serde_json::to_string(&result).unwrap()
    );
    assert_eq!(result.termination.reason, "completed");
    assert_eq!(
        result
            .cases
            .iter()
            .map(|case| case.request_id.as_str())
            .collect::<Vec<_>>(),
        vec!["r1", "r2"],
        "the failed attempt's r3 jump must be discarded; final r2 must override pre-request r3"
    );
    assert_eq!(result.cases[0].attempts, 2);
    assert_eq!(result.cases[0].retries, 1);
    assert_eq!(result.cases[0].assertions.len(), 1);
    assert_eq!(result.cases[0].assertions[0].status, "passed");
    let calls = transport.calls.borrow();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].identity.request_id, "r2");
    assert_eq!(calls[2].identity.attempt, 1);
}

#[test]
fn unknown_flow_target_is_a_control_error_and_default_flow_continues() {
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "collections": [{"id": "c", "requests": [
            {"id": "r1", "method": "GET", "url": "http://runner.invalid/1", "scripts": {
                "enabled": true, "preRequest": "",
                "tests": "pm.execution.setNextRequest('missing'); pm.variables.set('mustNotCommit', 'yes');"
            }},
            {"id": "r2", "method": "GET", "url": "http://runner.invalid/2", "scripts": {"enabled": false}}
        ]}]
    }))
    .unwrap();
    let plan: RunPlan = serde_json::from_value(json!({"collectionId": "c"})).unwrap();
    let transport = MockTransport::new(vec![ok_entry("r1", 0, 0, 1), ok_entry("r2", 0, 0, 1)]);
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &FixedClock(0),
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(result.exit_code(), 1);
    assert_eq!(result.status, apilite_lib::runner::RunStatus::Failed);
    assert_eq!(result.termination.reason, "completed");
    assert_eq!(result.cases.len(), 2);
    let first = &result.cases[0];
    assert_eq!(first.status, apilite_lib::runner::CaseStatus::Error);
    assert_eq!(first.reason.as_deref(), Some("next_request_not_found"));
    assert_eq!(first.error.as_ref().unwrap().code, "next_request_not_found");
    assert_eq!(
        first.error.as_ref().unwrap().phase,
        apilite_lib::runner::ErrorPhase::Control
    );
    assert!(first.response.is_some());
    assert_eq!(
        result.cases[1].status,
        apilite_lib::runner::CaseStatus::Passed
    );
    assert_eq!(transport.calls.borrow().len(), 2);
}

#[test]
fn bail_takes_priority_over_an_intentional_stop_and_skips_all_pending_iterations() {
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "collections": [{"id": "c", "requests": [
            {"id": "r1", "method": "GET", "url": "http://runner.invalid/1", "scripts": {
                "enabled": true, "preRequest": "",
                "tests": "pm.execution.setNextRequest(null); pm.test('fails', function(){ pm.expect(1).to.equal(2); });"
            }},
            {"id": "r2", "method": "GET", "url": "http://runner.invalid/2", "scripts": {"enabled": false}}
        ]}]
    }))
    .unwrap();
    let plan: RunPlan = serde_json::from_value(json!({
        "collectionId": "c", "iterations": 2, "failurePolicy": "bail"
    }))
    .unwrap();
    let transport = MockTransport::new(vec![ok_entry("r1", 0, 0, 1)]);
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
    assert_eq!(result.cases.len(), 4);
    assert_eq!(
        result.cases[0].status,
        apilite_lib::runner::CaseStatus::Failed
    );
    for case in &result.cases[1..] {
        assert_eq!(case.status, apilite_lib::runner::CaseStatus::Skipped);
        assert_eq!(case.reason.as_deref(), Some("bail"));
    }
    assert_eq!(
        result
            .cases
            .iter()
            .map(|case| (case.request_id.as_str(), case.iteration))
            .collect::<Vec<_>>(),
        vec![("r1", 0), ("r2", 0), ("r1", 1), ("r2", 1)]
    );
    assert_eq!(transport.calls.borrow().len(), 1);
}
