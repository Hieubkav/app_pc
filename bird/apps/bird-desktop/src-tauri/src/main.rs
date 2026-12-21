#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bird_core::{
    BirdEngine, BirdEvent, ColumnMeta, DatabaseSchemaGraph, DatabaseSummary, PhpIniProfile,
    PhpQuickSettings, PhpVersion, RuntimeSnapshot, SqlQueryResult, SqlTransferResult,
    TableRowsPage, TableSummary,
};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tauri::{Emitter, State, WindowEvent};

#[cfg(windows)]
mod win_dialog {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    #[repr(C)]
    #[allow(non_snake_case)]
    struct OPENFILENAMEW {
        lStructSize: u32,
        hwndOwner: *mut c_void,
        hInstance: *mut c_void,
        lpstrFilter: *const u16,
        lpstrCustomFilter: *mut u16,
        nMaxCustFilter: u32,
        nFilterIndex: u32,
        lpstrFile: *mut u16,
        nMaxFile: u32,
        lpstrFileTitle: *mut u16,
        nMaxFileTitle: u32,
        lpstrInitialDir: *const u16,
        lpstrTitle: *const u16,
        Flags: u32,
        nFileOffset: u16,
        nFileExtension: u16,
        lpstrDefExt: *const u16,
        lCustData: isize,
        lpfnHook: *const c_void,
        lpTemplateName: *const u16,
        pvReserved: *mut c_void,
        dwReserved: u32,
        FlagsEx: u32,
    }

    const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_EXPLORER: u32 = 0x0008_0000;

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
        fn GetSaveFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            lpOperation: *const u16,
            lpFile: *const u16,
            lpParameters: *const u16,
            lpDirectory: *const u16,
            nShowCmd: i32,
        ) -> isize;
    }

    pub fn open_url_native(url: &str) -> Result<(), String> {
        let op = to_wide_null("open");
        let file = to_wide_null(url);
        let res = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1, // SW_SHOWNORMAL
            )
        };
        if res <= 32 {
            return Err(format!("Không mở được URL trên trình duyệt (code {res})"));
        }
        Ok(())
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn sql_filter() -> Vec<u16> {
        "SQL Files (*.sql)\0*.sql\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect()
    }

    fn extract_path(buf: &[u16]) -> Option<PathBuf> {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if len == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&buf[..len])))
    }

    pub fn pick_open_sql(title: &str) -> Option<PathBuf> {
        let filter = sql_filter();
        let title_w = to_wide_null(title);
        let def_ext = to_wide_null("sql");
        let mut file_buf = vec![0u16; 32768];

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: unsafe { GetForegroundWindow() },
            hInstance: std::ptr::null_mut(),
            lpstrFilter: filter.as_ptr(),
            lpstrCustomFilter: std::ptr::null_mut(),
            nMaxCustFilter: 0,
            nFilterIndex: 1,
            lpstrFile: file_buf.as_mut_ptr(),
            nMaxFile: file_buf.len() as u32,
            lpstrFileTitle: std::ptr::null_mut(),
            nMaxFileTitle: 0,
            lpstrInitialDir: std::ptr::null(),
            lpstrTitle: title_w.as_ptr(),
            Flags: OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
            nFileOffset: 0,
            nFileExtension: 0,
            lpstrDefExt: def_ext.as_ptr(),
            lCustData: 0,
            lpfnHook: std::ptr::null(),
            lpTemplateName: std::ptr::null(),
            pvReserved: std::ptr::null_mut(),
            dwReserved: 0,
            FlagsEx: 0,
        };

        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok != 0 {
            extract_path(&file_buf)
        } else {
            None
        }
    }

    pub fn pick_save_sql(title: &str, default_name: &str) -> Option<PathBuf> {
        let filter = sql_filter();
        let title_w = to_wide_null(title);
        let def_ext = to_wide_null("sql");
        let mut file_buf = vec![0u16; 32768];
        let name_w: Vec<u16> = default_name.encode_utf16().collect();
        let copy_len = name_w.len().min(file_buf.len() - 1);
        file_buf[..copy_len].copy_from_slice(&name_w[..copy_len]);

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: unsafe { GetForegroundWindow() },
            hInstance: std::ptr::null_mut(),
            lpstrFilter: filter.as_ptr(),
            lpstrCustomFilter: std::ptr::null_mut(),
            nMaxCustFilter: 0,
            nFilterIndex: 1,
            lpstrFile: file_buf.as_mut_ptr(),
            nMaxFile: file_buf.len() as u32,
            lpstrFileTitle: std::ptr::null_mut(),
            nMaxFileTitle: 0,
            lpstrInitialDir: std::ptr::null(),
            lpstrTitle: title_w.as_ptr(),
            Flags: OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
            nFileOffset: 0,
            nFileExtension: 0,
            lpstrDefExt: def_ext.as_ptr(),
            lCustData: 0,
            lpfnHook: std::ptr::null(),
            lpTemplateName: std::ptr::null(),
            pvReserved: std::ptr::null_mut(),
            dwReserved: 0,
            FlagsEx: 0,
        };

        let ok = unsafe { GetSaveFileNameW(&mut ofn) };
        if ok != 0 {
            extract_path(&file_buf)
        } else {
            None
        }
    }
}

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
async fn install_phpmyadmin(state: State<'_, AppState>) -> Result<RuntimeSnapshot, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.install_standalone_phpmyadmin())
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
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
    sort_by: Option<String>,
    sort_dir: Option<String>,
) -> Result<TableRowsPage, String> {
    state
        .engine
        .db_browse_table(
            &database,
            &table,
            page,
            page_size,
            search.as_deref(),
            sort_by.as_deref(),
            sort_dir.as_deref(),
        )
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
async fn db_drop_database(state: State<'_, AppState>, name: String) -> Result<(), String> {
    state.engine.db_drop_database(&name).await.map_err(map_err)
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
async fn db_export_database(
    state: State<'_, AppState>,
    database: String,
    dest_path: Option<String>,
) -> Result<SqlTransferResult, String> {
    let engine = Arc::clone(&state.engine);
    let dest = dest_path.map(PathBuf::from);
    tokio::task::spawn_blocking(move || engine.db_export_database(&database, dest))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn db_export_database_with_dialog(
    state: State<'_, AppState>,
    database: String,
) -> Result<Option<SqlTransferResult>, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || {
        #[cfg(windows)]
        let picked = {
            let default_name = format!("{database}.sql");
            let title = format!("Export database '{database}' ra file SQL");
            win_dialog::pick_save_sql(&title, &default_name)
        };
        #[cfg(not(windows))]
        let picked: Option<PathBuf> = None;

        let Some(path) = picked else {
            return Ok(None);
        };
        let res = engine.db_export_database(&database, Some(path))?;
        Ok(Some(res))
    })
    .await
    .map_err(|e| format!("Task join error: {e}"))?
    .map_err(map_err)
}

#[tauri::command]
async fn db_import_sql_file(
    state: State<'_, AppState>,
    database: String,
    sql_path: String,
) -> Result<SqlTransferResult, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || engine.db_import_sql_file(&database, PathBuf::from(sql_path)))
        .await
        .map_err(|e| format!("Task join error: {e}"))?
        .map_err(map_err)
}

