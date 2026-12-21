use serde::Serialize;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Serialize)]
pub struct DirEntryItem {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

#[derive(Serialize)]
pub struct FileSearchItem {
    pub name: String,
    pub rel_path: String,
    pub full_path: String,
}

#[derive(Serialize)]
pub struct TextSearchHit {
    pub rel_path: String,
    pub full_path: String,
    pub line: usize,
    pub preview: String,
}

fn is_ignored_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | "node_modules"
            | "target"
            | ".next"
            | "dist"
            | "build"
            | "vendor"
            | ".turbo"
            | ".cache"
            | "__pycache__"
            | ".venv"
    )
}

#[tauri::command]
pub fn list_dir(path: String) -> Result<Vec<DirEntryItem>, String> {
    let entries = fs::read_dir(&path).map_err(|e| format!("Cannot read directory: {e}"))?;
    let mut items: Vec<DirEntryItem> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == ".git" {
            continue;
        }
        let full = entry.path();
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
        items.push(DirEntryItem {
            name,
            path: full.to_string_lossy().to_string(),
            is_dir,
        });
    }
    items.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(items)
}

#[tauri::command]
pub fn read_file(path: String) -> Result<String, String> {
    let meta = fs::metadata(&path).map_err(|e| format!("Cannot stat file: {e}"))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "File quá lớn ({:.1} MB > 10 MB giới hạn)",
            meta.len() as f64 / (1024.0 * 1024.0)
        ));
    }
    let bytes = fs::read(&path).map_err(|e| format!("Cannot read file: {e}"))?;
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return Err("File nhị phân (binary) không thể chỉnh sửa dạng văn bản.".to_string());
    }
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

#[tauri::command]
pub fn write_file(path: String, content: String) -> Result<(), String> {
    fs::write(&path, content.as_bytes()).map_err(|e| format!("Cannot write file: {e}"))
}

#[tauri::command]
pub fn create_entry(parent: String, name: String, is_dir: bool) -> Result<String, String> {
    let target = Path::new(&parent).join(&name);
    if target.exists() {
        return Err("Tệp hoặc thư mục đã tồn tại.".to_string());
    }
    if is_dir {
        fs::create_dir_all(&target).map_err(|e| format!("Cannot create folder: {e}"))?;
    } else {
        if let Some(p) = target.parent() {
            fs::create_dir_all(p).map_err(|e| format!("Cannot create parent dir: {e}"))?;
        }
        fs::write(&target, b"").map_err(|e| format!("Cannot create file: {e}"))?;
    }
    Ok(target.to_string_lossy().to_string())
}

#[tauri::command]
pub fn rename_entry(old_path: String, new_name: String) -> Result<String, String> {
    let old = Path::new(&old_path);
    let parent = old.parent().ok_or("Invalid path")?;
    let target = parent.join(&new_name);
    if target.exists() {
        return Err("Tên mới đã tồn tại.".to_string());
    }
    fs::rename(old, &target).map_err(|e| format!("Cannot rename: {e}"))?;
    Ok(target.to_string_lossy().to_string())
}

#[tauri::command]
pub fn delete_entry(path: String) -> Result<(), String> {
    let target = Path::new(&path);
    if target.is_dir() {
        fs::remove_dir_all(target).map_err(|e| format!("Cannot delete folder: {e}"))
    } else {
        fs::remove_file(target).map_err(|e| format!("Cannot delete file: {e}"))
    }
}

#[tauri::command]
pub fn search_files(root: String, query: String) -> Result<Vec<FileSearchItem>, String> {
    let q = query.trim().to_lowercase();
    let root_path = Path::new(&root);
    let mut results = Vec::new();

    for entry in WalkDir::new(root_path)
        .max_depth(10)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            !(e.file_type().is_dir() && is_ignored_dir(&name))
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let full = entry.path();
        let rel = full
            .strip_prefix(root_path)
            .unwrap_or(full)
            .to_string_lossy()
            .replace('\\', "/");
        if q.is_empty() || rel.to_lowercase().contains(&q) {
            results.push(FileSearchItem {
                name: entry.file_name().to_string_lossy().to_string(),
                rel_path: rel,
                full_path: full.to_string_lossy().to_string(),
            });
            if results.len() >= 120 {
                break;
            }
        }
    }
    Ok(results)
}

#[tauri::command]
pub fn search_text(root: String, query: String) -> Result<Vec<TextSearchHit>, String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let root_path = Path::new(&root);
    let mut hits = Vec::new();

    for entry in WalkDir::new(root_path)
        .max_depth(10)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            !(e.file_type().is_dir() && is_ignored_dir(&name))
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) if m.len() <= 1_000_000 => m,
            _ => continue,
        };
        let _ = meta;
        let bytes = match fs::read(entry.path()) {
            Ok(b) => b,
            Err(_) => continue,
        };
        if bytes.iter().take(1024).any(|&b| b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        let rel = entry
            .path()
            .strip_prefix(root_path)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        let full_str = entry.path().to_string_lossy().to_string();

        for (idx, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(&q) {
                let preview: String = line.trim().chars().take(160).collect();
                hits.push(TextSearchHit {
                    rel_path: rel.clone(),
                    full_path: full_str.clone(),
                    line: idx + 1,
                    preview,
                });
                if hits.len() >= 200 {
                    return Ok(hits);
                }
            }
        }
    }
    Ok(hits)
}
