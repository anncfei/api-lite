pub mod cli;
mod commands;
mod crypto;
mod db;
mod error;
mod http;
mod models;
mod paths;
mod privacy;
mod redact;
pub mod report;
pub mod runner;
pub mod runner_progress;
pub mod runner_service;
mod scripts;
mod state;
mod ws;

use state::AppState;
use std::time::Duration;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .max_file_size(5 * 1024 * 1024)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5))
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            let paths = paths::DataPaths::new()?;
            let removed = paths.cleanup_temp(Duration::from_secs(24 * 3600));
            if removed > 0 {
                log::info!("已清理 {removed} 个过期临时响应文件");
            }
            let db = db::Db::open(&paths.db_path, &paths)?;
            app.manage(AppState::new(
                paths,
                db,
                app.package_info().version.to_string(),
            ));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                if let Some(state) = window.app_handle().try_state::<AppState>() {
                    state.http.cancel_all();
                    state.ws.cancel_all();
                    state.runner.cancel_all();
                    state.db.checkpoint();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::collections_list,
            commands::collection_save,
            commands::collection_delete,
            commands::requests_list,
            commands::request_save,
            commands::request_delete,
            commands::environments_list,
            commands::environment_save,
            commands::environment_delete,
            commands::variables_apply,
            commands::settings_get,
            commands::settings_set,
            commands::save_global_variables,
            commands::history_list,
            commands::history_add,
            commands::legacy_history_status,
            commands::resolve_legacy_history,
            commands::history_delete,
            commands::history_clear,
            commands::http_send,
            commands::http_cancel,
            commands::http_cancel_all,
            commands::ws_connect,
            commands::ws_send,
            commands::ws_close,
            commands::script_run,
            commands::backup_create,
            commands::backup_create_sensitive,
            commands::backup_list,
            commands::backup_delete,
            commands::backup_restore,
            commands::data_reset,
            commands::open_folder,
            commands::reveal_file,
            commands::temp_delete,
            commands::temp_clear,
            commands::app_restart,
            commands::app_quit,
            commands::window_focus,
            commands::runner_start,
            commands::runner_poll,
            commands::runner_cancel,
            commands::runner_history,
        ]);

    let app = builder
        .build(tauri::generate_context!())
        .expect("error while building ApiLite");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                state.http.cancel_all();
                state.ws.cancel_all();
                state.runner.cancel_all();
                state.db.checkpoint();
            }
        }
    });
}
