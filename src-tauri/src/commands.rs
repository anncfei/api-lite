use crate::db::Db;
use crate::error::AppResult;
use crate::http;
use crate::models::{HttpEvent, ScriptOutcome, ScriptRunArgs, SendArgs, WsConnectArgs};
use crate::report::RecentRunSummary;
use crate::runner::{RunPlan, WorkspaceSnapshot};
use crate::runner_service::{RunnerCancelled, RunnerReportOptions, RunnerSnapshot, RunnerStarted};
use crate::scripts;
use crate::state::AppState;
use crate::ws;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tokio_util::sync::CancellationToken;

fn err_string(err: impl std::fmt::Display) -> String {
    err.to_string()
}

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> Value {
    json!({
        "name": "ApiLite",
        "version": state.version,
        "platform": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "dataDir": state.paths.data_dir.to_string_lossy(),
        "dbPath": state.paths.db_path.to_string_lossy(),
        "backupsDir": state.paths.backups_dir.to_string_lossy(),
        "logsDir": state.paths.logs_dir.to_string_lossy(),
    })
}

#[tauri::command]
pub async fn collections_list(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(|db| db.collections_list().map(Value::Array))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn collection_save(data: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(move |db| db.collection_save(data))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn collection_delete(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db.clone();
    db.blocking(move |db| db.collection_delete(&id))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn requests_list(
    collection_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(move |db| db.requests_list(collection_id.as_deref()).map(Value::Array))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn request_save(data: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(move |db| db.request_save(data))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn request_delete(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db.clone();
    db.blocking(move |db| db.request_delete(&id))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn environments_list(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(|db| db.environments_list().map(Value::Array))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn environment_save(data: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(move |db| db.environment_save(data))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn environment_delete(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db.clone();
    db.blocking(move |db| db.environment_delete(&id))
        .await
        .map_err(err_string)
}

/// Merge a script delta into an environment, collection, or the global scope.
/// Returns `applied=false` when the target no longer exists.
#[tauri::command]
pub async fn variables_apply(
    scope: String,
    id: Option<String>,
    set: HashMap<String, String>,
    removed: Vec<String>,
    secret_updates: Option<Vec<String>>,
    state: State<'_, AppState>,
) -> Result<crate::db::VariableApplyResult, String> {
    let db = state.db.clone();
    let secret_updates = secret_updates.unwrap_or_default();
    db.blocking(move |db| {
        db.variables_apply(&scope, id.as_deref(), &set, &removed, &secret_updates)
    })
    .await
    .map_err(err_string)
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(|db| db.settings_get())
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn settings_set(patch: Value, state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(move |db| db.settings_set(&patch))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn save_global_variables(
    variables: Value,
    expected_revision: Option<u64>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(move |db| db.global_variables_save(variables, expected_revision))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn history_list(
    limit: Option<i64>,
    offset: Option<i64>,
    query: Option<String>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(move |db| {
        db.history_list(
            limit.unwrap_or(200).clamp(1, 2000),
            offset.unwrap_or(0).max(0),
            query.as_deref(),
        )
        .map(Value::Array)
    })
    .await
    .map_err(err_string)
}

#[tauri::command]
pub async fn history_add(data: Value, state: State<'_, AppState>) -> Result<String, String> {
    let db = state.db.clone();
    db.blocking(move |db| db.history_add(data, "redacted", &[]))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn legacy_history_status(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    db.blocking(|db| db.legacy_history_status())
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn resolve_legacy_history(
    action: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let db = state.db.clone();
    db.blocking(move |db| db.resolve_legacy_history(&action))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn history_delete(id: String, state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db.clone();
    db.blocking(move |db| db.history_delete(&id))
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn history_clear(state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db.clone();
    db.blocking(|db| db.history_clear())
        .await
        .map_err(err_string)
}

#[tauri::command]
pub async fn http_send(
    args: SendArgs,
    channel: Channel<HttpEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let token = CancellationToken::new();
    let id = args.id.clone();
    state.http.start(&id, token.clone());
    let db = state.db.clone();
    let paths = state.paths.clone();
    let manager = state.http.clone();
    let result = http::execute(args, channel, paths, token, db, &manager).await;
    state.http.finish(&id);
    result.map_err(err_string)
}

#[tauri::command]
pub fn http_cancel(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.http.cancel(&id);
    Ok(())
}

#[tauri::command]
pub fn http_cancel_all(state: State<'_, AppState>) -> Result<(), String> {
    state.http.cancel_all();
    Ok(())
}

#[tauri::command]
pub async fn ws_connect(
    args: WsConnectArgs,
    channel: Channel<crate::models::WsEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let token = CancellationToken::new();
    let manager = state.ws.clone();
    let (receiver, queued) = manager.begin(&args.id, &token);
    tauri::async_runtime::spawn(async move {
        if let Err(err) = ws::connect(args, channel, manager, token, receiver, queued).await {
            log::warn!("websocket ended with error: {err}");
        }
    });
    Ok(())
}

#[tauri::command]
pub fn ws_send(
    id: String,
    data: String,
    kind: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .ws
        .send(&id, kind.as_deref().unwrap_or("text"), &data)
        .map_err(err_string)
}

#[tauri::command]
pub fn ws_close(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.ws.close(&id);
    Ok(())
}

#[tauri::command]
pub async fn script_run(args: ScriptRunArgs) -> Result<ScriptOutcome, String> {
    let mode = args.mode;
    let code = args.code;
    let request = args.request;
    let response = args.response;
    let variables = args.variables;
    let env_vars = args.env_vars;
    let collection_vars = args.collection_vars;
    let global_vars = args.global_vars;
    let result = tauri::async_runtime::spawn_blocking(move || {
        scripts::execute(
            &mode,
            &code,
            &request,
            &response,
            &variables,
            &env_vars,
            &collection_vars,
            &global_vars,
        )
    })
    .await
    .map_err(|err| format!("脚本任务失败: {err}"))?;
    Ok(result)
}

#[tauri::command]
pub async fn backup_create(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    let dir = state.paths.backups_dir.clone();
    let path = db
        .blocking(move |db| db.backup(&dir))
        .await
        .map_err(err_string)?;
    Ok(json!({
        "path": path.to_string_lossy(),
        "name": path.file_name().and_then(|v| v.to_str()).unwrap_or(""),
    }))
}

#[tauri::command]
pub async fn backup_create_sensitive(state: State<'_, AppState>) -> Result<Value, String> {
    let db = state.db.clone();
    let dir = state.paths.backups_dir.clone();
    let path = db
        .blocking(move |db| db.backup_sensitive(&dir))
        .await
        .map_err(err_string)?;
    Ok(json!({
        "path": path.to_string_lossy(),
        "name": path.file_name().and_then(|v| v.to_str()).unwrap_or(""),
    }))
}

#[tauri::command]
pub fn backup_list(state: State<'_, AppState>) -> Result<Value, String> {
    Db::list_backups(&state.paths.backups_dir)
        .map(Value::Array)
        .map_err(err_string)
}

#[tauri::command]
pub fn backup_delete(name: String, state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.paths.backups_dir.clone();
    Db::delete_backup(&dir, &name).map_err(err_string)
}

#[tauri::command]
pub async fn backup_restore(
    name: String,
    acknowledge_legacy: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let path = state.paths.backup_file(&name).map_err(err_string)?;
    let db = state.db.clone();
    let paths = state.paths.clone();
    db.blocking(move |db| {
        db.schedule_restore_checked(&paths, &path, acknowledge_legacy.unwrap_or(false))
    })
    .await
    .map_err(err_string)
}

#[tauri::command]
pub fn temp_delete(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.paths.delete_temp(&id).map_err(err_string)
}

#[tauri::command]
pub fn temp_clear(state: State<'_, AppState>) -> Result<usize, String> {
    Ok(state.paths.clear_temp())
}

#[tauri::command]
pub async fn data_reset(state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db.clone();
    let paths = state.paths.clone();
    db.blocking(move |db| db.schedule_reset(&paths))
        .await
        .map_err(err_string)
}

fn open_in_explorer(path: &Path) -> AppResult<()> {
    if !path.exists() {
        return Err(crate::error::AppError::msg("目录不存在"));
    }
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map_err(|err| crate::error::AppError::msg(format!("打开目录失败: {err}")))?;
    Ok(())
}

#[tauri::command]
pub fn open_folder(kind: Option<String>, state: State<'_, AppState>) -> Result<(), String> {
    let path = match kind.as_deref().unwrap_or("data") {
        "logs" => state.paths.logs_dir.clone(),
        "backups" => state.paths.backups_dir.clone(),
        "temp" => state.paths.temp_dir.clone(),
        _ => state.paths.data_dir.clone(),
    };
    open_in_explorer(&path).map_err(err_string)
}

#[tauri::command]
pub fn reveal_file(path: String, state: State<'_, AppState>) -> Result<(), String> {
    let path = PathBuf::from(path);
    if !path.exists() {
        return Err("文件不存在".to_string());
    }
    if !state.paths.is_allowed_path(&path) {
        return Err("不允许打开数据目录之外的文件".to_string());
    }
    std::process::Command::new("explorer.exe")
        .arg(format!("/select,{}", path.to_string_lossy()))
        .spawn()
        .map_err(|err| format!("打开文件失败: {err}"))?;
    Ok(())
}

#[tauri::command]
pub fn app_restart(app: AppHandle) {
    app.restart();
}

#[tauri::command]
pub fn app_quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn window_focus(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

// Keep plan validation, result snapshots and command serialization off the
// native event loop; the service methods themselves never await the worker.
#[tauri::command(async)]
pub fn runner_start(
    plan: RunPlan,
    workspace: WorkspaceSnapshot,
    reports: Option<RunnerReportOptions>,
    state: State<'_, AppState>,
) -> Result<RunnerStarted, String> {
    state
        .runner
        .start_with_reports(plan, workspace, reports.unwrap_or_default())
        .map_err(err_string)
}

#[tauri::command(async)]
pub fn runner_poll(run_id: String, state: State<'_, AppState>) -> Result<RunnerSnapshot, String> {
    state.runner.poll(&run_id).map_err(err_string)
}

#[tauri::command(async)]
pub fn runner_cancel(
    run_id: String,
    state: State<'_, AppState>,
) -> Result<RunnerCancelled, String> {
    state.runner.cancel(&run_id).map_err(err_string)
}

#[tauri::command(async)]
pub fn runner_history(state: State<'_, AppState>) -> Vec<RecentRunSummary> {
    state.runner.history()
}
