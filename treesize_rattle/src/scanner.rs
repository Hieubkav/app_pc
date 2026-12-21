use crate::models::{ArenaNode, FileCategory, ScanIndex, ScanProgress};
use parking_lot::Mutex;
use rayon::prelude::*;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use windows_sys::Win32::Foundation::{FILETIME, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FindClose, FindFirstFileExW, FindNextFileW, FindExInfoBasic, FindExSearchNameMatch,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH,
    WIN32_FIND_DATAW,
};

struct RawNode {
    name: String,
    is_dir: bool,
    size: u64,
    file_count: u64,
    dir_count: u64,
    modified_unix: i64,
    category: FileCategory,
    children: Vec<RawNode>,
}

pub struct ScanCounters {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub errors: AtomicU64,
    pub current_path: Mutex<String>,
}

impl ScanCounters {
    pub fn new(root: &str) -> Self {
        Self {
            files: AtomicU64::new(0),
            dirs: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            current_path: Mutex::new(root.to_string()),
        }
    }
}

#[inline]
fn filetime_to_unix(ft: FILETIME) -> i64 {
    const WINDOWS_TICK: i64 = 10_000_000;
    const SEC_TO_UNIX_EPOCH: i64 = 11_644_473_600;
    let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    (ticks as i64 / WINDOWS_TICK) - SEC_TO_UNIX_EPOCH
}

