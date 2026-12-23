//! Real-kernel contract tests for the v0.3 request-construction slice:
//! body builders, auth application, explicit cookies, dynamic variables and
//! redaction of observed requests / response previews.

use std::cell::RefCell;

use apilite_lib::runner::{
    execute_plan, AttemptMeta, CaseStatus, ErrorPhase, HeaderPair, RunPlan, RunResult, RunnerClock,
    RunnerRequest, RunnerTransport, TransportResponse, WorkspaceSnapshot,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct CaptureTransport {
    calls: RefCell<Vec<RunnerRequest>>,
    body: String,
}

impl CaptureTransport {
    fn new(body: &str) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            body: body.to_string(),
        }
    }

    fn into_calls(self) -> Vec<RunnerRequest> {
        self.calls.into_inner()
    }
}

impl RunnerTransport for CaptureTransport {
    fn send(
        &self,
        request: &RunnerRequest,
        _meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, apilite_lib::runner::TransportFailure> {
        self.calls.borrow_mut().push(request.clone());
        Ok(TransportResponse {
            status: 200,
            headers: Vec::new(),
            body: self.body.as_bytes().to_vec(),
        })
    }
}

struct FixedClock(u64);

impl RunnerClock for FixedClock {
    fn now_ms(&self) -> u64 {
        self.0
    }
}

fn execute(
    requests: Vec<Value>,
    variables: Value,
    plan_extra: Value,
    response_body: &str,
) -> (
    Result<RunResult, apilite_lib::runner::ConfigError>,
    Vec<RunnerRequest>,
) {
    let workspace: WorkspaceSnapshot = serde_json::from_value(json!({
        "collections": [{"id": "c", "variables": variables, "requests": requests}]
    }))
    .expect("valid workspace snapshot");
    let mut plan = json!({"collectionId": "c", "maxAttempts": 1});
    for (key, value) in plan_extra.as_object().expect("plan extra object") {
        plan[key] = value.clone();
    }
    let plan: RunPlan = serde_json::from_value(plan).expect("valid run plan");
    let transport = CaptureTransport::new(response_body);
    let result = execute_plan(
        &plan,
        &workspace,
        &transport,
        &FixedClock(1_700_000_000_123),
        &CancellationToken::new(),
    );
    (result, transport.into_calls())
}

fn run_ok(
    requests: Vec<Value>,
    variables: Value,
    plan_extra: Value,
    response_body: &str,
) -> (RunResult, Vec<RunnerRequest>) {
    let (result, calls) = execute(requests, variables, plan_extra, response_body);
    let result = result.expect("execution must not be a configuration error");
    assert_eq!(result.exit_code(), 0, "result: {result:#?}");
    (result, calls)
}

fn header<'a>(request: &'a RunnerRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|header| header.key.eq_ignore_ascii_case(name))
        .map(|header| header.value.as_str())
}

fn headers<'a>(request: &'a RunnerRequest, name: &str) -> Vec<&'a str> {
    request
        .headers
        .iter()
        .filter(|header| header.key.eq_ignore_ascii_case(name))
        .map(|header| header.value.as_str())
        .collect()
}

fn query_map(url: &str) -> std::collections::BTreeMap<String, String> {
    let query = url.split_once('?').map(|(_, tail)| tail).unwrap_or("");
    let query = query.split('#').next().unwrap_or("");
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (key.to_string(), value.to_string())
        })
        .collect()
}

