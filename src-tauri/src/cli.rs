//! `apilite-cli run` — the first user-facing adapter for the shared Runner kernel.
//!
//! This module only parses arguments, loads a local snapshot, chooses a
//! transport/clock, formats bounded human output and writes the already-redacted
//! reports from `report.rs`. Variable precedence, scripts, assertions, retries,
//! cancellation and exit-code semantics stay in `runner.rs`.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use futures_util::StreamExt;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use tokio_util::sync::CancellationToken;

use crate::privacy::scrub_secret_text;
use crate::report::{commit_run_report, report_path_key, ReportFormat, RunReport};
use crate::runner::{
    execute_plan, AttemptMeta, CapturePolicy, ConfigError, FailurePolicy, HeaderPair, RunPlan,
    RunResult, RunStatus, RunnerClock, RunnerRequest, RunnerTransport, Selection, SelectionMode,
    SystemClock, TransportFailure, TransportResponse, WorkspaceSnapshot,
};

/// Every stdout line, including progress truncation notices and the final
/// summary, is at most this many bytes including its trailing newline.
pub const MAX_STDOUT_LINE_BYTES: usize = 512;
/// The default per-case progress output (including a possible truncation
/// notice) never exceeds four MiB. Summary lines are always emitted and are not
/// charged to this budget.
pub const MAX_STDOUT_PROGRESS_BYTES: usize = 4 * 1024 * 1024;
/// One stderr diagnostic line, excluding its trailing newline.
pub const MAX_STDERR_BYTES: usize = 1024;
/// Workspace snapshots are local configuration, not unbounded network input.
pub const MAX_WORKSPACE_BYTES: usize = 64 * 1024 * 1024;
/// Matches the existing v0.2.10 complete-response hard limit.
pub const HARD_RESPONSE_BYTES: u64 = 300 * 1024 * 1024;

pub const EXIT_CONFIG: u8 = 2;
pub const EXIT_INTERNAL: u8 = 4;

const PROGRESS_TRUNCATED_NOTICE: &str = "[output truncated: further case lines omitted]\n";

const ROOT_HELP: &str = "\
ApiLite CLI\n\
\n\
Usage:\n\
  apilite-cli run --workspace <path|-> --collection <id> [options]\n\
  apilite-cli run --help\n\
\n\
Options:\n\
  --environment <id>             Select an environment from the snapshot\n\
  --request <id>                 Run only this request (repeatable; omitted means all)\n\
  --iterations <n>               Iterations, 1..=10000 (default 1)\n\
  --failure-policy <mode>        continue or bail (default continue)\n\
  --max-attempts <n>             Attempts per case, 1..=5 (default 1)\n\
  --delay-ms <ms>                Delay between executed cases, 0..=60000 (default 0)\n\
  --run-timeout-ms <ms>          Whole-run wall clock, 1..=1800000 (default 1800000)\n\
  --capture <mode>               none, failures or all (default none)\n\
  --preview-bytes <n>            Preview limit, 0..=4096 (default 2048)\n\
  --var <KEY=VALUE>              Explicit runtime variable (repeatable)\n\
  --json <path>                  Write the JSON run report\n\
  --junit <path>                 Write the JUnit XML report\n\
  --html <path>                  Write the self-contained HTML run report\n\
  --summary-only                 Print only the final summary lines\n\
  --inherit-process-env          Copy the process environment into runtimeVariables\n\
  --help, -h                     Show this help\n\
\n\
The workspace snapshot may be a JSON file or '-' for stdin. CLI variables take\n\
precedence over --inherit-process-env. Environment variables, system proxies,\n\
cookies, scripts from the network and script-write persistence are not used by\n\
default. Supported API scripts run only inside the existing QuickJS sandbox.\n";

const RUN_HELP: &str = "\
Usage:\n\
  apilite-cli run --workspace <path|-> --collection <id> [options]\n\
\n\
Run a local WorkspaceSnapshot through the shared Runner kernel. Output is one\n\
bounded, redacted line per case (unless --summary-only) followed by a summary.\n\
Exit codes: 0 passed, 1 run failed, 2 usage/load/config error, 3 cancelled,\n\
4 internal/IO failure. Run 'apilite-cli --help' for all options.\n";

#[derive(Debug, Clone)]
struct CliError {
    code: &'static str,
    message: String,
}

impl CliError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn argument(message: impl Into<String>) -> Self {
        Self::new("INVALID_ARGUMENT", message)
    }
}

struct ParsedCommand {
    plan: RunPlan,
    workspace_source: String,
    secret_values: Vec<String>,
    json_path: Option<PathBuf>,
    junit_path: Option<PathBuf>,
    html_path: Option<PathBuf>,
    summary_only: bool,
}

