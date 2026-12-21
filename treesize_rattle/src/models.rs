use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileCategory {
    Code,
    Video,
    Image,
    Document,
    Archive,
    App,
    Other,
}

impl FileCategory {
    pub fn from_ext(ext: &str) -> Self {
        match ext {
            "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "go" | "php"
            | "c" | "cpp" | "cc" | "h" | "hpp" | "java" | "kt" | "cs" | "swift" | "rb"
            | "html" | "htm" | "css" | "scss" | "less" | "json" | "toml" | "yaml" | "yml"
            | "xml" | "sql" | "sh" | "bash" | "ps1" | "bat" | "cmd" | "md" | "mdx"
            | "lock" | "map" | "wasm" | "vue" | "svelte" | "graphql" | "proto" | "rlib" => {
                Self::Code
            }
            "mp4" | "mkv" | "avi" | "mov" | "webm" | "flv" | "wmv" | "m4v" | "mpg"
            | "mpeg" | "3gp" | "ts_vid" | "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a"
            | "wma" | "opus" => Self::Video,
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "ico" | "tif"
            | "tiff" | "psd" | "ai" | "eps" | "fig" | "heic" | "heif" | "avif" | "raw"
            | "cr2" | "nef" | "dng" => Self::Image,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "csv"
            | "rtf" | "odt" | "ods" | "odp" | "epub" | "mobi" | "log" | "ini" | "cfg" => {
                Self::Document
            }
            "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "iso"
            | "img" | "vhdx" | "vhd" | "vmdk" | "cab" | "dmg" | "deb" | "rpm" | "nupkg"
            | "whl" | "jar" | "pack" => Self::Archive,
            "exe" | "dll" | "msi" | "msix" | "sys" | "so" | "dylib" | "pdb" | "lib"
            | "obj" | "o" | "a" | "bin" | "dat" | "pak" | "asar" | "node" | "apk"
            | "appx" | "ocx" | "drv" | "mui" | "etl" | "evtx" | "db" | "sqlite"
            | "sqlite3" => Self::App,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Code => "Code & Dev",
            Self::Video => "Video & Âm thanh",
            Self::Image => "Hình ảnh",
            Self::Document => "Tài liệu",
            Self::Archive => "File nén & Image",
            Self::App => "Ứng dụng & Hệ thống",
            Self::Other => "Khác",
        }
    }

    pub fn color(self) -> &'static str {
        match self {
            Self::Code => "#1A73E8",
            Self::Video => "#EA4335",
            Self::Image => "#FBBC04",
            Self::Document => "#34A853",
            Self::Archive => "#9334E6",
            Self::App => "#00ACC1",
            Self::Other => "#9AA0A6",
        }
    }

    pub const ALL: [FileCategory; 7] = [
        Self::Code,
        Self::Video,
        Self::Image,
        Self::Document,
        Self::Archive,
        Self::App,
        Self::Other,
    ];
}

