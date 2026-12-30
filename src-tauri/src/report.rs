//! Machine-readable run reports (ADR-0005 §6.1/§6.2).
//!
//! This module only turns an existing in-memory `RunResult` into the public
//! report contract and writes it to caller-chosen paths. It does not expose
//! CLI/GUI commands, schedule runs or mutate any project store. Every report
//! is rendered completely and bounded to `MAX_REPORT_BYTES` before any file is
//! replaced; a failed write is reported and never leaves a truncated JSON/XML
//! file or a temporary file behind.

use std::collections::{HashSet, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{SecondsFormat, TimeZone, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::runner::{
    truncate_diagnostic, CapturePolicy, CaseResult, CaseStatus, FailurePolicy, RunPlan, RunResult,
    RunStatus, RunSummary, RunWarning, Selection, Termination, MAX_DIAGNOSTIC_TEXT_BYTES,
};

/// Schema identifier carried by every JSON report.
pub const REPORT_SCHEMA_VERSION: &str = "apilite.runner.report/v1";

/// Hard bound for any rendered report (JSON or JUnit). A larger report is a
/// write failure; it is never truncated into valid-looking JSON/XML.
pub const MAX_REPORT_BYTES: usize = 16 * 1024 * 1024;

/// Stable machine code used for serialization/size/path failures.
pub const REPORT_WRITE_FAILED: &str = "report_write_failed";

/// Failure while rendering or persisting a report. Deliberately carries no
/// report content, request data or secret material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportError {
    pub code: &'static str,
    pub message: String,
}

impl ReportError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            code: REPORT_WRITE_FAILED,
            message: message.into(),
        }
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for ReportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ReportError {}

/// Supported report encodings. JUnit is a fixed mapping of the same result;
/// it carries no custom schema beyond the documented testsuite properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Json,
    Junit,
}

impl ReportFormat {
    pub fn name(self) -> &'static str {
        match self {
            ReportFormat::Json => "json",
            ReportFormat::Junit => "junit",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ReportFormat::Json => "json",
            ReportFormat::Junit => "xml",
        }
    }
}

/// Plan projection embedded in a report. Runtime variable values are
/// deliberately excluded: they may contain secrets and are not part of the
/// report contract.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReportPlan {
    pub collection_id: String,
    pub environment_id: Option<String>,
    pub iterations: u32,
    pub selection: Selection,
    pub failure_policy: FailurePolicy,
    pub max_attempts: u32,
    pub delay_ms: u64,
    pub concurrency: u32,
    pub run_timeout_ms: u64,
    pub capture: CapturePolicy,
    pub preview_bytes: u32,
    pub persist_script_writes: bool,
}

impl ReportPlan {
    pub fn from_plan(plan: &RunPlan) -> Self {
        Self {
            collection_id: plan.collection_id.clone(),
            environment_id: plan.environment_id.clone(),
            iterations: plan.iterations,
            selection: plan.selection.clone(),
            failure_policy: plan.failure_policy,
            max_attempts: plan.max_attempts,
            delay_ms: plan.delay_ms,
            concurrency: plan.concurrency,
            run_timeout_ms: plan.run_timeout_ms,
            capture: plan.capture,
            preview_bytes: plan.preview_bytes,
            persist_script_writes: plan.persist_script_writes,
        }
    }
}

/// The single JSON report shape. Field order follows ADR-0005 §6.1 so the
/// rendered document is deterministic for a given result.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunReport {
    pub schema_version: String,
    pub run_id: String,
    pub started_at: String,
    pub finished_at: String,
    pub duration_ms: u64,
    pub status: RunStatus,
    pub exit_code: u8,
    pub plan: ReportPlan,
    pub termination: Termination,
    pub summary: RunSummary,
    pub cases: Vec<CaseResult>,
    pub warnings: Vec<RunWarning>,
}

impl RunReport {
    /// Generate an opaque run identifier for a new report.
    pub fn new_run_id() -> String {
        Uuid::new_v4().to_string()
    }