enum ParseOutcome {
    Help(&'static str),
    Run(Box<ParsedCommand>),
}

fn take_value<'a>(args: &'a [String], index: &mut usize) -> Result<&'a str, CliError> {
    *index += 1;
    args.get(*index)
        .map(String::as_str)
        .ok_or_else(|| CliError::argument("missing value for option"))
}

fn reject_duplicate<T>(
    slot: &mut Option<T>,
    value: T,
    option: &'static str,
) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::argument(format!(
            "option {option} may only be given once"
        )));
    }
    *slot = Some(value);
    Ok(())
}

fn parse_u32_option(
    args: &[String],
    index: &mut usize,
    slot: &mut Option<u32>,
    option: &str,
) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::argument(format!(
            "option {option} may only be given once"
        )));
    }
    let raw = take_value(args, index)?;
    let value = raw
        .parse::<u32>()
        .map_err(|_| CliError::argument(format!("{option} expects a non-negative integer")))?;
    *slot = Some(value);
    Ok(())
}

fn parse_u64_option(
    args: &[String],
    index: &mut usize,
    slot: &mut Option<u64>,
    option: &str,
) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::argument(format!(
            "option {option} may only be given once"
        )));
    }
    let raw = take_value(args, index)?;
    let value = raw
        .parse::<u64>()
        .map_err(|_| CliError::argument(format!("{option} expects a non-negative integer")))?;
    *slot = Some(value);
    Ok(())
}

