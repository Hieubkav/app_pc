#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bird_core::{
    BirdEngine, BirdEvent, ColumnMeta, DatabaseSchemaGraph, DatabaseSummary, PhpIniProfile,
    PhpQuickSettings, PhpVersion, RuntimeSnapshot, SqlQueryResult, TableRowsPage, TableSummary,
};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use tauri::{Emitter, Manager, State, WindowEvent};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct AppState {
    engine: Arc<BirdEngine>,
}

fn map_err(err: anyhow::Error) -> String {
    format!("{err:#}")
}

#[tauri::command]
async fn get_snapshot(state: State<'_, AppState>) -> Result<RuntimeSnapshot, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.snapshot())
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
async fn start_all(state: State<'_, AppState>) -> Result<RuntimeSnapshot, String> {
    state.engine.start_all().await.map_err(map_err)
}

#[tauri::command]
async fn stop_all(state: State<'_, AppState>) -> Result<RuntimeSnapshot, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.stop_all())
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
async fn start_proxy(
    state: State<'_, AppState>,
    port: Option<u16>,
) -> Result<RuntimeSnapshot, String> {
    state.engine.start_proxy(port).await.map_err(map_err)
}

#[tauri::command]
async fn stop_proxy(state: State<'_, AppState>) -> Result<RuntimeSnapshot, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.stop_proxy())
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
async fn set_global_php(
    state: State<'_, AppState>,
    version: String,
) -> Result<RuntimeSnapshot, String> {
    let ver = PhpVersion::from_str_loose(&version)
        .ok_or_else(|| format!("Phiên bản PHP không hợp lệ: {version}"))?;
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.set_global_php(ver))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn warm_php(state: State<'_, AppState>, version: String) -> Result<RuntimeSnapshot, String> {
    let ver = PhpVersion::from_str_loose(&version)
        .ok_or_else(|| format!("Phiên bản PHP không hợp lệ: {version}"))?;
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.warm_php(ver))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn stop_php(state: State<'_, AppState>, version: String) -> Result<RuntimeSnapshot, String> {
    let ver = PhpVersion::from_str_loose(&version)
        .ok_or_else(|| format!("Phiên bản PHP không hợp lệ: {version}"))?;
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.stop_php(ver))
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
async fn set_site_php(
    state: State<'_, AppState>,
    site_id: String,
    version: String,
) -> Result<RuntimeSnapshot, String> {
    let ver = PhpVersion::from_str_loose(&version)
        .ok_or_else(|| format!("Phiên bản PHP không hợp lệ: {version}"))?;
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.set_site_php(&site_id, ver))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn toggle_site(
    state: State<'_, AppState>,
    site_id: String,
    enabled: bool,
) -> Result<RuntimeSnapshot, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.toggle_site(&site_id, enabled))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn add_park_path(state: State<'_, AppState>, path: String) -> Result<RuntimeSnapshot, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.add_park_path(PathBuf::from(path)))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn add_manual_site(
    state: State<'_, AppState>,
    name: String,
    root_path: String,
    php_version: String,
) -> Result<RuntimeSnapshot, String> {
    let ver = PhpVersion::from_str_loose(&php_version)
        .ok_or_else(|| format!("Phiên bản PHP không hợp lệ: {php_version}"))?;
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.add_manual_site(name, PathBuf::from(root_path), ver))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn rescan_sites(state: State<'_, AppState>) -> Result<RuntimeSnapshot, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.rescan_sites())
        .await
        .map_err(|e| format!("Task join error: {e}"))
}

#[tauri::command]
async fn sync_hosts(state: State<'_, AppState>) -> Result<(usize, RuntimeSnapshot), String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.sync_hosts())
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn start_mysql(state: State<'_, AppState>) -> Result<RuntimeSnapshot, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.start_mysql())
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn stop_mysql(state: State<'_, AppState>) -> Result<RuntimeSnapshot, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.stop_mysql())
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
fn clear_traces(state: State<'_, AppState>) {
    state.engine.clear_traces();
}

#[tauri::command]
fn clear_logs(state: State<'_, AppState>) {
    state.engine.clear_logs();
}

#[tauri::command]
async fn db_list_databases(state: State<'_, AppState>) -> Result<Vec<DatabaseSummary>, String> {
    state.engine.db_list_databases().await.map_err(map_err)
}

#[tauri::command]
async fn db_list_tables(
    state: State<'_, AppState>,
    database: String,
) -> Result<Vec<TableSummary>, String> {
    state.engine.db_list_tables(&database).await.map_err(map_err)
}

#[tauri::command]
async fn db_describe_table(
    state: State<'_, AppState>,
    database: String,
    table: String,
) -> Result<Vec<ColumnMeta>, String> {
    state
        .engine
        .db_describe_table(&database, &table)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn db_browse_table(
    state: State<'_, AppState>,
    database: String,
    table: String,
    page: u64,
    page_size: u64,
    search: Option<String>,
) -> Result<TableRowsPage, String> {
    state
        .engine
        .db_browse_table(&database, &table, page, page_size, search.as_deref())
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn db_execute_sql(
    state: State<'_, AppState>,
    database: Option<String>,
    sql: String,
) -> Result<SqlQueryResult, String> {
    state
        .engine
        .db_execute_sql(database.as_deref(), &sql)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn db_create_database(state: State<'_, AppState>, name: String) -> Result<(), String> {
    state.engine.db_create_database(&name).await.map_err(map_err)
}

#[tauri::command]
async fn db_backup_database(
    state: State<'_, AppState>,
    database: String,
) -> Result<String, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.db_backup_database(&database))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn db_get_schema_graph(
    state: State<'_, AppState>,
    database: String,
) -> Result<DatabaseSchemaGraph, String> {
    state
        .engine
        .db_get_schema_graph(&database)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn php_ini_read(state: State<'_, AppState>, version: String) -> Result<PhpIniProfile, String> {
    let ver = PhpVersion::from_str_loose(&version)
        .ok_or_else(|| format!("Phiên bản PHP không hợp lệ: {version}"))?;
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.php_ini_read(ver))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn php_ini_toggle_extension(
    state: State<'_, AppState>,
    version: String,
    name: String,
    enabled: bool,
) -> Result<PhpIniProfile, String> {
    let ver = PhpVersion::from_str_loose(&version)
        .ok_or_else(|| format!("Phiên bản PHP không hợp lệ: {version}"))?;
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.php_ini_toggle_extension(ver, &name, enabled))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn php_ini_update_settings(
    state: State<'_, AppState>,
    version: String,
    settings: PhpQuickSettings,
) -> Result<PhpIniProfile, String> {
    let ver = PhpVersion::from_str_loose(&version)
        .ok_or_else(|| format!("Phiên bản PHP không hợp lệ: {version}"))?;
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.php_ini_update_settings(ver, &settings))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn php_ini_save_raw(
    state: State<'_, AppState>,
    version: String,
    content: String,
) -> Result<PhpIniProfile, String> {
    let ver = PhpVersion::from_str_loose(&version)
        .ok_or_else(|| format!("Phiên bản PHP không hợp lệ: {version}"))?;
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.php_ini_save_raw(ver, &content))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
fn open_in_explorer(path: String) -> Result<(), String> {
    Command::new("explorer")
        .arg(path)
        .spawn()
        .map_err(|e| format!("Không mở được Explorer: {e}"))?;
    Ok(())
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let mut cmd = Command::new("cmd");
    cmd.args(["/C", "start", "", &url]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()
        .map_err(|e| format!("Không mở được trình duyệt: {e}"))?;
    Ok(())
}

fn main() {
    let engine = BirdEngine::init();
    let shutdown_engine = Arc::clone(&engine);

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .manage(AppState {
            engine: Arc::clone(&engine),
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let stream_engine = Arc::clone(&engine);

            tauri::async_runtime::spawn(async move {
                stream_engine.spawn_telemetry_loop();
                let mut rx = stream_engine.subscribe();
                loop {
                    match rx.recv().await {
                        Ok(event) => {
                            let event_name = match &event {
                                BirdEvent::Snapshot(_) => "bird:snapshot",
                                BirdEvent::HttpTrace(_) => "bird:trace",
                                BirdEvent::Telemetry(_) => "bird:telemetry",
                                BirdEvent::Log(_) => "bird:log",
                            };
                            let _ = handle.emit(event_name, &event);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            let snap = stream_engine.snapshot();
                            let _ = handle.emit(
                                "bird:snapshot",
                                &BirdEvent::Snapshot(Box::new(snap)),
                            );
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });

            if let Some(window) = app.get_webview_window("main") {
                let close_engine = Arc::clone(&shutdown_engine);
                window.on_window_event(move |event| {
                    if let WindowEvent::Destroyed = event {
                        close_engine.stop_all();
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            start_all,
            stop_all,
            start_proxy,
            stop_proxy,
            set_global_php,
            warm_php,
            stop_php,
            set_site_php,
            toggle_site,
            add_park_path,
            add_manual_site,
            rescan_sites,
            sync_hosts,
            start_mysql,
            stop_mysql,
            clear_traces,
            clear_logs,
            db_list_databases,
            db_list_tables,
            db_describe_table,
            db_browse_table,
            db_execute_sql,
            db_create_database,
            db_backup_database,
            db_get_schema_graph,
            php_ini_read,
            php_ini_toggle_extension,
            php_ini_update_settings,
            php_ini_save_raw,
            open_in_explorer,
            open_url,
        ])
        .run(tauri::generate_context!())
        .expect("Lỗi khởi chạy Bird Desktop");
}