#[derive(Debug, Clone)]
pub struct ArenaNode {
    pub id: usize,
    pub parent: Option<usize>,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub modified_unix: i64,
    pub category: FileCategory,
    pub children: Vec<usize>,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveInfo {
    pub letter: String,
    pub path: String,
    pub label: String,
    pub fs_type: String,
    pub drive_type: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub used_percent: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub files_scanned: u64,
    pub dirs_scanned: u64,
    pub bytes_scanned: u64,
    pub elapsed_ms: u64,
    pub files_per_sec: u64,
    pub current_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStat {
    pub id: FileCategory,
    pub label: String,
    pub color: String,
    pub bytes: u64,
    pub file_count: u64,
    pub percent: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionStat {
    pub ext: String,
    pub category: FileCategory,
    pub color: String,
    pub bytes: u64,
    pub file_count: u64,
    pub percent: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupLevel {
    Safe,
    Review,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderAdvice {
    pub level: CleanupLevel,
    pub category: String,
    pub badge: String,
    pub reason: String,
    pub restore_hint: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupSuggestion {
    pub id: usize,
    pub name: String,
    pub parent_name: String,
    pub path: String,
    pub size: u64,
    pub file_count: u64,
    pub modified_unix: i64,
    pub advice: FolderAdvice,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeItemDto {
    pub id: usize,
    pub parent_id: Option<usize>,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub modified_unix: i64,
    pub category: FileCategory,
    pub color: String,
    pub percent_of_parent: f64,
    pub percent_of_root: f64,
    pub has_children: bool,
    pub advice: Option<FolderAdvice>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreemapItemDto {
    pub id: usize,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub file_count: u64,
    pub category: FileCategory,
    pub color: String,
    pub children: Vec<TreemapItemDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevJunkItem {
    pub id: usize,
    pub kind: String,
    pub project_name: String,
    pub path: String,
    pub size: u64,
    pub file_count: u64,
    pub modified_unix: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BreadcrumbItem {
    pub id: usize,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub root_id: usize,
    pub root_path: String,
    pub root_name: String,
    pub total_size: u64,
    pub total_files: u64,
    pub total_dirs: u64,
    pub skipped_errors: u64,
    pub elapsed_ms: u64,
    pub files_per_sec: u64,
    pub cancelled: bool,
    pub categories: Vec<CategoryStat>,
    pub top_extensions: Vec<ExtensionStat>,
    pub largest_files: Vec<NodeItemDto>,
    pub dev_junk: Vec<DevJunkItem>,
    pub dev_junk_total_bytes: u64,
    pub cleanup_suggestions: Vec<CleanupSuggestion>,
    pub safe_reclaimable_bytes: u64,
    pub safe_suggestion_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeChildrenResponse {
    pub node: NodeItemDto,
    pub breadcrumbs: Vec<BreadcrumbItem>,
    pub children: Vec<NodeItemDto>,
    pub total_children: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateFileItem {
    pub id: usize,
    pub name: String,
    pub path: String,
    pub modified_unix: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub hash: String,
    pub file_size: u64,
    pub wasted_bytes: u64,
    pub files: Vec<DuplicateFileItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateReport {
    pub groups: Vec<DuplicateGroup>,
    pub total_groups: usize,
    pub total_duplicate_files: usize,
    pub total_wasted_bytes: u64,
    pub elapsed_ms: u64,
    pub files_hashed: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteResult {
    pub deleted_ids: Vec<usize>,
    pub freed_bytes: u64,
    pub failed: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ScanIndex {
    pub root_path: String,
    pub nodes: Vec<ArenaNode>,
    pub elapsed_ms: u64,
    pub skipped_errors: u64,
    pub cancelled: bool,
}

impl ScanIndex {
    pub fn build_path(&self, node_id: usize) -> String {
        if node_id == 0 {
            return self.root_path.clone();
        }
        let mut segments = Vec::new();
        let mut cur = Some(node_id);
        while let Some(id) = cur {
            if id == 0 {
                break;
            }
            let n = &self.nodes[id];
            segments.push(n.name.as_str());
            cur = n.parent;
        }
        segments.reverse();
        let mut full = self.root_path.clone();
        for seg in segments {
            if !full.ends_with('\\') && !full.ends_with('/') {
                full.push('\\');
            }
            full.push_str(seg);
        }
        full
    }

    pub fn breadcrumbs(&self, node_id: usize) -> Vec<BreadcrumbItem> {
        let mut list = Vec::new();
        let mut cur = Some(node_id);
        while let Some(id) = cur {
            let n = &self.nodes[id];
            list.push(BreadcrumbItem {
                id,
                name: n.name.clone(),
            });
            cur = n.parent;
        }
        list.reverse();
        list
    }

    pub fn to_dto(&self, node_id: usize, parent_size: u64) -> NodeItemDto {
        let n = &self.nodes[node_id];
        let root_size = self.nodes.first().map(|r| r.size).unwrap_or(0);
        let percent_of_parent = if parent_size > 0 {
            (n.size as f64 / parent_size as f64) * 100.0
        } else {
            0.0
        };
        let percent_of_root = if root_size > 0 {
            (n.size as f64 / root_size as f64) * 100.0
        } else {
            0.0
        };
        NodeItemDto {
            id: n.id,
            parent_id: n.parent,
            name: n.name.clone(),
            path: self.build_path(node_id),
            is_dir: n.is_dir,
            size: n.size,
            file_count: n.file_count,
            dir_count: n.dir_count,
            modified_unix: n.modified_unix,
            category: n.category,
            color: if n.is_dir {
                "#1A73E8".to_string()
            } else {
                n.category.color().to_string()
            },
            percent_of_parent,
            percent_of_root,
            has_children: n.is_dir && n.children.iter().any(|&c| !self.nodes[c].deleted),
            advice: None,
        }
    }

    pub fn mark_deleted(&mut self, node_id: usize) -> u64 {
        if node_id == 0 || node_id >= self.nodes.len() || self.nodes[node_id].deleted {
            return 0;
        }
        let freed_size = self.nodes[node_id].size;
        let freed_files = if self.nodes[node_id].is_dir {
            self.nodes[node_id].file_count
        } else {
            1
        };
        let freed_dirs = if self.nodes[node_id].is_dir {
            self.nodes[node_id].dir_count + 1
        } else {
            0
        };

        // Mark subtree deleted iteratively
        let mut stack = vec![node_id];
        while let Some(id) = stack.pop() {
            if self.nodes[id].deleted {
                continue;
            }
            self.nodes[id].deleted = true;
            let children = self.nodes[id].children.clone();
            stack.extend(children);
        }

        // Propagate size & counts up to root
        let mut cur = self.nodes[node_id].parent;
        while let Some(pid) = cur {
            let p = &mut self.nodes[pid];
            p.size = p.size.saturating_sub(freed_size);
            p.file_count = p.file_count.saturating_sub(freed_files);
            p.dir_count = p.dir_count.saturating_sub(freed_dirs);
            cur = p.parent;
        }
        freed_size
    }
}