    /// Build a report from the plan and its in-memory result. `started_at_ms`
    /// is a UTC Unix timestamp in milliseconds; `finishedAt` is derived from
    /// `durationMs`, so no wall clock is consulted here.
    pub fn from_result(
        plan: &RunPlan,
        result: &RunResult,
        run_id: &str,
        started_at_ms: u64,
    ) -> Self {
        Self {
            schema_version: REPORT_SCHEMA_VERSION.to_string(),
            run_id: run_id.to_string(),
            started_at: format_timestamp(started_at_ms),
            finished_at: format_timestamp(started_at_ms.saturating_add(result.duration_ms)),
            duration_ms: result.duration_ms,
            status: result.status.clone(),
            exit_code: result.exit_code,
            plan: ReportPlan::from_plan(plan),
            termination: result.termination.clone(),
            summary: result.summary.clone(),
            cases: result.cases.clone(),
            warnings: result.warnings.clone(),
        }
    }

    /// Render the complete JSON report. Fails instead of truncating when the
    /// document would exceed `MAX_REPORT_BYTES`.
    pub fn to_json_bytes(&self) -> Result<Vec<u8>, ReportError> {
        let bytes = serde_json::to_vec(self).map_err(|error| {
            ReportError::new(format!("failed to serialize run report: {error}"))
        })?;
        ensure_report_size("JSON", bytes.len())?;
        Ok(bytes)
    }

    /// Render the fixed JUnit mapping of the same result. No response
    /// previews, request headers/bodies, scripts or stack traces are emitted.
    pub fn to_junit_bytes(&self) -> Result<Vec<u8>, ReportError> {
        let mut xml = String::new();
        let total_time = format_seconds(self.duration_ms);
        let skipped = self.summary.skipped.saturating_add(self.summary.cancelled);
        xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        xml.push_str(&format!(
            "<testsuites name=\"ApiLite Runner\" tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\" time=\"{}\">\n",
            self.summary.total, self.summary.failed, self.summary.error, skipped, total_time
        ));
        xml.push_str(&format!(
            "  <testsuite name=\"apilite.runner\" tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\" time=\"{}\" timestamp=\"{}\">\n",
            self.summary.total,
            self.summary.failed,
            self.summary.error,
            skipped,
            total_time,
            xml_escape(&self.started_at)
        ));
        xml.push_str("    <properties>\n");
        xml.push_str(&format!(
            "      <property name=\"apilite.status\" value=\"{}\"/>\n",
            run_status_name(&self.status)
        ));
        xml.push_str(&format!(
            "      <property name=\"apilite.exitCode\" value=\"{}\"/>\n",
            self.exit_code
        ));
        xml.push_str("    </properties>\n");

        for case in &self.cases {
            let classname = format!("apilite.{}", case.collection_id);
            let name = format!("{}#{}.{}", case.request_id, case.iteration, case.occurrence);
            xml.push_str(&format!(
                "    <testcase classname=\"{}\" name=\"{}\" time=\"{}\"",
                xml_escape(&classname),
                xml_escape(&name),
                format_seconds(case.duration_ms)
            ));
            let body = junit_case_body(case);
            match body {
                None => xml.push_str("/>\n"),
                Some(body) => {
                    xml.push_str(">\n");
                    xml.push_str(&body);
                    xml.push_str("    </testcase>\n");
                }
            }
        }

        xml.push_str("  </testsuite>\n</testsuites>\n");
        ensure_report_size("JUnit", xml.len())?;
        Ok(xml.into_bytes())
    }
}

fn ensure_report_size(kind: &str, bytes: usize) -> Result<(), ReportError> {
    if bytes > MAX_REPORT_BYTES {
        return Err(ReportError::new(format!(
            "{kind} report is {bytes} bytes, exceeding the {MAX_REPORT_BYTES} byte limit"
        )));
    }
    Ok(())
}

fn format_timestamp(unix_ms: u64) -> String {
    let seconds = (unix_ms / 1_000) as i64;
    let millis = (unix_ms % 1_000) as u32;
    Utc.timestamp_opt(seconds, millis * 1_000_000)
        .single()
        .map(|stamp| stamp.to_rfc3339_opts(SecondsFormat::Millis, true))
        .unwrap_or_else(|| "1970-01-01T00:00:00.000Z".to_string())
}

