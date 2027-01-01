//! End-to-end contract tests for the local `apilite-cli` binary.
//!
//! A loopback-only HTTP fixture exercises the real reqwest adapter, the shared
//! Runner kernel, bounded stdout and the JSON/JUnit report files. Tests also
//! cover process exit codes, pre-execution configuration errors and stderr
//! redaction when a report path contains a marked secret.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread::{self, JoinHandle};

use serde_json::{json, Value};
use tempfile::TempDir;

const SECRET: &str = "CLI-SECRET-cli-contract-72f3a91c";
const RESPONSE_MARKER: &str = "CLI-RESPONSE-BODY-contract-61bc";

struct TestServer {
    base_url: String,
    handle: Option<JoinHandle<()>>,
}

impl TestServer {
    fn finish(mut self) {
        if let Some(handle) = self.handle.take() {
            handle.join().expect("HTTP fixture thread");
        }
    }
}

/// Minimal HTTP/1.1 fixture on 127.0.0.1; accepts one connection per response.
fn start_http(responses: Vec<(u16, String)>) -> TestServer {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind loopback HTTP fixture");
    let address = listener.local_addr().expect("fixture address");
    let handle = thread::spawn(move || {
        for (status, body) in responses {
            let (mut stream, _) = listener.accept().expect("accept CLI connection");
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .expect("fixture read timeout");
            let mut request = Vec::new();
            let mut chunk = [0_u8; 2048];
            loop {
                let read = stream.read(&mut chunk).expect("read CLI request");
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
                assert!(request.len() < 64 * 1024, "request headers too large");
            }
            let reason = if status == 200 { "OK" } else { "Fixture" };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream
                .write_all(response.as_bytes())
                .expect("write CLI response");
            stream.flush().expect("flush CLI response");
        }
    });
    TestServer {
        base_url: format!("http://{address}"),
        handle: Some(handle),
    }
}

fn workspace(base_url: &str, tests_script: &str) -> Value {
    json!({
        "globals": [
            {"key": "globalSecret", "value": SECRET, "secret": true}
        ],
        "environments": [
            {
                "id": "env-cli",
                "name": "CLI fixture",
                "variables": [
                    {"key": "baseUrl", "value": base_url}
                ]
            }
        ],
        "collections": [
            {
                "id": "col-cli",
                "name": "CLI contract",
                "requests": [
                    {
                        "id": "req-cli",
                        "name": "Loopback request",
                        "method": "GET",
                        "url": "{{baseUrl}}/check",
                        "headers": [
                            {"key": "X-CLI-Secret", "value": "{{globalSecret}}"}
                        ],
                        "scripts": {
                            "enabled": true,
                            "preRequest": "",
                            "tests": tests_script
                        }
                    }
                ]
            }
        ]
    })
}

fn write_workspace(directory: &TempDir, value: &Value) -> PathBuf {
    let path = directory.path().join("workspace.json");
    fs::write(
        &path,
        serde_json::to_vec(value).expect("serialize workspace"),
    )
    .expect("write workspace");
    path
}

