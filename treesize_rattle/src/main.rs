#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod analyzer;
mod drives;
mod models;
mod scanner;

use models::{
    DeleteResult, DriveInfo, DuplicateReport, NodeChildrenResponse, NodeItemDto, ScanIndex,
    ScanSummary, TreemapItemDto,
};
use parking_lot::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

struct AppState {
    index: RwLock<Option<ScanIndex>>,
    cancel_flag: RwLock<Arc<AtomicBool>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            index: RwLock::new(None),
            cancel_flag: RwLock::new(Arc::new(AtomicBool::new(false))),
        }
    }
}

#[tauri::command]
fn get_drives() -> Vec<DriveInfo> {
    drives::list_drives()
}

#[tauri::command]
async fn pick_folder_dialog() -> Option<String> {
    tauri::async_runtime::spawn_blocking(actions::pick_folder)
        .await
        .ok()
        .flatten()
}

#[tauri::command]
fn cancel_scan(state: State<'_, AppState>) {
    state.cancel_flag.read().store(true, Ordering::Relaxed);
}

#[tauri::command]
async fn start_scan(
    path: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ScanSummary, String> {
    // Cancel any previous running scan
    state.cancel_flag.read().store(true, Ordering::Relaxed);
    let cancel = Arc::new(AtomicBool::new(false));
    *state.cancel_flag.write() = Arc::clone(&cancel);

    let app_clone = app.clone();
    let index = tauri::async_runtime::spawn_blocking(move || {
        scanner::scan_directory(&path, cancel, move |progress| {
            let _ = app_clone.emit("scan-progress", &progress);
        })
    })
    .await
    .map_err(|e| format!("Lỗi tác vụ quét: {e}"))??;

    let summary = analyzer::build_summary(&index);
    *state.index.write() = Some(index);
    Ok(summary)
}

#[tauri::command]
fn get_summary(state: State<'_, AppState>) -> Result<ScanSummary, String> {
    let guard = state.index.read();
    let index = guard.as_ref().ok_or("Chưa có dữ liệu quét")?;
    Ok(analyzer::build_summary(index))
}

#[tauri::command]
fn get_node_children(
    node_id: usize,
    sort_by: Option<String>,
    sort_desc: Option<bool>,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<NodeChildrenResponse, String> {
    let guard = state.index.read();
    let index = guard.as_ref().ok_or("Chưa có dữ liệu quét")?;
    if node_id >= index.nodes.len() {
        return Err("Node không tồn tại".to_string());
    }

    let node = &index.nodes[node_id];
    let parent_size = node.size;
    let desc = sort_desc.unwrap_or(true);
    let sort_key = sort_by.unwrap_or_else(|| "size".to_string());
    let max_items = limit.unwrap_or(500);

    let mut active_ids: Vec<usize> = node
        .children
        .iter()
        .copied()
        .filter(|&cid| !index.nodes[cid].deleted)
        .collect();

    active_ids.sort_unstable_by(|&a, &b| {
        let na = &index.nodes[a];
        let nb = &index.nodes[b];
        let ord = match sort_key.as_str() {
            "name" => na.name.to_ascii_lowercase().cmp(&nb.name.to_ascii_lowercase()),
            "files" => na.file_count.cmp(&nb.file_count),
            "modified" => na.modified_unix.cmp(&nb.modified_unix),
            _ => na.size.cmp(&nb.size),
        };
        if desc { ord.reverse() } else { ord }
    });

    let total_children = active_ids.len();
    let truncated = total_children > max_items;
    active_ids.truncate(max_items);

    let children: Vec<NodeItemDto> = active_ids
        .into_iter()
        .map(|cid| {
            let mut dto = index.to_dto(cid, parent_size);
            if dto.is_dir {
                dto.advice = analyzer::evaluate_folder_advice(index, cid);
            }
            dto
        })
        .collect();

    let node_parent_size = node
        .parent
        .map(|pid| index.nodes[pid].size)
        .unwrap_or(node.size);
    let mut node_dto = index.to_dto(node_id, node_parent_size);
    if node_dto.is_dir {
        node_dto.advice = analyzer::evaluate_folder_advice(index, node_id);
    }

    Ok(NodeChildrenResponse {
        node: node_dto,
        breadcrumbs: index.breadcrumbs(node_id),
        children,
        total_children,
        truncated,
    })
}

#[tauri::command]
fn get_treemap_data(
    node_id: usize,
    max_depth: Option<usize>,
    state: State<'_, AppState>,
) -> Result<TreemapItemDto, String> {
    let guard = state.index.read();
    let index = guard.as_ref().ok_or("Chưa có dữ liệu quét")?;
    if node_id >= index.nodes.len() {
        return Err("Node không tồn tại".to_string());
    }
    Ok(analyzer::build_treemap(
        index,
        node_id,
        max_depth.unwrap_or(2),
        45,
    ))
}

#[tauri::command]
fn search_nodes(
    query: String,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<NodeItemDto>, String> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let guard = state.index.read();
    let index = guard.as_ref().ok_or("Chưa có dữ liệu quét")?;
    let root_size = index.nodes.first().map(|r| r.size).unwrap_or(0);
    let max_items = limit.unwrap_or(120);

    let mut matches: Vec<(u64, usize)> = index
        .nodes
        .iter()
        .filter(|n| !n.deleted && n.id != 0 && n.name.to_ascii_lowercase().contains(&q))
        .map(|n| (n.size, n.id))
        .collect();

    if matches.len() > max_items {
        matches.select_nth_unstable_by(max_items, |a, b| b.0.cmp(&a.0));
        matches.truncate(max_items);
    }
    matches.sort_unstable_by(|a, b| b.0.cmp(&a.0));

    Ok(matches
        .into_iter()
        .map(|(_, id)| index.to_dto(id, root_size))
        .collect())
}

#[tauri::command]
async fn find_duplicates(
    min_size_mb: Option<u64>,
    state: State<'_, AppState>,
) -> Result<DuplicateReport, String> {
    let min_bytes = min_size_mb.unwrap_or(1) * 1024 * 1024;
    let index_snapshot = {
        let guard = state.index.read();
        guard.clone().ok_or("Chưa có dữ liệu quét")?
    };

    tauri::async_runtime::spawn_blocking(move || {
        analyzer::find_duplicates(&index_snapshot, min_bytes)
    })
    .await
    .map_err(|e| format!("Lỗi tìm trùng lặp: {e}"))
}

#[tauri::command]
async fn delete_to_trash(
    node_ids: Vec<usize>,
    state: State<'_, AppState>,
) -> Result<DeleteResult, String> {
    let targets: Vec<(usize, String)> = {
        let guard = state.index.read();
        let index = guard.as_ref().ok_or("Chưa có dữ liệu quét")?;
        node_ids
            .into_iter()
            .filter(|&id| id != 0 && id < index.nodes.len() && !index.nodes[id].deleted)
            .map(|id| (id, index.build_path(id)))
            .collect()
    };

    let (ok_ids, failed) = tauri::async_runtime::spawn_blocking(move || {
        let mut ok_ids = Vec::new();
        let mut failed = Vec::new();
        for (id, path) in targets {
            match trash::delete(&path) {
                Ok(()) => ok_ids.push(id),
                Err(e) => failed.push(format!("{path}: {e}")),
            }
        }
        (ok_ids, failed)
    })
    .await
    .map_err(|e| format!("Lỗi xóa vào thùng rác: {e}"))?;

    let mut freed_bytes = 0u64;
    {
        let mut guard = state.index.write();
        if let Some(index) = guard.as_mut() {
            for &id in &ok_ids {
                freed_bytes += index.mark_deleted(id);
            }
        }
    }

    Ok(DeleteResult {
        deleted_ids: ok_ids,
        freed_bytes,
        failed,
    })
}

#[tauri::command]
fn open_in_explorer(path: String) -> Result<(), String> {
    actions::open_in_explorer(&path)
}

#[tauri::command]
async fn export_csv_report(
    node_id: usize,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let index_snapshot = {
        let guard = state.index.read();
        guard.clone().ok_or("Chưa có dữ liệu quét")?
    };
    tauri::async_runtime::spawn_blocking(move || actions::export_csv(&index_snapshot, node_id))
        .await
        .map_err(|e| format!("Lỗi xuất báo cáo: {e}"))?
}

fn main() {
    // Allow CLI benchmark mode: `treesize-rattle.exe --bench <path>`
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--bench" {
        let target = &args[2];
        let cancel = Arc::new(AtomicBool::new(false));
        match scanner::scan_directory(target, cancel, |_| {}) {
            Ok(index) => {
                let s = analyzer::build_summary(&index);
                println!("=== DiskPulse Rust Benchmark ===");
                println!("Path      : {}", s.root_path);
                println!("Elapsed   : {} ms ({:.3} s)", s.elapsed_ms, s.elapsed_ms as f64 / 1000.0);
                println!("Files     : {}", s.total_files);
                println!("Dirs      : {}", s.total_dirs);
                println!("Size      : {:.2} GB ({} bytes)", s.total_size as f64 / 1_073_741_824.0, s.total_size);
                println!("Speed     : {} files/sec", s.files_per_sec);
                println!("Errors    : {}", s.skipped_errors);
                println!("Dev Junk  : {} folders ({:.2} MB)", s.dev_junk.len(), s.dev_junk_total_bytes as f64 / 1_048_576.0);
            }
            Err(e) => {
                eprintln!("Benchmark error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    tauri::Builder::default()
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            get_drives,
            pick_folder_dialog,
            start_scan,
            cancel_scan,
            get_summary,
            get_node_children,
            get_treemap_data,
            search_nodes,
            find_duplicates,
            delete_to_trash,
            open_in_explorer,
            export_csv_report,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DiskPulse");
}