#[test]
fn body_modes_match_frontend_encoding_and_defaults() {
    let variables = json!([
        {"key": "token", "value": "hello world"},
        {"key": "kind", "value": "custom"}
    ]);
    let requests = vec![
        json!({"id": "none", "method": "POST", "url": "http://runner.invalid/none"}),
        json!({"id": "raw-default", "method": "POST", "url": "http://runner.invalid/raw",
            "body": {"mode": "raw", "content": "{{token}}"}}),
        json!({"id": "raw-explicit", "method": "POST", "url": "http://runner.invalid/raw",
            "body": {"mode": "raw", "contentType": "text/x-{{kind}}", "content": "x={{token}}"}}),
        json!({"id": "raw-empty-ct", "method": "POST", "url": "http://runner.invalid/raw",
            "body": {"mode": "raw", "contentType": "", "content": "plain"}}),
        json!({"id": "json-default", "method": "POST", "url": "http://runner.invalid/json",
            "body": {"mode": "json", "content": "{\"v\":1}"}}),
        json!({"id": "json-existing", "method": "POST", "url": "http://runner.invalid/json",
            "headers": [{"key": "content-type", "value": "application/vnd.custom+json"}],
            "body": {"mode": "json", "content": "{\"v\":\"{{token}}\"}"}}),
        json!({"id": "xml", "method": "POST", "url": "http://runner.invalid/xml",
            "body": {"mode": "xml", "content": "<v>{{token}}</v>"}}),
        json!({"id": "html", "method": "POST", "url": "http://runner.invalid/html",
            "body": {"mode": "html", "content": "<p>{{token}}</p>"}}),
        json!({"id": "form", "method": "POST", "url": "http://runner.invalid/form",
        "body": {"mode": "urlencoded", "fields": [
            {"key": "q", "value": "{{token}}"},
            {"key": "plus", "value": "a+b c&d"},
            {"key": "off", "value": "skip", "enabled": false}
        ]}}),
        json!({"id": "form-empty", "method": "POST", "url": "http://runner.invalid/form",
            "body": {"mode": "urlencoded", "fields": []}}),
    ];
    let (result, calls) = run_ok(requests, variables, json!({}), "ok");
    assert_eq!(result.cases.len(), 10);
    assert_eq!(calls.len(), 10);

    assert_eq!(calls[0].body, None);
    assert_eq!(header(&calls[0], "content-type"), None);

    assert_eq!(calls[1].body.as_deref(), Some(b"hello world".as_slice()));
    assert_eq!(header(&calls[1], "content-type"), Some("text/plain"));

    let raw = String::from_utf8(calls[2].body.clone().unwrap()).unwrap();
    assert_eq!(raw, "x=hello world");
    assert_eq!(header(&calls[2], "content-type"), Some("text/x-custom"));
    assert_eq!(headers(&calls[2], "content-type").len(), 1);

    assert_eq!(header(&calls[3], "content-type"), Some("text/plain"));

    assert_eq!(
        String::from_utf8(calls[4].body.clone().unwrap()).unwrap(),
        "{\"v\":1}"
    );
    assert_eq!(header(&calls[4], "content-type"), Some("application/json"));
    assert_eq!(headers(&calls[4], "content-type").len(), 1);

    assert_eq!(
        String::from_utf8(calls[5].body.clone().unwrap()).unwrap(),
        "{\"v\":\"hello world\"}"
    );
    assert_eq!(
        headers(&calls[5], "content-type"),
        vec!["application/vnd.custom+json"]
    );

    assert_eq!(
        String::from_utf8(calls[6].body.clone().unwrap()).unwrap(),
        "<v>hello world</v>"
    );
    assert_eq!(header(&calls[6], "content-type"), Some("application/xml"));

    assert_eq!(
        String::from_utf8(calls[7].body.clone().unwrap()).unwrap(),
        "<p>hello world</p>"
    );
    assert_eq!(header(&calls[7], "content-type"), Some("text/html"));

    let form = String::from_utf8(calls[8].body.clone().unwrap()).unwrap();
    assert_eq!(form, "q=hello+world&plus=a%2Bb+c%26d");
    assert_eq!(
        header(&calls[8], "content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert!(!form.contains("skip"));
    assert_eq!(headers(&calls[8], "content-type").len(), 1);

    assert_eq!(calls[9].body.as_deref(), Some(b"".as_slice()));
    assert_eq!(
        header(&calls[9], "content-type"),
        Some("application/x-www-form-urlencoded")
    );
}

#[test]
fn auth_modes_set_headers_and_query_with_encode_uri_component_rules() {
    let variables = json!([
        {"key": "username", "value": "alice"},
        {"key": "pass", "value": "p@ss:w0rd"},
        {"key": "apiValue", "value": "a+b c&d/é"},
        {"key": "token", "value": "tok+en/="},
    ]);
    let requests = vec![
        json!({"id": "basic", "method": "GET", "url": "http://runner.invalid/basic",
            "auth": {"type": "basic", "username": "{{username}}", "password": "{{pass}}"}}),
        json!({"id": "bearer", "method": "GET", "url": "http://runner.invalid/bearer",
            "headers": [{"key": "authorization", "value": "stale"}],
            "auth": {"type": "bearer", "token": "{{token}}"}}),
        json!({"id": "apikey-header", "method": "GET", "url": "http://runner.invalid/header",
            "auth": {"type": "apikey", "key": "X-Api-Key", "value": "{{apiValue}}"}}),
        json!({"id": "apikey-overwrite", "method": "GET", "url": "http://runner.invalid/header",
            "headers": [{"key": "authorization", "value": "stale"}],
            "auth": {"type": "apikey", "key": "Authorization", "value": "fresh", "addTo": "header"}}),
        json!({"id": "apikey-query", "method": "GET", "url": "http://runner.invalid/echo?existing=1#frag",
            "auth": {"type": "apikey", "key": "api key", "value": "{{apiValue}}", "addTo": "query"}}),
        json!({"id": "apikey-query-empty-base", "method": "GET", "url": "http://runner.invalid/echo?",
            "auth": {"type": "apikey", "key": "api key", "value": "{{apiValue}}", "addTo": "query"}}),
        json!({"id": "apikey-query-new-base", "method": "GET", "url": "http://runner.invalid/echo",
            "auth": {"type": "apikey", "key": "k", "value": "v", "addTo": "query"}}),
        json!({"id": "apikey-empty-key", "method": "GET", "url": "http://runner.invalid/echo?x=1",
            "auth": {"type": "apikey", "key": "", "value": "ignored", "addTo": "query"}}),
        json!({"id": "none", "method": "GET", "url": "http://runner.invalid/none",
            "auth": {"type": "none"}}),
    ];
    let (result, calls) = run_ok(requests, variables, json!({}), "ok");
    assert_eq!(result.cases.len(), 9);
    assert_eq!(calls.len(), 9);

    let expected_basic = format!("Basic {}", BASE64.encode("alice:p@ss:w0rd"));
    assert_eq!(
        header(&calls[0], "authorization"),
        Some(expected_basic.as_str())
    );
    assert_eq!(headers(&calls[0], "authorization").len(), 1);

    assert_eq!(header(&calls[1], "authorization"), Some("Bearer tok+en/="));
    assert_eq!(headers(&calls[1], "authorization").len(), 1);

    assert_eq!(header(&calls[2], "x-api-key"), Some("a+b c&d/é"));
    assert_eq!(header(&calls[3], "authorization"), Some("fresh"));
    assert_eq!(headers(&calls[3], "authorization").len(), 1);

    let encoded = "api%20key=a%2Bb%20c%26d%2F%C3%A9";
    assert_eq!(
        calls[4].url,
        format!("http://runner.invalid/echo?existing=1&{encoded}#frag")
    );
    assert_eq!(
        calls[5].url,
        format!("http://runner.invalid/echo?{encoded}")
    );
    assert_eq!(calls[6].url, "http://runner.invalid/echo?k=v".to_string());
    assert_eq!(calls[7].url, "http://runner.invalid/echo?x=1");
    assert_eq!(header(&calls[7], "content-type"), None);
    assert_eq!(calls[8].headers.len(), 0);
    assert_eq!(calls[8].url, "http://runner.invalid/none");
}

#[test]
fn cookies_merge_single_header_and_reject_invalid_pairs() {
    let variables = json!([{"key": "tail", "value": "4"}]);
    let requests = vec![
        json!({"id": "merge", "method": "GET", "url": "http://runner.invalid/a",
            "headers": [
                {"key": "X-First", "value": "1"},
                {"key": "Cookie", "value": "a=1"},
                {"key": "X-Mid", "value": "2"},
                {"key": "cookie", "value": "b=2"}
            ],
            "cookies": [{"key": " c ", "value": "3"}, {"key": "d", "value": "{{tail}}"}]}),
        json!({"id": "declared-only", "method": "GET", "url": "http://runner.invalid/b",
            "cookies": [{"key": "sid", "value": "abc"}]}),
        json!({"id": "existing-only", "method": "GET", "url": "http://runner.invalid/c",
            "headers": [{"key": "Cookie", "value": "keep=1"}], "cookies": []}),
    ];
    let (result, calls) = run_ok(requests, variables, json!({}), "ok");
    assert_eq!(result.cases.len(), 3);

    assert_eq!(
        calls[0]
            .headers
            .iter()
            .map(|h| (h.key.as_str(), h.value.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("X-First", "1"),
            ("Cookie", "a=1; b=2; c=3; d=4"),
            ("X-Mid", "2"),
        ]
    );
    assert_eq!(headers(&calls[1], "cookie"), vec!["sid=abc"]);
    assert_eq!(headers(&calls[2], "cookie"), vec!["keep=1"]);

    for (id, cookies) in [
        ("semicolon", json!([{"key": "sid", "value": "a;b"}])),
        ("crlf", json!([{"key": "sid", "value": "a\r\nInjected: 1"}])),
        ("bad-name", json!([{"key": "bad name", "value": "x"}])),
        ("empty-name", json!([{"key": "", "value": "x"}])),
    ] {
        let request = json!({
            "id": id, "method": "GET", "url": "http://runner.invalid/echo", "cookies": cookies
        });
        let (result, calls) = execute(vec![request], json!([]), json!({}), "ok");
        assert!(
            calls.is_empty(),
            "{id}: invalid cookie must not reach transport"
        );
        let result = result.unwrap();
        assert_eq!(result.exit_code(), 1, "{id}");
        assert_eq!(result.cases[0].status, CaseStatus::Error, "{id}");
        assert_eq!(
            result.cases[0].reason.as_deref(),
            Some("invalid_request"),
            "{id}"
        );
        let error = result.cases[0].error.as_ref().unwrap();
        assert_eq!(error.code, "invalid_request", "{id}");
        assert_eq!(error.phase, ErrorPhase::Request, "{id}");
    }
}

#[test]
fn dynamic_variables_are_generated_and_scoped_values_win() {
    let variables = json!([{"key": "$randomLastName", "value": "FixedLast"}]);
    let request = json!({
        "id": "dynamic", "method": "GET",
        "url": "http://runner.invalid/echo?ts={{$timestamp}}&iso={{$isoTimestamp}}&guid={{$guid}}&uuid={{$randomUUID}}&num={{$randomInt}}&alpha={{$randomAlphaNumeric}}&bool={{$randomBoolean}}&email={{$randomEmail}}&first={{$randomFirstName}}&last={{$randomLastName}}&city={{$randomCity}}&country={{$randomCountry}}&phone={{$randomPhoneNumber}}&unknown={{$unknownGenerator}}&low={{$randomFirstName}}"
    });
    let (result, calls) = run_ok(
        vec![request],
        variables,
        json!({"runtimeVariables": {"$randomFirstName": "RuntimeName"}}),
        "ok",
    );
    assert_eq!(result.cases.len(), 1);
    let url = &calls[0].url;
    assert!(url.starts_with("http://runner.invalid/echo?"), "{url}");
    let values = query_map(url);

    assert_eq!(values["ts"], "1700000000");
    assert_eq!(values["iso"], "2023-11-14T22:13:20.123Z");
    for key in ["guid", "uuid"] {
        let parsed = Uuid::parse_str(&values[key]).unwrap_or_else(|err| panic!("{key}: {err}"));
        assert_eq!(parsed.get_version_num(), 4, "{key}");
    }
    assert_ne!(values["guid"], values["uuid"]);
    let random_int: u64 = values["num"].parse().expect("integer randomInt");
    assert!(random_int < 1000, "randomInt out of range: {random_int}");
    let alpha = &values["alpha"];
    assert_eq!(alpha.len(), 8, "alpha: {alpha}");
    assert!(
        alpha
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()),
        "alpha: {alpha}"
    );
    assert!(matches!(values["bool"].as_str(), "true" | "false"));

    let email = &values["email"];
    let local = email
        .strip_prefix("test_")
        .and_then(|rest| rest.strip_suffix("@example.com"))
        .unwrap_or_else(|| panic!("unexpected email: {email}"));
    assert_eq!(local.len(), 6, "email: {email}");
    assert!(local
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));

    assert_eq!(values["first"], "RuntimeName");
    assert_eq!(values["low"], "RuntimeName");
    assert_eq!(values["last"], "FixedLast");
    assert!(values["city"].as_str().split(',').count() == 1 && !values["city"].is_empty());
    assert!(!values["country"].is_empty());
    let phone = &values["phone"];
    assert_eq!(phone.len(), 11, "phone: {phone}");
    assert!(phone.starts_with('1') && phone.bytes().all(|b| b.is_ascii_digit()));
    let second = phone.as_bytes()[1];
    assert!((b'3'..=b'8').contains(&second), "phone: {phone}");
    assert_eq!(values["unknown"], "{{$unknownGenerator}}");

    // A tombstone written by a pre-request script suppresses both a lower
    // scope value and the dynamic fallback, leaving the original token intact.
    let tombstone = json!({
        "id": "tombstone", "method": "GET",
        "url": "http://runner.invalid/echo?ts={{$timestamp}}&first={{$randomFirstName}}&num={{$randomInt}}",
        "scripts": {
            "enabled": true,
            "preRequest": "pm.variables.unset('$timestamp'); pm.variables.unset('$randomFirstName');"
        }
    });
    let (result, calls) = run_ok(
        vec![tombstone],
        json!([{"key": "$randomFirstName", "value": "ShouldNotLeak"}]),
        json!({}),
        "ok",
    );
    assert_eq!(result.cases[0].attempts, 1);
    let values = query_map(&calls[0].url);
    assert_eq!(values["ts"], "{{$timestamp}}");
    assert_eq!(values["first"], "{{$randomFirstName}}");
    assert!(
        values["num"].parse::<u64>().is_ok(),
        "num: {}",
        values["num"]
    );
}

#[test]
fn observed_requests_and_previews_are_redacted_without_mutating_transport_input() {
    let variables = json!([
        {"key": "token", "value": "super-secret-token-123", "secret": true},
        {"key": "headerSecret", "value": "header-secret-456", "secret": true},
        {"key": "querySecret", "value": "query-secret-789", "secret": true}
    ]);
    let request = json!({
        "id": "redact", "method": "POST", "url": "http://runner.invalid/echo?visible_key={{token}}&benign=visible&literal={{querySecret}}",
        "headers": [
            {"key": "Authorization", "value": "Bearer legacy-token-000"},
            {"key": "X-Api-Key", "value": "{{headerSecret}}"},
            {"key": "X-Custom", "value": "{{token}}"},
            {"key": "X-Visible", "value": "keep-me"}
        ],
        "auth": {"type": "apikey", "key": "api_key", "value": "{{token}}", "addTo": "query"},
        "cookies": [{"key": "sid", "value": "cookie-secret-abc"}],
        "body": {"mode": "json", "content": "{\"probe\":\"{{token}}\"}"}
    });
    let echo = "visible-safe-text super-secret-token-123 header-secret-456 query-secret-789 cookie-secret-abc keep-me";
    let (result, calls) = run_ok(
        vec![request],
        variables,
        json!({"capture": "all", "previewBytes": 4096}),
        echo,
    );
    let actual = &calls[0];
    assert_eq!(
        header(actual, "authorization"),
        Some("Bearer legacy-token-000")
    );
    assert_eq!(header(actual, "x-api-key"), Some("header-secret-456"));
    assert_eq!(header(actual, "x-custom"), Some("super-secret-token-123"));
    assert_eq!(header(actual, "x-visible"), Some("keep-me"));
    assert_eq!(
        actual
            .headers
            .iter()
            .filter(|h| h.key.eq_ignore_ascii_case("cookie"))
            .count(),
        1
    );
    assert_eq!(header(actual, "cookie"), Some("sid=cookie-secret-abc"));
    assert!(
        actual.url.contains("visible_key=super-secret-token-123"),
        "{}",
        actual.url
    );
    assert!(
        actual.url.contains("&api_key=super-secret-token-123"),
        "{}",
        actual.url
    );
    assert!(
        actual.url.contains("literal=query-secret-789"),
        "{}",
        actual.url
    );

    let observed = &result.observed_requests[0];
    assert_eq!(
        observed.url,
        "http://runner.invalid/echo?visible_key=[REDACTED]&benign=visible&literal=[REDACTED]&api_key=[REDACTED]"
    );
    for name in ["Authorization", "X-Api-Key", "X-Custom", "Cookie"] {
        assert_eq!(
            observed.headers.get(name).map(String::as_str),
            Some("[REDACTED]"),
            "{name}"
        );
    }
    assert_eq!(
        observed.headers.get("X-Visible").map(String::as_str),
        Some("keep-me")
    );

    let preview = result.cases[0]
        .response_preview
        .as_ref()
        .expect("capture=all keeps a preview");
    assert!(
        preview.text.contains("visible-safe-text"),
        "{}",
        preview.text
    );
    assert!(preview.text.contains("keep-me"), "{}", preview.text);
    for secret in [
        "super-secret-token-123",
        "header-secret-456",
        "query-secret-789",
        "cookie-secret-abc",
    ] {
        assert!(
            !preview.text.contains(secret),
            "leaked {secret}: {}",
            preview.text
        );
    }
    assert!(
        preview.text.matches("[REDACTED]").count() >= 4,
        "{}",
        preview.text
    );

    // Bearer credentials are derived secrets across the preview boundary too.
    let bearer = json!({
        "id": "bearer", "method": "GET", "url": "http://runner.invalid/echo",
        "auth": {"type": "bearer", "token": "bearer-token-xyz"}
    });
    let (result, _) = run_ok(
        vec![bearer],
        json!([]),
        json!({"capture": "all", "previewBytes": 4096}),
        "echo bearer-token-xyz",
    );
    assert_eq!(
        result.observed_requests[0]
            .headers
            .get("Authorization")
            .map(String::as_str),
        Some("[REDACTED]")
    );
    let preview = result.cases[0].response_preview.as_ref().unwrap();
    assert!(
        !preview.text.contains("bearer-token-xyz"),
        "{}",
        preview.text
    );
    assert!(preview.text.contains("[REDACTED]"), "{}", preview.text);
}

#[test]
fn unsupported_request_constructs_fail_before_transport() {
    let requests = vec![
        json!({"id": "oauth2", "method": "GET", "url": "http://runner.invalid/echo",
            "auth": {"type": "oauth2", "tokenUrl": "http://runner.invalid/token", "clientId": "id", "clientSecret": "secret"}}),
        json!({"id": "unknown-auth", "method": "GET", "url": "http://runner.invalid/echo",
            "auth": {"type": "digest"}}),
        json!({"id": "formdata", "method": "POST", "url": "http://runner.invalid/echo",
            "body": {"mode": "formdata", "form": [{"key": "file", "value": "", "kind": "file", "fileName": "a.txt"}]}}),
        json!({"id": "binary", "method": "POST", "url": "http://runner.invalid/echo",
            "body": {"mode": "binary", "path": "C:/files/input.bin"}}),
        json!({"id": "graphql", "method": "POST", "url": "http://runner.invalid/echo",
            "body": {"mode": "graphql", "query": "{ ping }", "variables": "{}"}}),
        json!({"id": "unknown-body", "method": "POST", "url": "http://runner.invalid/echo",
            "body": {"mode": "compressed"}}),
        json!({"id": "bad-header-name", "method": "GET", "url": "http://runner.invalid/echo",
            "headers": [{"key": "Bad Header", "value": "x"}]}),
        json!({"id": "bad-header-value", "method": "GET", "url": "http://runner.invalid/echo",
            "headers": [{"key": "X-Test", "value": "ok\r\nInjected: 1"}]}),
        json!({"id": "bad-url", "method": "GET", "url": "http://runner.invalid/echo\nX-Injected: 1"}),
    ];
    let (result, calls) = execute(requests, json!([]), json!({}), "ok");
    assert!(calls.is_empty(), "no invalid request may reach transport");
    let result = result.expect("request-construction failures are per-case errors");
    assert_eq!(result.exit_code(), 1);
    assert_eq!(result.cases.len(), 9);
    for case in &result.cases {
        assert_eq!(case.status, CaseStatus::Error, "{}", case.request_id);
        assert_eq!(
            case.reason.as_deref(),
            Some("invalid_request"),
            "{}",
            case.request_id
        );
        let error = case.error.as_ref().unwrap();
        assert_eq!(error.code, "invalid_request", "{}", case.request_id);
        assert_eq!(error.phase, ErrorPhase::Request, "{}", case.request_id);
        assert!(error.message.is_some(), "{}", case.request_id);
    }
    let _ = HeaderPair {
        key: String::new(),
        value: String::new(),
    };
}