fn run(workspace_path: &Path, extra: &[std::ffi::OsString]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_apilite-cli"));
    command
        .arg("run")
        .arg("--workspace")
        .arg(workspace_path)
        .args(extra)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.output().expect("run apilite-cli")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn assert_bounded_stdout(stdout: &str) {
    assert!(stdout.ends_with('\n'), "stdout must end with a newline");
    for line in stdout.lines() {
        assert!(
            line.len() < 512,
            "stdout line exceeds 512 bytes: {} bytes",
            line.len() + 1
        );
        assert!(!line.contains('\r'), "stdout must use LF-only lines");
    }
}

const PASS_SCRIPT: &str =
    "pm.test('response is ok', function () { pm.expect(pm.response.code).to.equal(200); });";
const FAIL_SCRIPT: &str =
    "pm.test('deliberate failure', function () { pm.expect(1).to.equal(2); });";

#[test]
fn passing_run_prints_redacted_summary_and_writes_all_reports() {
    let server = start_http(vec![(
        200,
        format!("{{\"echo\":\"{RESPONSE_MARKER}\",\"secret\":\"{SECRET}\"}}"),
    )]);
    let directory = TempDir::new().expect("tempdir");
    let workspace_path = write_workspace(&directory, &workspace(&server.base_url, PASS_SCRIPT));
    let json_path = directory.path().join("reports/run.json");
    let junit_path = directory.path().join("reports/run.xml");
    let html_path = directory.path().join("reports/run.html");
    fs::create_dir_all(json_path.parent().expect("report directory")).expect("create reports");
    let extra = vec![
        std::ffi::OsString::from("--collection"),
        std::ffi::OsString::from("col-cli"),
        std::ffi::OsString::from("--environment"),
        std::ffi::OsString::from("env-cli"),
        std::ffi::OsString::from("--json"),
        json_path.clone().into_os_string(),
        std::ffi::OsString::from("--junit"),
        junit_path.clone().into_os_string(),
        std::ffi::OsString::from("--html"),
        html_path.clone().into_os_string(),
    ];
    let output = run(&workspace_path, &extra);
    server.finish();

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        text(&output.stderr)
    );
    let stdout = text(&output.stdout);
    assert_bounded_stdout(&stdout);
    assert!(stdout.contains("case "), "{stdout}");
    assert!(stdout.contains("status=passed"), "{stdout}");
    assert!(
        stdout.contains("summary total=1 passed=1 failed=0"),
        "{stdout}"
    );
    assert!(
        stdout.contains("result status=passed exitCode=0 meaning=passed"),
        "{stdout}"
    );
    assert_eq!(
        stdout.lines().count(),
        3,
        "one case plus two summary lines: {stdout}"
    );
    for forbidden in [SECRET, RESPONSE_MARKER, "X-CLI-Secret", "Authorization"] {
        assert!(
            !stdout.contains(forbidden),
            "stdout leaked {forbidden}: {stdout}"
        );
    }
    assert!(output.stderr.is_empty(), "stderr: {}", text(&output.stderr));

    let report_text = fs::read_to_string(&json_path).expect("read JSON report");
    let report: Value = serde_json::from_str(&report_text).expect("parse JSON report");
    assert_eq!(report["schemaVersion"], "apilite.runner.report/v1");
    assert_eq!(report["status"], "passed");
    assert_eq!(report["exitCode"], 0);
    assert_eq!(report["summary"]["total"], 1);
    assert_eq!(report["summary"]["passed"], 1);
    for forbidden in [SECRET, RESPONSE_MARKER, "X-CLI-Secret"] {
        assert!(
            !report_text.contains(forbidden),
            "JSON report leaked {forbidden}"
        );
    }

    let html = fs::read_to_string(&html_path).expect("read HTML report");
    assert!(html.starts_with("<!doctype html>"), "{html}");
    assert!(html.contains("Content-Security-Policy"), "{html}");
    assert!(html.contains("response is ok"), "{html}");
    assert!(
        !html.contains("<script"),
        "HTML report must stay script-free"
    );
    for forbidden in [SECRET, RESPONSE_MARKER, "X-CLI-Secret"] {
        assert!(!html.contains(forbidden), "HTML report leaked {forbidden}");
    }

    let junit = fs::read_to_string(&junit_path).expect("read JUnit report");
    assert!(junit.starts_with("<?xml"), "{junit}");
    assert!(
        junit.contains("<testsuite name=\"apilite.runner\" tests=\"1\" failures=\"0\""),
        "{junit}"
    );
    assert!(junit.contains("<testcase "), "{junit}");
    for forbidden in [SECRET, RESPONSE_MARKER, "X-CLI-Secret"] {
        assert!(
            !junit.contains(forbidden),
            "JUnit report leaked {forbidden}"
        );
    }
}