fn parse_path_option(
    args: &[String],
    index: &mut usize,
    slot: &mut Option<PathBuf>,
    option: &str,
) -> Result<(), CliError> {
    if slot.is_some() {
        return Err(CliError::argument(format!(
            "option {option} may only be given once"
        )));
    }
    let raw = take_value(args, index)?;
    if raw.is_empty() {
        return Err(CliError::argument(format!("{option} requires a path")));
    }
    *slot = Some(PathBuf::from(raw));
    Ok(())
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, CliError> {
    let Some(first) = args.first().map(String::as_str) else {
        return Err(CliError::argument("missing command; expected 'run'"));
    };
    if matches!(first, "--help" | "-h") && args.len() == 1 {
        return Ok(ParseOutcome::Help(ROOT_HELP));
    }
    if first != "run" {
        return Err(CliError::argument("unknown command; expected 'run'"));
    }
    if args.len() == 2 && matches!(args[1].as_str(), "--help" | "-h") {
        return Ok(ParseOutcome::Help(RUN_HELP));
    }

    let mut workspace: Option<String> = None;
    let mut collection: Option<String> = None;
    let mut environment: Option<String> = None;
    let mut iterations: Option<u32> = None;
    let mut failure_policy: Option<FailurePolicy> = None;
    let mut max_attempts: Option<u32> = None;
    let mut delay_ms: Option<u64> = None;
    let mut run_timeout_ms: Option<u64> = None;
    let mut capture: Option<CapturePolicy> = None;
    let mut preview_bytes: Option<u32> = None;
    let mut json_path: Option<PathBuf> = None;
    let mut junit_path: Option<PathBuf> = None;
    let mut html_path: Option<PathBuf> = None;
    let mut summary_only = false;
    let mut inherit_process_env = false;
    let mut requests: Vec<String> = Vec::new();
    let mut explicit_vars: BTreeMap<String, String> = BTreeMap::new();

    let mut index = 1;
    while index < args.len() {
        let option = args[index].as_str();
        match option {
            "--workspace" => {
                let value = take_value(args, &mut index)?;
                if value.is_empty() {
                    return Err(CliError::argument("--workspace requires a path or '-'"));
                }
                reject_duplicate(&mut workspace, value.to_string(), "--workspace")?;
            }
            "--collection" => {
                let value = take_value(args, &mut index)?;
                if value.is_empty() {
                    return Err(CliError::argument("--collection cannot be empty"));
                }
                reject_duplicate(&mut collection, value.to_string(), "--collection")?;
            }
            "--environment" => {
                let value = take_value(args, &mut index)?;
                reject_duplicate(&mut environment, value.to_string(), "--environment")?;
            }
            "--request" => {
                let value = take_value(args, &mut index)?;
                requests.push(value.to_string());
            }
            "--iterations" => parse_u32_option(args, &mut index, &mut iterations, option)?,
            "--max-attempts" => parse_u32_option(args, &mut index, &mut max_attempts, option)?,
            "--preview-bytes" => parse_u32_option(args, &mut index, &mut preview_bytes, option)?,
            "--delay-ms" => parse_u64_option(args, &mut index, &mut delay_ms, option)?,
            "--run-timeout-ms" => parse_u64_option(args, &mut index, &mut run_timeout_ms, option)?,
            "--failure-policy" => {
                if failure_policy.is_some() {
                    return Err(CliError::argument(
                        "option --failure-policy may only be given once",
                    ));
                }
                let value = take_value(args, &mut index)?;
                failure_policy = Some(match value {
                    "continue" => FailurePolicy::Continue,
                    "bail" => FailurePolicy::Bail,
                    _ => {
                        return Err(CliError::argument(
                            "--failure-policy expects 'continue' or 'bail'",
                        ))
                    }
                });
            }
            "--capture" => {
                if capture.is_some() {
                    return Err(CliError::argument(
                        "option --capture may only be given once",
                    ));
                }
                let value = take_value(args, &mut index)?;
                capture = Some(match value {
                    "none" => CapturePolicy::None,
                    "failures" => CapturePolicy::Failures,
                    "all" => CapturePolicy::All,
                    _ => {
                        return Err(CliError::argument(
                            "--capture expects 'none', 'failures' or 'all'",
                        ))
                    }
                });
            }
            "--var" => {
                let value = take_value(args, &mut index)?;
                let Some((key, variable_value)) = value.split_once('=') else {
                    return Err(CliError::argument("--var expects KEY=VALUE"));
                };
                if key.is_empty() {
                    return Err(CliError::argument("--var requires a non-empty key"));
                }
                if explicit_vars.contains_key(key) {
                    return Err(CliError::argument("--var contains a duplicate key"));
                }
                explicit_vars.insert(key.to_string(), variable_value.to_string());
            }
            "--json" => parse_path_option(args, &mut index, &mut json_path, option)?,
            "--junit" => parse_path_option(args, &mut index, &mut junit_path, option)?,
            "--html" => parse_path_option(args, &mut index, &mut html_path, option)?,
            "--summary-only" => {
                if summary_only {
                    return Err(CliError::argument(
                        "option --summary-only may only be given once",
                    ));
                }
                summary_only = true;
            }
            "--inherit-process-env" => {
                if inherit_process_env {
                    return Err(CliError::argument(
                        "option --inherit-process-env may only be given once",
                    ));
                }
                inherit_process_env = true;
            }
            "--help" | "-h" => return Ok(ParseOutcome::Help(RUN_HELP)),
            _ => return Err(CliError::argument("unknown option or unexpected argument")),
        }
        index += 1;
    }

    let workspace_source =
        workspace.ok_or_else(|| CliError::argument("missing required option --workspace"))?;
    let collection_id =
        collection.ok_or_else(|| CliError::argument("missing required option --collection"))?;
    let mut report_keys: Vec<(&str, String)> = Vec::with_capacity(3);
    for (name, path) in [
        ("--json", json_path.as_deref()),
        ("--junit", junit_path.as_deref()),
        ("--html", html_path.as_deref()),
    ] {
        let Some(path) = path else {
            continue;
        };
        let key = report_path_key(Path::new(path)).map_err(|_| {
            CliError::argument(format!("{name} must target a path with a file name"))
        })?;
        if let Some((previous, _)) = report_keys.iter().find(|(_, existing)| existing == &key) {
            return Err(CliError::argument(format!(
                "{previous} and {name} cannot target the same path"
            )));
        }
        report_keys.push((name, key));
    }

    let mut runtime_variables = BTreeMap::new();
    if inherit_process_env {
        for (key, value) in std::env::vars_os() {
            if let (Ok(key), Ok(value)) = (key.into_string(), value.into_string()) {
                runtime_variables.insert(key, value);
            }
        }
    }
    runtime_variables.extend(explicit_vars);
    let secret_values = runtime_variables.values().cloned().collect();

    let plan = RunPlan {
        collection_id,
        environment_id: environment,
        selection: Selection {
            mode: if requests.is_empty() {
                SelectionMode::All
            } else {
                SelectionMode::Ids
            },
            request_ids: requests,
        },
        iterations: iterations.unwrap_or(1),
        failure_policy: failure_policy.unwrap_or_default(),
        max_attempts: max_attempts.unwrap_or(1),
        delay_ms: delay_ms.unwrap_or(0),
        concurrency: 1,
        run_timeout_ms: run_timeout_ms.unwrap_or(1_800_000),
        capture: capture.unwrap_or_default(),
        preview_bytes: preview_bytes.unwrap_or(2_048),
        persist_script_writes: false,
        runtime_variables,
    };

    Ok(ParseOutcome::Run(Box::new(ParsedCommand {
        plan,
        workspace_source,
        secret_values,
        json_path,
        junit_path,
        html_path,
        summary_only,
    })))
}

fn read_workspace(source: &str, stdin: &mut dyn Read) -> Result<Vec<u8>, CliError> {
    let mut reader: Box<dyn Read> =
        if source == "-" {
            Box::new(stdin)
        } else {
            Box::new(File::open(source).map_err(|_| {
                CliError::new("INVALID_WORKSPACE", "failed to open workspace snapshot")
            })?)
        };
    let mut bytes = Vec::new();
    reader
        .by_ref()
        .take((MAX_WORKSPACE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| CliError::new("INVALID_WORKSPACE", "failed to read workspace snapshot"))?;
    if bytes.len() > MAX_WORKSPACE_BYTES {
        return Err(CliError::new(
            "INVALID_WORKSPACE",
            "workspace snapshot exceeds the 64 MiB input limit",
        ));
    }
    Ok(bytes)
}

fn parse_workspace(bytes: &[u8]) -> Result<WorkspaceSnapshot, CliError> {
    serde_json::from_slice(bytes).map_err(|error| {
        CliError::new(
            "INVALID_WORKSPACE",
            format!(
                "failed to parse workspace snapshot (line {}, column {})",
                error.line(),
                error.column()
            ),
        )
    })
}

fn collect_marked_secrets(workspace: &WorkspaceSnapshot, values: &mut Vec<String>) {
    let mut add = |entries: &[crate::runner::VariableEntry]| {
        for entry in entries {
            if entry.secret {
                values.push(entry.value.clone());
            }
        }
    };
    add(&workspace.globals);
    for environment in &workspace.environments {
        add(&environment.variables);
    }
    for collection in &workspace.collections {
        add(&collection.variables);
    }
}

fn fit_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn single_line(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() || matches!(character, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn stderr_line(code: &str, message: &str, secrets: &[String]) -> String {
    let scrubbed = scrub_secret_text(message, secrets);
    let combined = single_line(&format!("error[{code}]: {scrubbed}"));
    fit_utf8(&combined, MAX_STDERR_BYTES).to_string()
}

fn write_stderr(stderr: &mut dyn Write, line: &str) {
    let _ = stderr.write_all(line.as_bytes());
    let _ = stderr.write_all(b"\n");
    let _ = stderr.flush();
}

fn status_name(status: &RunStatus) -> &'static str {
    match status {
        RunStatus::Passed => "passed",
        RunStatus::Failed => "failed",
        RunStatus::Cancelled => "cancelled",
        RunStatus::Error => "error",
    }
}

fn case_status_name(status: &crate::runner::CaseStatus) -> &'static str {
    use crate::runner::CaseStatus;
    match status {
        CaseStatus::Passed => "passed",
        CaseStatus::Failed => "failed",
        CaseStatus::Error => "error",
        CaseStatus::Skipped => "skipped",
        CaseStatus::Cancelled => "cancelled",
    }
}

fn exit_meaning(exit_code: u8) -> &'static str {
    match exit_code {
        0 => "passed",
        1 => "failed",
        2 => "config_error",
        3 => "cancelled",
        _ => "internal_error",
    }
}

fn case_output_line(case: &crate::runner::CaseResult, secrets: &[String]) -> String {
    let reason = case.reason.as_deref().unwrap_or("-");
    let raw = scrub_secret_text(
        &format!(
            "case {} status={} durationMs={} reason={}",
            case.case_id,
            case_status_name(&case.status),
            case.duration_ms,
            reason
        ),
        secrets,
    );
    let raw = single_line(&raw);
    format!("{}\n", fit_utf8(&raw, MAX_STDOUT_LINE_BYTES - 1))
}

fn summary_output_lines(result: &RunResult, secrets: &[String]) -> [String; 2] {
    let summary = &result.summary;
    let first = single_line(&scrub_secret_text(
        &format!(
            "summary total={} passed={} failed={} error={} skipped={} cancelled={} attempts={} retries={} assertionsTotal={} assertionsPassed={} assertionsFailed={} warnings={}",
            summary.total,
            summary.passed,
            summary.failed,
            summary.error,
            summary.skipped,
            summary.cancelled,
            summary.attempts,
            summary.retries,
            summary.assertions.total,
            summary.assertions.passed,
            summary.assertions.failed,
            result.warnings.len()
        ),
        secrets,
    ));
    let second = single_line(&scrub_secret_text(
        &format!(
            "result status={} exitCode={} meaning={} termination={}",
            status_name(&result.status),
            result.exit_code,
            exit_meaning(result.exit_code),
            result.termination.reason
        ),
        secrets,
    ));
    [
        format!("{}\n", fit_utf8(&first, MAX_STDOUT_LINE_BYTES - 1)),
        format!("{}\n", fit_utf8(&second, MAX_STDOUT_LINE_BYTES - 1)),
    ]
}

fn write_progress(
    stdout: &mut dyn Write,
    cases: &[crate::runner::CaseResult],
    secrets: &[String],
    limit_bytes: usize,
) -> io::Result<()> {
    let mut used = 0usize;
    let mut truncated = false;
    let notice_bytes = PROGRESS_TRUNCATED_NOTICE.len();
    let available = limit_bytes.saturating_sub(notice_bytes);
    for case in cases {
        let line = case_output_line(case, secrets);
        if !truncated && used.saturating_add(line.len()) > available {
            truncated = true;
            if notice_bytes <= limit_bytes {
                stdout.write_all(PROGRESS_TRUNCATED_NOTICE.as_bytes())?;
                used += notice_bytes;
            }
        }
        if !truncated {
            stdout.write_all(line.as_bytes())?;
            used += line.len();
        }
    }
    Ok(())
}

fn write_stdout_text(stdout: &mut dyn Write, text: &str) -> io::Result<()> {
    stdout.write_all(text.as_bytes())?;
    stdout.flush()
}

/// Execute the CLI adapter with injected streams, cancellation and transport.
///
/// The production binary wires these to stdin/stdout/stderr, OS interrupt
/// signals and `ReqwestTransport`. Tests use the same entry point with a
/// deterministic transport or invoke the real binary.
pub fn run_with_io(
    args: &[String],
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
    cancel: CancellationToken,
    transport: &dyn RunnerTransport,
) -> u8 {
    let parsed = match parse_args(args) {
        Ok(ParseOutcome::Help(help)) => {
            if write_stdout_text(stdout, help).is_err() {
                write_stderr(
                    stderr,
                    &stderr_line("STDOUT_IO", "failed to write stdout", &[]),
                );
                return EXIT_INTERNAL;
            }
            return 0;
        }
        Ok(ParseOutcome::Run(command)) => command,
        Err(error) => {
            write_stderr(stderr, &stderr_line(error.code, &error.message, &[]));
            return EXIT_CONFIG;
        }
    };

    let mut secret_values = parsed.secret_values;
    let workspace_bytes = match read_workspace(&parsed.workspace_source, stdin) {
        Ok(bytes) => bytes,
        Err(error) => {
            write_stderr(
                stderr,
                &stderr_line(error.code, &error.message, &secret_values),
            );
            return EXIT_CONFIG;
        }
    };
    let workspace = match parse_workspace(&workspace_bytes) {
        Ok(workspace) => workspace,
        Err(error) => {
            write_stderr(
                stderr,
                &stderr_line(error.code, &error.message, &secret_values),
            );
            return EXIT_CONFIG;
        }
    };
    collect_marked_secrets(&workspace, &mut secret_values);

    let started_at_ms = SystemClock.now_ms();
    let mut result = match execute_plan(&parsed.plan, &workspace, transport, &SystemClock, &cancel)
    {
        Ok(result) => result,
        Err(error) => {
            write_config_error(stderr, &error, &secret_values);
            return EXIT_CONFIG;
        }
    };

    let mut report_failed = false;
    if parsed.json_path.is_some() || parsed.junit_path.is_some() || parsed.html_path.is_some() {
        let run_id = RunReport::new_run_id();
        let mut targets: Vec<(ReportFormat, &std::path::Path)> = Vec::new();
        if let Some(path) = parsed.json_path.as_deref() {
            targets.push((ReportFormat::Json, path));
        }
        if let Some(path) = parsed.junit_path.as_deref() {
            targets.push((ReportFormat::Junit, path));
        }
        if let Some(path) = parsed.html_path.as_deref() {
            targets.push((ReportFormat::Html, path));
        }
        if let Err(error) = commit_run_report(
            &parsed.plan,
            &mut result,
            &run_id,
            started_at_ms,
            &targets,
            None,
        ) {
            report_failed = true;
            let message = stderr_line(error.code(), error.message(), &secret_values);
            write_stderr(stderr, &message);
            let termination_message = scrub_secret_text(error.message(), &secret_values);
            result.mark_report_write_failed(Some(&termination_message));
        }
    }

    if !parsed.summary_only {
        if let Err(error) = write_progress(
            stdout,
            &result.cases,
            &secret_values,
            MAX_STDOUT_PROGRESS_BYTES,
        ) {
            let message = format!("failed to write stdout: {error}");
            write_stderr(stderr, &stderr_line("STDOUT_IO", &message, &secret_values));
            return EXIT_INTERNAL;
        }
    }
    let [summary_line, result_line] = summary_output_lines(&result, &secret_values);
    if write_stdout_text(stdout, &format!("{summary_line}{result_line}")).is_err() {
        write_stderr(
            stderr,
            &stderr_line("STDOUT_IO", "failed to write stdout", &secret_values),
        );
        return EXIT_INTERNAL;
    }
    if report_failed {
        // write_report_files failure already emitted a redacted diagnostic and
        // mark_report_write_failed made the summary exit code 4.
        return EXIT_INTERNAL;
    }
    result.exit_code
}

fn write_config_error(stderr: &mut dyn Write, error: &ConfigError, secrets: &[String]) {
    write_stderr(
        stderr,
        &stderr_line(error.error_code, &error.message, secrets),
    );
}

/// Synchronous reqwest adapter for the Runner kernel's synchronous boundary.
/// It intentionally enables no proxy, no redirects, no persistent cookie jar,
/// and no inherited environment configuration.
struct ReqwestTransport {
    runtime: tokio::runtime::Runtime,
    client: reqwest::Client,
}

impl ReqwestTransport {
    fn new() -> Result<Self, CliError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("apilite-cli-http")
            .enable_all()
            .build()
            .map_err(|_| CliError::new("INTERNAL_ERROR", "failed to initialize HTTP runtime"))?;
        let client = runtime
            .block_on(async {
                reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
            })
            .map_err(|_| CliError::new("INTERNAL_ERROR", "failed to initialize HTTP client"))?;
        Ok(Self { runtime, client })
    }

    async fn send_async(
        &self,
        request: &RunnerRequest,
        cancel: &CancellationToken,
    ) -> Result<TransportResponse, TransportFailure> {
        let method = reqwest::Method::from_bytes(request.method.as_bytes()).map_err(|_| {
            TransportFailure {
                code: "invalid_request".to_string(),
                message: "invalid HTTP method".to_string(),
            }
        })?;
        let mut headers = HeaderMap::new();
        for header in &request.headers {
            let name =
                HeaderName::from_bytes(header.key.as_bytes()).map_err(|_| TransportFailure {
                    code: "invalid_request".to_string(),
                    message: "invalid request header name".to_string(),
                })?;
            let value = HeaderValue::from_str(&header.value).map_err(|_| TransportFailure {
                code: "invalid_request".to_string(),
                message: "invalid request header value".to_string(),
            })?;
            headers.append(name, value);
        }
        let mut builder = self.client.request(method, &request.url).headers(headers);
        if let Some(body) = &request.body {
            builder = builder.body(body.clone());
        }

        let response = tokio::select! {
            _ = cancel.cancelled() => return Ok(cancelled_placeholder()),
            response = builder.send() => response,
        };
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                if cancel.is_cancelled() {
                    return Ok(cancelled_placeholder());
                }
                let (code, message) = if error.is_timeout() {
                    ("request_timeout", "request timed out")
                } else if error.is_builder() {
                    ("invalid_request", "request could not be constructed")
                } else {
                    (
                        "connection_failed",
                        "request failed before a response was received",
                    )
                };
                return Err(TransportFailure {
                    code: code.to_string(),
                    message: message.to_string(),
                });
            }
        };
        let status = response.status().as_u16();
        let response_headers = response
            .headers()
            .iter()
            .map(|(name, value)| HeaderPair {
                key: name.as_str().to_string(),
                value: String::from_utf8_lossy(value.as_bytes()).into_owned(),
            })
            .collect();
        let mut stream = response.bytes_stream();
        let mut body = Vec::new();
        loop {
            let next = tokio::select! {
                _ = cancel.cancelled() => return Ok(cancelled_placeholder()),
                next = stream.next() => next,
            };
            match next {
                Some(Ok(chunk)) => {
                    if body.len().saturating_add(chunk.len()) as u64 > HARD_RESPONSE_BYTES {
                        return Err(TransportFailure {
                            code: "response_too_large".to_string(),
                            message: "response body exceeds the 300 MiB hard limit".to_string(),
                        });
                    }
                    body.extend_from_slice(&chunk);
                }
                Some(Err(_)) => {
                    if cancel.is_cancelled() {
                        return Ok(cancelled_placeholder());
                    }
                    return Err(TransportFailure {
                        code: "response_read_failed".to_string(),
                        message: "failed while reading the response body".to_string(),
                    });
                }
                None => break,
            }
        }
        Ok(TransportResponse {
            status,
            headers: response_headers,
            body,
        })
    }
}