fn format_seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1_000, ms % 1_000)
}

fn run_status_name(status: &RunStatus) -> &'static str {
    match status {
        RunStatus::Passed => "passed",
        RunStatus::Failed => "failed",
        RunStatus::Cancelled => "cancelled",
        RunStatus::Error => "error",
    }
}

/// Child element(s) of one `<testcase>`. `None` means a passed case with an
/// empty body; every other status maps to exactly one documented child.
fn junit_case_body(case: &CaseResult) -> Option<String> {
    match case.status {
        CaseStatus::Passed => None,
        CaseStatus::Failed => {
            let mut lines: Vec<String> = case
                .assertions
                .iter()
                .filter(|assertion| assertion.status == "failed")
                .map(|assertion| match assertion.error.as_deref() {
                    Some(error) => format!("{}: {error}", assertion.id),
                    None => format!("{}: assertion failed", assertion.id),
                })
                .collect();
            if lines.is_empty() {
                lines.push("assertion failed".to_string());
            }
            let detail = truncate_diagnostic(&lines.join("\n"), MAX_DIAGNOSTIC_TEXT_BYTES);
            let summary = truncate_diagnostic(&lines.join("; "), MAX_DIAGNOSTIC_TEXT_BYTES);
            Some(format!(
                "      <failure type=\"AssertionFailure\" message=\"{}\">{}</failure>\n",
                xml_escape(&summary),
                xml_escape(&detail)
            ))
        }
        CaseStatus::Error => {
            let (code, message) = match case.error.as_ref() {
                Some(error) => (
                    error.code.as_str(),
                    error.message.as_deref().unwrap_or("").to_string(),
                ),
                None => (
                    case.reason.as_deref().unwrap_or("internal_error"),
                    String::new(),
                ),
            };
            let message = truncate_diagnostic(&message, MAX_DIAGNOSTIC_TEXT_BYTES);
            Some(format!(
                "      <error type=\"{}\" message=\"{}\"/>\n",
                xml_escape(code),
                xml_escape(&message)
            ))
        }
        CaseStatus::Skipped | CaseStatus::Cancelled => {
            let message = match case.status {
                CaseStatus::Cancelled => case
                    .reason
                    .clone()
                    .unwrap_or_else(|| "cancelled".to_string()),
                _ => case.reason.clone().unwrap_or_else(|| "skipped".to_string()),
            };
            Some(format!(
                "      <skipped message=\"{}\"/>\n",
                xml_escape(&message)
            ))
        }
    }
}

/// Escape for XML attributes/text and drop characters that XML 1.0 forbids.
fn xml_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if !is_xml_char(ch) {
            continue;
        }
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn is_xml_char(ch: char) -> bool {
    matches!(ch, '\u{9}' | '\u{A}' | '\u{D}')
        || matches!(ch, '\u{20}'..='\u{D7FF}')
        || matches!(ch, '\u{E000}'..='\u{FFFD}')
        || matches!(ch, '\u{10000}'..='\u{10FFFF}')
}

/// Bounded, in-memory projection of a completed run. It is intentionally only
/// a list of run metadata and counts: cases, observed requests, response
/// previews, warning text, errors and secrets are not retained here.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecentRunSummary {
    pub run_id: String,
    pub started_at: String,
    pub finished_at: String,
    pub status: RunStatus,
    pub exit_code: u8,
    pub summary: RunSummary,
}

impl RecentRunSummary {
    fn from_report(report: &RunReport) -> Self {
        Self {
            run_id: report.run_id.clone(),
            started_at: report.started_at.clone(),
            finished_at: report.finished_at.clone(),
            status: report.status.clone(),
            exit_code: report.exit_code,
            summary: report.summary.clone(),
        }
    }
}

/// Maximum number of recent-run summaries kept by `RecentRunHistory`.
pub const MAX_RECENT_RUNS: usize = 50;

/// Volatile most-recent-first history for the current process. It is not a
/// project database and never survives an application restart.
#[derive(Debug)]
pub struct RecentRunHistory {
    entries: VecDeque<RecentRunSummary>,
}