#[inline]
fn make_search_pattern(dir_path: &str) -> Vec<u16> {
    let mut s = String::with_capacity(dir_path.len() + 8);
    let already_prefixed = dir_path.starts_with(r"\\?\") || dir_path.starts_with(r"\\.\");
    if !already_prefixed && dir_path.len() >= 220 {
        if let Some(unc) = dir_path.strip_prefix(r"\\") {
            s.push_str(r"\\?\UNC\");
            s.push_str(unc);
        } else {
            s.push_str(r"\\?\");
            s.push_str(dir_path);
        }
    } else {
        s.push_str(dir_path);
    }
    if !s.ends_with('\\') {
        s.push('\\');
    }
    s.push('*');
    OsStr::new(&s).encode_wide().chain(Some(0)).collect()
}

#[inline]
fn extract_ext_lower(name: &str) -> Option<String> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 >= name.len() {
        return None;
    }
    Some(name[dot + 1..].to_ascii_lowercase())
}

#[inline]
fn wide_name_to_string(buf: &[u16; 260]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[inline]
fn is_dot_entry(buf: &[u16; 260]) -> bool {
    (buf[0] == b'.' as u16 && buf[1] == 0)
        || (buf[0] == b'.' as u16 && buf[1] == b'.' as u16 && buf[2] == 0)
}

fn scan_dir_recursive(
    dir_path: &str,
    dir_name: String,
    dir_modified: i64,
    depth: usize,
    counters: &ScanCounters,
    cancel: &AtomicBool,
) -> RawNode {
    if cancel.load(Ordering::Relaxed) {
        return RawNode {
            name: dir_name,
            is_dir: true,
            size: 0,
            file_count: 0,
            dir_count: 0,
            modified_unix: dir_modified,
            category: FileCategory::Other,
            children: Vec::new(),
        };
    }

    let count_now = counters.dirs.fetch_add(1, Ordering::Relaxed);
    if (count_now & 0xFF) == 0 {
        if let Some(mut guard) = counters.current_path.try_lock() {
            guard.clear();
            guard.push_str(dir_path);
        }
    }

    let pattern = make_search_pattern(dir_path);
    let mut find_data: WIN32_FIND_DATAW = unsafe { std::mem::zeroed() };

    // LOGIC: FindExInfoBasic skips 8.3 short-name lookups and LARGE_FETCH minimizes kernel roundtrips.
    let handle = unsafe {
        FindFirstFileExW(
            pattern.as_ptr(),
            FindExInfoBasic,
            &mut find_data as *mut _ as *mut _,
            FindExSearchNameMatch,
            std::ptr::null(),
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };

    if handle == INVALID_HANDLE_VALUE {
        counters.errors.fetch_add(1, Ordering::Relaxed);
        return RawNode {
            name: dir_name,
            is_dir: true,
            size: 0,
            file_count: 0,
            dir_count: 0,
            modified_unix: dir_modified,
            category: FileCategory::Other,
            children: Vec::new(),
        };
    }

    let mut files: Vec<RawNode> = Vec::new();
    let mut subdirs: Vec<(String, String, i64)> = Vec::new();
    let mut local_files: u64 = 0;
    let mut local_bytes: u64 = 0;

    let base_has_slash = dir_path.ends_with('\\');

    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }

        if !is_dot_entry(&find_data.cFileName) {
            let attrs = find_data.dwFileAttributes;
            let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
            let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0;

            if is_dir {
                // LOGIC: Skip junctions/symlinks to prevent double-counting & infinite cycles on Windows.
                if !is_reparse {
                    let name = wide_name_to_string(&find_data.cFileName);
                    let mut child_path = String::with_capacity(dir_path.len() + name.len() + 1);
                    child_path.push_str(dir_path);
                    if !base_has_slash {
                        child_path.push('\\');
                    }
                    child_path.push_str(&name);
                    let modified = filetime_to_unix(find_data.ftLastWriteTime);
                    subdirs.push((child_path, name, modified));
                }
            } else {
                let size = ((find_data.nFileSizeHigh as u64) << 32) | (find_data.nFileSizeLow as u64);
                let name = wide_name_to_string(&find_data.cFileName);
                let category = extract_ext_lower(&name)
                    .map(|e| FileCategory::from_ext(&e))
                    .unwrap_or(FileCategory::Other);
                let modified = filetime_to_unix(find_data.ftLastWriteTime);

                local_files += 1;
                local_bytes += size;

                files.push(RawNode {
                    name,
                    is_dir: false,
                    size,
                    file_count: 1,
                    dir_count: 0,
                    modified_unix: modified,
                    category,
                    children: Vec::new(),
                });
            }
        }

        let has_next = unsafe { FindNextFileW(handle, &mut find_data) };
        if has_next == 0 {
            break;
        }
    }

    unsafe {
        FindClose(handle);
    }

    if local_files > 0 {
        counters.files.fetch_add(local_files, Ordering::Relaxed);
        counters.bytes.fetch_add(local_bytes, Ordering::Relaxed);
    }

    // Parallelize subdirectories at shallow/medium depths to saturate NVMe/SSD queues without task overhead.
    let mut dir_nodes: Vec<RawNode> = if subdirs.len() > 1 && depth < 10 {
        subdirs
            .into_par_iter()
            .map(|(path, name, modified)| {
                scan_dir_recursive(&path, name, modified, depth + 1, counters, cancel)
            })
            .collect()
    } else {
        subdirs
            .into_iter()
            .map(|(path, name, modified)| {
                scan_dir_recursive(&path, name, modified, depth + 1, counters, cancel)
            })
            .collect()
    };

    let mut total_size = local_bytes;
    let mut total_files = local_files;
    let mut total_dirs = dir_nodes.len() as u64;

    for d in &dir_nodes {
        total_size += d.size;
        total_files += d.file_count;
        total_dirs += d.dir_count;
    }

    let mut children = Vec::with_capacity(dir_nodes.len() + files.len());
    children.append(&mut dir_nodes);
    children.append(&mut files);
    children.sort_unstable_by(|a, b| b.size.cmp(&a.size));

    RawNode {
        name: dir_name,
        is_dir: true,
        size: total_size,
        file_count: total_files,
        dir_count: total_dirs,
        modified_unix: dir_modified,
        category: FileCategory::Other,
        children,
    }
}

fn flatten_raw(raw: RawNode, parent: Option<usize>, arena: &mut Vec<ArenaNode>) -> usize {
    let id = arena.len();
    arena.push(ArenaNode {
        id,
        parent,
        name: raw.name,
        is_dir: raw.is_dir,
        size: raw.size,
        file_count: raw.file_count,
        dir_count: raw.dir_count,
        modified_unix: raw.modified_unix,
        category: raw.category,
        children: Vec::with_capacity(raw.children.len()),
        deleted: false,
    });

    let mut child_ids = Vec::with_capacity(raw.children.len());
    for child in raw.children {
        let cid = flatten_raw(child, Some(id), arena);
        child_ids.push(cid);
    }
    arena[id].children = child_ids;
    id
}

pub fn normalize_root_path(path: &str) -> String {
    let trimmed = path.trim().replace('/', "\\");
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        format!("{trimmed}\\")
    } else if trimmed.len() > 3 && trimmed.ends_with('\\') {
        trimmed.trim_end_matches('\\').to_string()
    } else {
        trimmed
    }
}

pub fn scan_directory<F>(
    raw_path: &str,
    cancel: Arc<AtomicBool>,
    on_progress: F,
) -> Result<ScanIndex, String>
where
    F: Fn(ScanProgress) + Send + Sync + 'static,
{
    let root_path = normalize_root_path(raw_path);
    if !Path::new(&root_path).exists() {
        return Err(format!("Đường dẫn không tồn tại: {root_path}"));
    }

    let root_name = Path::new(&root_path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| root_path.clone());

    let counters = Arc::new(ScanCounters::new(&root_path));
    let done = Arc::new(AtomicBool::new(false));
    let start = Instant::now();

    // Background reporter thread so UI gets smooth ~80ms live telemetry with zero lock contention on scanner.
    let reporter_counters = Arc::clone(&counters);
    let reporter_done = Arc::clone(&done);
    let reporter_handle = std::thread::spawn(move || {
        while !reporter_done.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(80));
            if reporter_done.load(Ordering::Relaxed) {
                break;
            }
            let elapsed_ms = start.elapsed().as_millis().max(1) as u64;
            let files = reporter_counters.files.load(Ordering::Relaxed);
            let dirs = reporter_counters.dirs.load(Ordering::Relaxed);
            let bytes = reporter_counters.bytes.load(Ordering::Relaxed);
            let current_path = reporter_counters.current_path.lock().clone();
            let files_per_sec = (files.saturating_mul(1000)) / elapsed_ms;
            on_progress(ScanProgress {
                files_scanned: files,
                dirs_scanned: dirs,
                bytes_scanned: bytes,
                elapsed_ms,
                files_per_sec,
                current_path,
            });
        }
    });

    let root_raw = scan_dir_recursive(&root_path, root_name, 0, 0, &counters, &cancel);

    done.store(true, Ordering::Relaxed);
    let _ = reporter_handle.join();

    let total_nodes = (root_raw.file_count + root_raw.dir_count + 1) as usize;
    let mut arena = Vec::with_capacity(total_nodes.min(2_000_000));
    flatten_raw(root_raw, None, &mut arena);

    let elapsed_ms = start.elapsed().as_millis().max(1) as u64;
    let skipped_errors = counters.errors.load(Ordering::Relaxed);
    let cancelled = cancel.load(Ordering::Relaxed);

    Ok(ScanIndex {
        root_path,
        nodes: arena,
        elapsed_ms,
        skipped_errors,
        cancelled,
    })
}