/// The kernel checks cancellation immediately after transport returns. The
/// synchronous trait has no separate cancelled result, so an in-flight cancel
/// returns this ignored placeholder and the kernel records `cancelled` without
/// exposing a response.
fn cancelled_placeholder() -> TransportResponse {
    TransportResponse {
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
    }
}

impl RunnerTransport for ReqwestTransport {
    fn send(
        &self,
        request: &RunnerRequest,
        meta: &AttemptMeta<'_>,
    ) -> Result<TransportResponse, TransportFailure> {
        self.runtime.block_on(self.send_async(request, meta.cancel))
    }
}

/// Build the same bounded, no-proxy, no-redirect transport used by the CLI for
/// the Tauri runner adapter. The runtime and client are created on the runner
/// worker thread by calling this factory inside that thread.
pub(crate) fn new_runner_transport() -> Result<Box<dyn RunnerTransport>, String> {
    ReqwestTransport::new()
        .map(|transport| Box::new(transport) as Box<dyn RunnerTransport>)
        .map_err(|error| error.message)
}

fn spawn_signal_listener(cancel: CancellationToken) -> io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("apilite-cli-signal".to_string())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async move {
                #[cfg(windows)]
                {
                    if let Ok(mut ctrl_break) = tokio::signal::windows::ctrl_break() {
                        let wake = cancel.clone();
                        tokio::select! {
                            _ = wake.cancelled() => return,
                            _ = tokio::signal::ctrl_c() => {}
                            _ = ctrl_break.recv() => {}
                        }
                    } else {
                        let wake = cancel.clone();
                        tokio::select! {
                            _ = wake.cancelled() => return,
                            _ = tokio::signal::ctrl_c() => {}
                        }
                    }
                }
                #[cfg(not(windows))]
                {
                    let wake = cancel.clone();
                    tokio::select! {
                        _ = wake.cancelled() => return,
                        _ = tokio::signal::ctrl_c() => {}
                    }
                }
                cancel.cancel();
            });
        })
}