impl Default for RecentRunHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl RecentRunHistory {
    pub fn new() -> Self {
        Self {
            entries: VecDeque::with_capacity(MAX_RECENT_RUNS),
        }
    }

    pub fn entries(&self) -> &VecDeque<RecentRunSummary> {
        &self.entries
    }

    pub fn latest(&self) -> Option<&RecentRunSummary> {
        self.entries.front()
    }

    /// Insert at the front, evicting the oldest entry beyond the hard bound.
    pub fn record(&mut self, report: &RunReport) {
        self.entries
            .push_front(RecentRunSummary::from_report(report));
        self.entries.truncate(MAX_RECENT_RUNS);
    }
}

/// Commit a run at the report boundary: render and write requested targets,
/// then record the resulting status in optional volatile history.
///
/// On write failure `result` is marked as `Error`/exit 4/`report_write_failed`
/// (its original cases and summary remain observable), the error summary is
/// recorded in history if provided, and `Err` is returned. There is no
/// success-looking return value in that case. With no targets, no file is
/// written and the run remains recordable as passed/failed/cancelled.
pub fn commit_run_report(
    plan: &RunPlan,
    result: &mut RunResult,
    run_id: &str,
    started_at_ms: u64,
    targets: &[(ReportFormat, &Path)],
    history: Option<&mut RecentRunHistory>,
) -> Result<RunReport, ReportError> {
    let report = RunReport::from_result(plan, result, run_id, started_at_ms);
    match write_report_files(&report, targets) {
        Ok(()) => {
            result.report_committed = true;
            if let Some(history) = history {
                history.record(&report);
            }
            Ok(report)
        }
        Err(error) => {
            result.report_committed = false;
            result.mark_report_write_failed(Some(&error.message));
            let failed_report = RunReport::from_result(plan, result, run_id, started_at_ms);
            if let Some(history) = history {
                history.record(&failed_report);
            }
            Err(error)
        }
    }
}

/// Render every requested report, stage each output in its destination
/// directory, then switch all destinations as one best-effort transaction.
/// Rendering, size, validation or staging failure touches no destination.
/// During the switch, existing destinations are moved to sibling backups;
/// if any rename fails, new files are removed, originals restored and
/// temporary files cleaned. Callers must treat an error as
/// `report_write_failed` and never as a committed report.
pub fn write_report_files(
    report: &RunReport,
    targets: &[(ReportFormat, &Path)],
) -> Result<(), ReportError> {
    if targets.is_empty() {
        return Ok(());
    }
    let mut seen: HashSet<PathBuf> = HashSet::with_capacity(targets.len());
    for (_, path) in targets {
        let key = destination_key(path).map_err(|error| target_error(path, &error))?;
        if !seen.insert(key) {
            return Err(ReportError::new(format!(
                "report destination {} is requested more than once",
                path.display()
            )));
        }
    }
    let mut rendered: Vec<Vec<u8>> = Vec::with_capacity(targets.len());
    for (format, _) in targets {
        let bytes = match format {
            ReportFormat::Json => report.to_json_bytes()?,
            ReportFormat::Junit => report.to_junit_bytes()?,
        };
        rendered.push(bytes);
    }

    // Stage every byte before moving any existing destination.
    let mut staged: Vec<PathBuf> = Vec::with_capacity(targets.len());
    for ((_, path), bytes) in targets.iter().zip(rendered.iter()) {
        match stage_file(path, bytes) {
            Ok(temp) => staged.push(temp),
            Err(error) => {
                for temp in &staged {
                    let _ = fs::remove_file(temp);
                }
                return Err(target_error(path, &error));
            }
        }
    }

    // Keep originals recoverable until every new file is installed.
    let mut backups: Vec<Option<PathBuf>> = vec![None; targets.len()];
    let mut installed: Vec<bool> = vec![false; targets.len()];
    let mut failure: Option<(usize, io::Error)> = None;

    for (index, (_, path)) in targets.iter().enumerate() {
        match fs::symlink_metadata(path) {
            Ok(metadata) => {
                if metadata.file_type().is_dir() {
                    failure = Some((
                        index,
                        io::Error::new(
                            io::ErrorKind::IsADirectory,
                            "report destination is a directory",
                        ),
                    ));
                    break;
                }
                let backup = match sibling_path(path, "bak") {
                    Ok(backup) => backup,
                    Err(error) => {
                        failure = Some((index, error));
                        break;
                    }
                };
                if let Err(error) = fs::rename(path, &backup) {
                    failure = Some((index, error));
                    break;
                }
                backups[index] = Some(backup);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                failure = Some((index, error));
                break;
            }
        }
    }

    if failure.is_none() {
        for (index, (_, path)) in targets.iter().enumerate() {
            match fs::rename(&staged[index], path) {
                Ok(()) => installed[index] = true,
                Err(error) => {
                    failure = Some((index, error));
                    break;
                }
            }
        }
    }

    if let Some((failed_index, error)) = failure {
        for index in 0..targets.len() {
            if installed[index] {
                let _ = fs::remove_file(targets[index].1);
            }
        }
        for (index, (_, path)) in targets.iter().enumerate() {
            if let Some(backup) = backups[index].take() {
                // An installed target was just removed; a target without an
                // installed file was never replaced. Either way the backup can
                // be restored at its original name.
                let _ = fs::rename(&backup, path);
            }
        }
        for temp in &staged {
            let _ = fs::remove_file(temp);
        }
        return Err(target_error(targets[failed_index].1, &error));
    }

    // Commit succeeded. Backup removal is best effort and never changes the
    // committed outcome or the report's status.
    for backup in backups.into_iter().flatten() {
        let _ = fs::remove_file(backup);
    }
    Ok(())
}