#[test]
fn failing_assertion_returns_exit_one_and_failed_reports() {
    let server = start_http(vec![(200, format!("{{\"echo\":\"{RESPONSE_MARKER}\"}}"))]);
    let directory = TempDir::new().expect("tempdir");
    let workspace_path = write_workspace(&directory, &workspace(&server.base_url, FAIL_SCRIPT));
    let json_path = directory.path().join("run.json");
    let junit_path = directory.path().join("run.xml");
    let html_path = directory.path().join("run.html");
    let extra = vec![
        std::ffi::OsString::from("--collection"),
        std::ffi::OsString::from("col-cli"),
        std::ffi::OsString::from("--environment"),
        std::ffi::OsString::from("env-cli"),
        std::ffi::OsString::from("--json"),
        json_path.clone().into_os_string(),
        std::ffi::OsString::from("--junit"),
        junit_path.clone().into_os_string(),
        std::ffi::OsString::from("--html"),
        html_path.clone().into_os_string(),
    ];
    let output = run(&workspace_path, &extra);
    server.finish();

    assert_eq!(
        output.status.code(),
        Some(1),
        "stderr: {}",
        text(&output.stderr)
    );
    let stdout = text(&output.stdout);
    assert_bounded_stdout(&stdout);
    assert!(stdout.contains("status=failed"), "{stdout}");
    assert!(
        stdout.contains("summary total=1 passed=0 failed=1"),
        "{stdout}"
    );
    assert!(
        stdout.contains("result status=failed exitCode=1 meaning=failed"),
        "{stdout}"
    );
    assert!(
        !stdout.contains(RESPONSE_MARKER),
        "stdout leaked response body: {stdout}"
    );
    assert!(!stdout.contains(SECRET), "stdout leaked secret: {stdout}");
    assert!(output.stderr.is_empty(), "stderr: {}", text(&output.stderr));

    let report: Value =
        serde_json::from_str(&fs::read_to_string(&json_path).expect("read JSON report"))
            .expect("parse JSON report");
    assert_eq!(report["status"], "failed");
    assert_eq!(report["exitCode"], 1);
    assert_eq!(report["summary"]["failed"], 1);
    let junit = fs::read_to_string(&junit_path).expect("read JUnit report");
    assert!(junit.contains("<failure "), "{junit}");
    assert!(junit.contains("failures=\"1\""), "{junit}");
    let html = fs::read_to_string(&html_path).expect("read HTML report");
    assert!(html.contains("deliberate failure"), "{html}");
    assert!(html.contains("失败"), "{html}");
}

#[test]
fn invalid_configuration_returns_exit_two_before_writing_reports() {
    let directory = TempDir::new().expect("tempdir");
    let workspace_path = write_workspace(&directory, &workspace("http://127.0.0.1:1", PASS_SCRIPT));
    let report_path = directory.path().join("must-not-exist.json");
    let extra = vec![
        std::ffi::OsString::from("--collection"),
        std::ffi::OsString::from("missing-collection"),
        std::ffi::OsString::from("--json"),
        report_path.clone().into_os_string(),
        std::ffi::OsString::from("--var"),
        std::ffi::OsString::from(format!("runtimeSecret={SECRET}")),
    ];
    let output = run(&workspace_path, &extra);

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty(), "stdout: {}", text(&output.stdout));
    let stderr = text(&output.stderr);
    assert!(stderr.starts_with("error[INVALID_PLAN]: "), "{stderr}");
    assert!(!stderr.contains(SECRET), "stderr leaked secret: {stderr}");
    assert!(
        !report_path.exists(),
        "configuration errors must not write a report"
    );
}

#[test]
fn report_write_failure_returns_exit_four_and_redacts_stderr_paths() {
    let server = start_http(vec![(200, "{\"ok\":true}".to_string())]);
    let directory = TempDir::new().expect("tempdir");
    let workspace_path = write_workspace(&directory, &workspace(&server.base_url, PASS_SCRIPT));
    // The missing parent deliberately contains the explicit runtime secret. The
    // report error would otherwise echo that path to stderr.
    let report_path = directory.path().join(SECRET).join("report.json");
    let extra = vec![
        std::ffi::OsString::from("--collection"),
        std::ffi::OsString::from("col-cli"),
        std::ffi::OsString::from("--environment"),
        std::ffi::OsString::from("env-cli"),
        std::ffi::OsString::from("--var"),
        std::ffi::OsString::from(format!("runtimeSecret={SECRET}")),
        std::ffi::OsString::from("--json"),
        report_path.clone().into_os_string(),
    ];
    let output = run(&workspace_path, &extra);
    server.finish();

    assert_eq!(
        output.status.code(),
        Some(4),
        "stderr: {}",
        text(&output.stderr)
    );
    let stdout = text(&output.stdout);
    assert_bounded_stdout(&stdout);
    assert!(stdout.contains("status=passed"), "{stdout}");
    assert!(
        stdout.contains(
            "result status=error exitCode=4 meaning=internal_error termination=report_write_failed"
        ),
        "{stdout}"
    );
    let stderr = text(&output.stderr);
    assert!(
        stderr.starts_with("error[report_write_failed]: "),
        "{stderr}"
    );
    assert!(
        !stderr.contains(SECRET),
        "stderr leaked report-path secret: {stderr}"
    );
    assert!(
        stderr.contains("[REDACTED]"),
        "stderr did not redact the path: {stderr}"
    );
    assert!(stderr.lines().all(|line| line.len() <= 1024), "{stderr}");
    assert!(
        !report_path.exists(),
        "failed report must not leave a partial file"
    );
}