/// Production entry point used by the `apilite-cli` binary.
pub fn run_from_process() -> u8 {
    let args = match std::env::args_os()
        .skip(1)
        .map(|argument| argument.into_string())
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(args) => args,
        Err(_) => {
            let mut stderr = io::stderr().lock();
            write_stderr(
                &mut stderr,
                &stderr_line("INVALID_ARGUMENT", "arguments must be valid Unicode", &[]),
            );
            return EXIT_CONFIG;
        }
    };

    let cancel = CancellationToken::new();
    let signal_handle = match spawn_signal_listener(cancel.clone()) {
        Ok(handle) => handle,
        Err(_) => {
            let mut stderr = io::stderr().lock();
            write_stderr(
                &mut stderr,
                &stderr_line(
                    "INTERNAL_ERROR",
                    "failed to install interrupt listener",
                    &[],
                ),
            );
            return EXIT_INTERNAL;
        }
    };
    let transport = match ReqwestTransport::new() {
        Ok(transport) => transport,
        Err(error) => {
            let mut stderr = io::stderr().lock();
            write_stderr(&mut stderr, &stderr_line(error.code, &error.message, &[]));
            cancel.cancel();
            drop(signal_handle);
            return EXIT_INTERNAL;
        }
    };

    let stdin = io::stdin();
    let stdout = io::stdout();
    let stderr = io::stderr();
    let mut stdin_lock = stdin.lock();
    let mut stdout_lock = stdout.lock();
    let mut stderr_lock = stderr.lock();
    let exit_code = run_with_io(
        &args,
        &mut stdin_lock,
        &mut stdout_lock,
        &mut stderr_lock,
        cancel.clone(),
        &transport,
    );
    cancel.cancel();
    drop(signal_handle);
    exit_code
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{CaseResult, CaseStatus};

    fn case(status: CaseStatus, id: String, reason: Option<String>) -> CaseResult {
        CaseResult {
            case_id: id,
            collection_id: "col".to_string(),
            request_id: "req".to_string(),
            iteration: 1,
            occurrence: 1,
            status,
            reason,
            attempts: 1,
            retries: 0,
            duration_ms: 1,
            assertions: Vec::new(),
            response: None,
            response_preview: None,
            preview_omitted_reason: None,
            error: None,
            secret_taint: false,
        }
    }

    #[test]
    fn utf8_truncation_never_splits_a_character_and_respects_the_byte_limit() {
        let fitted = fit_utf8("ab汉", 4);
        assert_eq!(fitted, "ab");
        assert_eq!(fitted.len(), 2);
        let fitted = fit_utf8("a汉b", 4);
        assert_eq!(fitted, "a汉");
        assert_eq!(fitted.len(), 4);
    }

    #[test]
    fn single_line_replaces_terminal_controls_and_line_separators() {
        let sanitized = single_line("a\u{1b}[31mb\nc\r\u{2028}d\u{2029}e");
        assert_eq!(sanitized, "a [31mb c  d e");
    }

    #[test]
    fn case_line_is_bounded_single_line_and_scrubs_its_id_and_reason() {
        let secret = "CLI-UNIT-SECRET-72f3a91c";
        let long = "汉".repeat(400);
        let result = case(
            CaseStatus::Error,
            format!("id\n{secret}\u{1b}[31m{long}"),
            Some(format!("{secret}\u{1b}[0m{long}")),
        );
        let line = case_output_line(&result, &[secret.to_string()]);
        assert!(line.len() <= MAX_STDOUT_LINE_BYTES, "{} bytes", line.len());
        assert!(line.ends_with('\n'));
        assert_eq!(line.matches('\n').count(), 1);
        assert!(!line.contains('\u{1b}'));
        assert!(!line.contains(secret));
        assert!(line.contains("[REDACTED]"));
    }

    #[test]
    fn progress_budget_truncates_once_and_keeps_the_notice_within_budget() {
        let long = "x".repeat(200);
        let cases: Vec<CaseResult> = (0..32)
            .map(|index| {
                case(
                    CaseStatus::Passed,
                    format!("case-{index}-{long}"),
                    Some(long.clone()),
                )
            })
            .collect();
        let mut stdout = Vec::new();
        write_progress(&mut stdout, &cases, &[], 2_048).expect("write progress");
        let output = String::from_utf8(stdout).expect("UTF-8 progress");
        assert!(output.len() <= 2_048, "{} bytes", output.len());
        assert!(output.ends_with('\n'));
        assert_eq!(output.matches("output truncated").count(), 1);
        assert!(output
            .lines()
            .all(|line| line.len() < MAX_STDOUT_LINE_BYTES));
        assert!(
            !output.contains("case-31-"),
            "later case lines must be omitted"
        );
    }

    #[test]
    fn summary_lines_scrub_untrusted_reason_text() {
        let secret = "CLI-UNIT-SUMMARY-SECRET";
        let result = RunResult {
            duration_ms: 1,
            status: RunStatus::Error,
            exit_code: 4,
            termination: crate::runner::Termination {
                reason: secret.to_string(),
                message: None,
            },
            summary: crate::runner::RunSummary {
                total: 0,
                passed: 0,
                failed: 0,
                error: 0,
                skipped: 0,
                cancelled: 0,
                attempts: 0,
                retries: 0,
                assertions: crate::runner::AssertionSummary {
                    total: 0,
                    passed: 0,
                    failed: 0,
                },
            },
            cases: Vec::new(),
            warnings: Vec::new(),
            observed_requests: Vec::new(),
            report_committed: false,
        };
        let [summary, outcome] = summary_output_lines(&result, &[secret.to_string()]);
        assert!(!summary.contains(secret) && !outcome.contains(secret));
        assert!(outcome.contains("[REDACTED]"));
        assert!(summary.len() <= MAX_STDOUT_LINE_BYTES);
        assert!(outcome.len() <= MAX_STDOUT_LINE_BYTES);
    }

    struct WaitForCancelTransport;

    impl RunnerTransport for WaitForCancelTransport {
        fn send(
            &self,
            _request: &RunnerRequest,
            meta: &AttemptMeta<'_>,
        ) -> Result<TransportResponse, TransportFailure> {
            while !meta.cancel.is_cancelled() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            // The kernel checks cancellation after send returns; returning this
            // placeholder mirrors the production adapter's cancellation path.
            Ok(cancelled_placeholder())
        }
    }

    #[test]
    fn cancelled_run_returns_exit_three_and_a_cancelled_summary() {
        let directory = tempfile::tempdir().expect("tempdir");
        let workspace_path = directory.path().join("workspace.json");
        std::fs::write(
            &workspace_path,
            serde_json::to_vec(&serde_json::json!({
                "collections": [{
                    "id": "col",
                    "requests": [{
                        "id": "req",
                        "method": "GET",
                        "url": "http://runner.invalid/cancel"
                    }]
                }]
            }))
            .expect("serialize workspace"),
        )
        .expect("write workspace");
        let args: Vec<String> = vec![
            "run",
            "--workspace",
            workspace_path.to_str().expect("UTF-8 temp path"),
            "--collection",
            "col",
            "--run-timeout-ms",
            "60000",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        let cancel = CancellationToken::new();
        let trigger = cancel.clone();
        let trigger_thread = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(80));
            trigger.cancel();
        });
        let mut stdin = io::empty();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let exit_code = run_with_io(
            &args,
            &mut stdin,
            &mut stdout,
            &mut stderr,
            cancel,
            &WaitForCancelTransport,
        );
        trigger_thread.join().expect("cancel trigger thread");

        assert_eq!(exit_code, 3);
        assert!(
            stderr.is_empty(),
            "stderr: {}",
            String::from_utf8_lossy(&stderr)
        );
        let output = String::from_utf8(stdout).expect("UTF-8 stdout");
        assert!(output.contains("status=cancelled"), "{output}");
        assert!(
            output.contains("summary total=1 passed=0 failed=0"),
            "{output}"
        );
        assert!(
            output.contains("result status=cancelled exitCode=3 meaning=cancelled"),
            "{output}"
        );
    }
}