fn target_error(path: &Path, error: &io::Error) -> ReportError {
    ReportError::new(format!(
        "failed to write report to {}: {error}",
        path.display()
    ))
}

fn destination_key(path: &Path) -> io::Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "report destination has no file name",
        )
    })?;
    let parent = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    Ok(parent.join(file_name))
}

fn sibling_path(path: &Path, suffix: &str) -> io::Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "report destination has no file name",
        )
    })?;
    Ok(parent.join(format!(
        ".{}.{}.{suffix}",
        file_name.to_string_lossy(),
        Uuid::new_v4().simple()
    )))
}

fn stage_file(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let temp_path = sibling_path(path, "tmp")?;
    let result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(temp_path),
        Err(error) => {
            let _ = fs::remove_file(&temp_path);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_use_utc_millisecond_rfc3339() {
        assert_eq!(format_timestamp(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(format_timestamp(1_000), "1970-01-01T00:00:01.000Z");
        assert_eq!(format_timestamp(1_234), "1970-01-01T00:00:01.234Z");
        assert_eq!(
            format_timestamp(1_767_229_845_123),
            "2026-01-01T01:10:45.123Z"
        );
    }

    #[test]
    fn seconds_use_fixed_three_decimals() {
        assert_eq!(format_seconds(0), "0.000");
        assert_eq!(format_seconds(42), "0.042");
        assert_eq!(format_seconds(1_800_000), "1800.000");
    }

    #[test]
    fn xml_escape_escapes_metacharacters_and_drops_illegal_controls() {
        assert_eq!(
            xml_escape("a<&>\"'\u{0000}\u{0008}\u{000B}\u{001F}\t\n\r"),
            "a&lt;&amp;&gt;&quot;&apos;\t\n\r"
        );
        // Valid non-ASCII and supplementary-plane characters are preserved.
        assert_eq!(xml_escape("中文🙂"), "中文🙂");
    }

    #[test]
    fn diagnostic_truncation_respects_utf8_boundaries() {
        // 400 three-byte characters = 1200 bytes; 1024 is not a boundary.
        let text = "中".repeat(400);
        let truncated = truncate_diagnostic(&text, MAX_DIAGNOSTIC_TEXT_BYTES);
        assert_eq!(truncated.len(), 1_023);
        assert_eq!(truncated.chars().count(), 341);
        assert!(text.starts_with(&truncated));
        assert_eq!(truncate_diagnostic("short", 1_024), "short");
        // A boundary-aligned limit keeps exactly that many bytes.
        assert_eq!(truncate_diagnostic("é", 2).len(), 2);
        assert_eq!(truncate_diagnostic("é", 1), "");
    }
}