#[test]
fn help_runs_without_workspace_and_exits_zero() {
    let output = Command::new(env!("CARGO_BIN_EXE_apilite-cli"))
        .args(["run", "--help"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("run apilite-cli help");
    assert_eq!(output.status.code(), Some(0));
    let stdout = text(&output.stdout);
    assert!(stdout.contains("--workspace <path|->"), "{stdout}");
    assert!(
        stdout.contains("Exit codes: 0 passed, 1 run failed"),
        "{stdout}"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn summary_only_prints_exactly_the_two_summary_lines() {
    let server = start_http(vec![(200, "{\"ok\":true}".to_string())]);
    let directory = TempDir::new().expect("tempdir");
    let workspace_path = write_workspace(&directory, &workspace(&server.base_url, PASS_SCRIPT));
    let extra = vec![
        std::ffi::OsString::from("--collection"),
        std::ffi::OsString::from("col-cli"),
        std::ffi::OsString::from("--environment"),
        std::ffi::OsString::from("env-cli"),
        std::ffi::OsString::from("--summary-only"),
    ];
    let output = run(&workspace_path, &extra);
    server.finish();

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        text(&output.stderr)
    );
    let stdout = text(&output.stdout);
    assert_bounded_stdout(&stdout);
    assert_eq!(stdout.lines().count(), 2, "{stdout}");
    assert!(!stdout.contains("case "), "{stdout}");
    assert!(stdout.starts_with("summary total=1 passed=1"), "{stdout}");
    assert!(
        stdout.contains("result status=passed exitCode=0"),
        "{stdout}"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn equivalent_windows_report_paths_are_rejected_before_execution() {
    let directory = TempDir::new().expect("tempdir");
    let workspace_path = write_workspace(&directory, &workspace("http://127.0.0.1:1", PASS_SCRIPT));
    let json_path = directory.path().join("same-report.out");
    let aliases = [
        ("--html", "SAME-REPORT.OUT"),
        ("--junit", "./same-report.out"),
    ];
    for (format_flag, alias) in aliases {
        let extra = vec![
            std::ffi::OsString::from("--collection"),
            std::ffi::OsString::from("col-cli"),
            std::ffi::OsString::from("--environment"),
            std::ffi::OsString::from("env-cli"),
            std::ffi::OsString::from("--json"),
            json_path.clone().into_os_string(),
            std::ffi::OsString::from(format_flag),
            directory.path().join(alias).into_os_string(),
        ];
        let output = run(&workspace_path, &extra);

        assert_eq!(
            output.status.code(),
            Some(2),
            "stderr: {}",
            text(&output.stderr)
        );
        assert!(output.stdout.is_empty(), "stdout: {}", text(&output.stdout));
        let stderr = text(&output.stderr);
        assert!(stderr.starts_with("error[INVALID_ARGUMENT]: "), "{stderr}");
        assert!(
            stderr.contains("cannot target the same path"),
            "stderr: {stderr}"
        );
        assert!(!json_path.exists());
        assert!(
            !directory.path().join("SAME-REPORT.OUT").exists(),
            "equivalent alias must not be written on Windows"
        );
        assert_eq!(fs::read_dir(directory.path()).expect("tempdir").count(), 1);
    }
}