#[tauri::command]
async fn db_import_sql_with_dialog(
    state: State<'_, AppState>,
    database: String,
) -> Result<Option<SqlTransferResult>, String> {
    let engine = Arc::clone(&state.engine);
    tokio::task::spawn_blocking(move || {
        #[cfg(windows)]
        let picked = {
            let title = format!("Chọn file .sql để import vào '{database}'");
            win_dialog::pick_open_sql(&title)
        };
        #[cfg(not(windows))]
        let picked: Option<PathBuf> = None;

        let Some(path) = picked else {
            return Ok(None);
        };
        let res = engine.db_import_sql_file(&database, path)?;
        Ok(Some(res))
    })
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
    let mut cmd = Command::new("explorer");
    if Path::new(&path).is_file() {
        cmd.arg(format!("/select,{path}"));
    } else {
        cmd.arg(path);
    }
    cmd.spawn()
        .map_err(|e| format!("Không mở được Explorer: {e}"))?;
    Ok(())
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        win_dialog::open_url_native(&url)
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-open")
            .arg(&url)
            .spawn()
            .map_err(|e| format!("Không mở được trình duyệt: {e}"))?;
        Ok(())
    }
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
            let pma_engine = Arc::clone(&engine);
            tauri::async_runtime::spawn(async move {
                if !pma_engine.snapshot().phpmyadmin_standalone {
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = pma_engine.install_standalone_phpmyadmin();
                    })
                    .await;
                }
            });

            let handle = app.handle().clone();
            let stream_engine = Arc::clone(&engine);
            let autostart_engine = Arc::clone(&engine);

            tauri::async_runtime::spawn(async move {
                stream_engine.spawn_telemetry_loop();
                let mut rx = stream_engine.subscribe();

                // Auto-start Bird Stack (HTTP Proxy + MariaDB + PHP workers) immediately on launch
                tauri::async_runtime::spawn(async move {
                    let _ = autostart_engine.start_all().await;
                });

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

            if let Some(win_cfg) = app.config().app.windows.first() {
                let dl_handle = app.handle().clone();
                let window = tauri::WebviewWindowBuilder::from_config(app.handle(), win_cfg)?
                    .on_download(move |_webview, event| {
                        match event {
                            tauri::webview::DownloadEvent::Requested { url, destination } => {
                                let file_name = destination
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("export.sql")
                                    .to_string();
                                let _ = dl_handle.emit(
                                    "bird:download",
                                    serde_json::json!({
                                        "stage": "started",
                                        "filename": file_name,
                                        "path": destination.to_string_lossy().to_string(),
                                        "url": url.to_string(),
                                    }),
                                );
                            }
                            tauri::webview::DownloadEvent::Finished { url, path, success } => {
                                let path_str = path
                                    .as_ref()
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                let file_name = path
                                    .as_ref()
                                    .and_then(|p| p.file_name())
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("export.sql")
                                    .to_string();
                                let bytes = path
                                    .as_ref()
                                    .and_then(|p| std::fs::metadata(p).ok())
                                    .map(|m| m.len())
                                    .unwrap_or(0);
                                let _ = dl_handle.emit(
                                    "bird:download",
                                    serde_json::json!({
                                        "stage": "finished",
                                        "filename": file_name,
                                        "path": path_str,
                                        "url": url.to_string(),
                                        "success": success,
                                        "bytes": bytes,
                                    }),
                                );
                            }
                            _ => {}
                        }
                        true
                    })
                    .build()?;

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
            install_phpmyadmin,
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
            db_drop_database,
            db_backup_database,
            db_export_database,
            db_export_database_with_dialog,
            db_import_sql_file,
            db_import_sql_with_dialog,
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
