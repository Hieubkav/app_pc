use crate::models::{
    CategoryStat, CleanupLevel, CleanupSuggestion, DevJunkItem, DuplicateFileItem, DuplicateGroup,
    DuplicateReport, ExtensionStat, FileCategory, FolderAdvice, NodeItemDto, ScanIndex,
    ScanSummary, TreemapItemDto,
};
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(pos) if pos > 0 && pos + 1 < name.len() => {
            format!(".{}", name[pos + 1..].to_ascii_lowercase())
        }
        _ => "(không đuôi)".to_string(),
    }
}

fn classify_dev_junk(index: &ScanIndex, node_id: usize) -> Option<&'static str> {
    let n = &index.nodes[node_id];
    if !n.is_dir || n.deleted || n.size < 256 * 1024 {
        return None;
    }
    let lower = n.name.to_ascii_lowercase();
    match lower.as_str() {
        "node_modules" => Some("Node.js (node_modules)"),
        ".next" => Some("Next.js (.next)"),
        ".nuxt" => Some("Nuxt (.nuxt)"),
        ".turbo" => Some("Turborepo (.turbo)"),
        ".parcel-cache" => Some("Parcel Cache"),
        ".svelte-kit" => Some("SvelteKit (.svelte-kit)"),
        ".angular" => Some("Angular Cache"),
        "__pycache__" => Some("Python (__pycache__)"),
        ".pytest_cache" => Some("Pytest Cache"),
        ".mypy_cache" => Some("Mypy Cache"),
        ".venv" | "venv" => Some("Python VirtualEnv"),
        ".gradle" => Some("Gradle Cache"),
        "target" => {
            // LOGIC: Only flag `target` as Rust/Maven build output when sibling Cargo.toml or pom.xml exists.
            let parent_id = n.parent?;
            let has_manifest = index.nodes[parent_id].children.iter().any(|&cid| {
                let cn = &index.nodes[cid];
                !cn.is_dir
                    && !cn.deleted
                    && (cn.name.eq_ignore_ascii_case("Cargo.toml")
                        || cn.name.eq_ignore_ascii_case("pom.xml"))
            });
            if has_manifest {
                Some("Rust / Maven (target)")
            } else {
                None
            }
        }
        "dist" | "build" => {
            let parent_id = n.parent?;
            let has_pkg = index.nodes[parent_id].children.iter().any(|&cid| {
                let cn = &index.nodes[cid];
                !cn.is_dir
                    && !cn.deleted
                    && (cn.name.eq_ignore_ascii_case("package.json")
                        || cn.name.eq_ignore_ascii_case("vite.config.ts")
                        || cn.name.eq_ignore_ascii_case("tsconfig.json"))
            });
            if has_pkg {
                Some("Frontend Build (dist/build)")
            } else {
                None
            }
        }
        _ => None,
    }
}

fn is_protected_folder(index: &ScanIndex, node_id: usize) -> bool {
    let n = &index.nodes[node_id];
    let lower = n.name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "windows"
            | "system32"
            | "syswow64"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "users"
            | "documents"
            | "desktop"
            | "pictures"
            | "videos"
            | "music"
            | "onedrive"
            | ".git"
            | ".ssh"
            | ".gnupg"
            | "$recycle.bin"
            | "system volume information"
            | "recovery"
            | "boot"
    ) {
        return true;
    }

    // LOGIC: Never recommend deleting anything directly inside C:\Windows or .git metadata.
    let mut cur = n.parent;
    while let Some(pid) = cur {
        let pname = index.nodes[pid].name.to_ascii_lowercase();
        if matches!(pname.as_str(), "windows" | "system32" | ".git" | ".ssh") {
            return true;
        }
        cur = index.nodes[pid].parent;
    }
    false
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn evaluate_folder_advice(index: &ScanIndex, node_id: usize) -> Option<FolderAdvice> {
    if node_id == 0 || node_id >= index.nodes.len() {
        return None;
    }
    let n = &index.nodes[node_id];
    if !n.is_dir || n.deleted || is_protected_folder(index, node_id) {
        return None;
    }

    let lower = n.name.to_ascii_lowercase();

    // 1. Safe Dev build & dependency artifacts
    if let Some(dev_kind) = classify_dev_junk(index, node_id) {
        let (reason, restore_hint) = match lower.as_str() {
            "node_modules" => (
                "Thư viện cài đặt Node.js, chiếm rất nhiều dung lượng và số file.",
                "Tái tạo bất kỳ lúc nào bằng `npm install` / `bun install`.",
            ),
            ".next" | ".nuxt" | ".svelte-kit" | ".angular" | ".turbo" | ".parcel-cache" => (
                "Thư mục build & cache trung gian của framework web.",
                "Tự động tạo lại ngay lần chạy `dev` hoặc `build` tiếp theo.",
            ),
            "target" => (
                "Thư mục biên dịch Rust / Maven (artifact nhị phân trung gian).",
                "Tái tạo bằng `cargo build` hoặc `mvn package`.",
            ),
            "__pycache__" | ".pytest_cache" | ".mypy_cache" => (
                "Bytecode & cache kiểm thử Python tự sinh.",
                "Python sẽ tự động tạo lại khi chạy script.",
            ),
            ".venv" | "venv" => (
                "Môi trường ảo Python chứa các gói pip đã cài.",
                "Tạo lại bằng `python -m venv .venv && pip install -r requirements.txt`.",
            ),
            ".gradle" => (
                "Cache tải gói & build của Gradle.",
                "Gradle tự động tải lại khi build dự án.",
            ),
            _ => (
                "Thư mục đầu ra build frontend (`dist`/`build`) có thể tạo lại từ mã nguồn.",
                "Chạy lại lệnh build dự án để sinh lại.",
            ),
        };
        return Some(FolderAdvice {
            level: CleanupLevel::Safe,
            category: "dev".to_string(),
            badge: "An toàn xóa".to_string(),
            reason: format!("{dev_kind}: {reason}"),
            restore_hint: restore_hint.to_string(),
        });
    }

    // 2. Safe App / Browser / System Caches & Temp folders
    if n.size >= 5 * 1024 * 1024
        && matches!(
            lower.as_str(),
            "temp"
                | "tmp"
                | "cache"
                | "caches"
                | "code cache"
                | "gpucache"
                | "dawncache"
                | "shadercache"
                | "crashdumps"
                | "crashpad"
                | "npm-cache"
                | "_cacache"
                | "service worker"
                | "logs"
                | "log"
        )
    {
        return Some(FolderAdvice {
            level: CleanupLevel::Safe,
            category: "cache".to_string(),
            badge: "An toàn xóa".to_string(),
            reason: "Thư mục bộ nhớ đệm (Cache) hoặc tệp tạm / log do ứng dụng tự sinh.".to_string(),
            restore_hint: "Ứng dụng sẽ tự tạo lại cache mới khi mở lại.".to_string(),
        });
    }

    // 3. Empty folders (0 bytes, 0 files)
    if n.size == 0 && n.file_count == 0 {
        return Some(FolderAdvice {
            level: CleanupLevel::Safe,
            category: "empty".to_string(),
            badge: "Thư mục rỗng".to_string(),
            reason: "Thư mục hoàn toàn trống (0 tệp, 0 B), không chứa dữ liệu.".to_string(),
            restore_hint: "Có thể khôi phục từ Thùng rác Windows nếu cần.".to_string(),
        });
    }

    // 4. Review: Downloads or folder dominated by installers/archives (>= 200 MB)
    if lower == "downloads" && n.size >= 100 * 1024 * 1024 {
        return Some(FolderAdvice {
            level: CleanupLevel::Review,
            category: "review".to_string(),
            badge: "Nên kiểm tra".to_string(),
            reason: "Thư mục tải xuống thường tích tụ bộ cài (.exe/.msi/.zip) đã dùng xong."
                .to_string(),
            restore_hint: "Mở thư mục kiểm tra và chỉ xóa các bộ cài không còn dùng.".to_string(),
        });
    }

    if n.size >= 200 * 1024 * 1024 && !n.children.is_empty() {
        let mut archive_app_bytes = 0u64;
        let mut direct_files = 0u64;
        for &cid in &n.children {
            let cn = &index.nodes[cid];
            if !cn.deleted && !cn.is_dir {
                direct_files += 1;
                if matches!(cn.category, FileCategory::Archive | FileCategory::App) {
                    archive_app_bytes += cn.size;
                }
            }
        }
        if direct_files >= 2 && archive_app_bytes * 100 / n.size >= 70 {
            return Some(FolderAdvice {
                level: CleanupLevel::Review,
                category: "archive".to_string(),
                badge: "Nên kiểm tra".to_string(),
                reason: "Chứa chủ yếu file nén / bộ cài dung lượng lớn (>= 70% thư mục)."
                    .to_string(),
                restore_hint: "Kiểm tra xem các gói cài đặt/nén bên trong còn cần lưu không."
                    .to_string(),
            });
        }

        // 5. Review: Large folder untouched for > 180 days (only leaf-ish folders to avoid spamming root)
        let now = current_unix_secs();
        let age_days = if n.modified_unix > 0 && now > n.modified_unix {
            (now - n.modified_unix) / 86_400
        } else {
            0
        };
        if age_days >= 180 && n.dir_count <= 40 {
            return Some(FolderAdvice {
                level: CleanupLevel::Review,
                category: "stale".to_string(),
                badge: "Lâu không dùng".to_string(),
                reason: format!(
                    "Thư mục nặng chưa thay đổi trong khoảng {} tháng.",
                    age_days / 30
                ),
                restore_hint: "Xem nhanh nội dung hoặc chuyển sang ổ lưu trữ ngoài nếu còn cần."
                    .to_string(),
            });
        }
    }

    None
}

fn has_junk_ancestor(index: &ScanIndex, mut node_id: usize) -> bool {
    while let Some(pid) = index.nodes[node_id].parent {
        if pid == 0 {
            break;
        }
        let lower = index.nodes[pid].name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "node_modules"
                | "target"
                | ".next"
                | ".venv"
                | "venv"
                | ".gradle"
                | "cache"
                | "caches"
                | "temp"
                | "tmp"
        ) {
            return true;
        }
        node_id = pid;
    }
    false
}

pub fn build_summary(index: &ScanIndex) -> ScanSummary {
    let root = &index.nodes[0];
    let total_size = root.size;
    let total_files = root.file_count;
    let total_dirs = root.dir_count;
    let files_per_sec = (total_files.saturating_mul(1000)) / index.elapsed_ms.max(1);

    let mut cat_bytes = [0u64; 7];
    let mut cat_counts = [0u64; 7];
    let mut ext_map: HashMap<String, (u64, u64, FileCategory)> = HashMap::new();
    let mut file_sizes: Vec<(u64, usize)> = Vec::new();
    let mut dev_junk: Vec<DevJunkItem> = Vec::new();
    let mut cleanup_suggestions: Vec<CleanupSuggestion> = Vec::new();

    for n in &index.nodes {
        if n.deleted {
            continue;
        }
        if n.is_dir {
            if n.id != 0 {
                let under_junk = has_junk_ancestor(index, n.id);
                if !under_junk {
                    if let Some(kind) = classify_dev_junk(index, n.id) {
                        let project_name = n
                            .parent
                            .map(|pid| index.nodes[pid].name.clone())
                            .unwrap_or_else(|| "-".to_string());
                        dev_junk.push(DevJunkItem {
                            id: n.id,
                            kind: kind.to_string(),
                            project_name,
                            path: index.build_path(n.id),
                            size: n.size,
                            file_count: n.file_count,
                            modified_unix: n.modified_unix,
                        });
                    }
                    if let Some(advice) = evaluate_folder_advice(index, n.id) {
                        let parent_name = n
                            .parent
                            .map(|pid| index.nodes[pid].name.clone())
                            .unwrap_or_else(|| "-".to_string());
                        cleanup_suggestions.push(CleanupSuggestion {
                            id: n.id,
                            name: n.name.clone(),
                            parent_name,
                            path: index.build_path(n.id),
                            size: n.size,
                            file_count: n.file_count,
                            modified_unix: n.modified_unix,
                            advice,
                        });
                    }
                }
            }
        } else {
            let idx = match n.category {
                FileCategory::Code => 0,
                FileCategory::Video => 1,
                FileCategory::Image => 2,
                FileCategory::Document => 3,
                FileCategory::Archive => 4,
                FileCategory::App => 5,
                FileCategory::Other => 6,
            };
            cat_bytes[idx] += n.size;
            cat_counts[idx] += 1;

            let ext = ext_of(&n.name);
            let entry = ext_map.entry(ext).or_insert((0, 0, n.category));
            entry.0 += n.size;
            entry.1 += 1;

            if n.size > 0 {
                file_sizes.push((n.size, n.id));
            }
        }
    }

    let mut categories: Vec<CategoryStat> = FileCategory::ALL
        .iter()
        .enumerate()
        .map(|(i, &cat)| {
            let bytes = cat_bytes[i];
            let percent = if total_size > 0 {
                (bytes as f64 / total_size as f64) * 100.0
            } else {
                0.0
            };
            CategoryStat {
                id: cat,
                label: cat.label().to_string(),
                color: cat.color().to_string(),
                bytes,
                file_count: cat_counts[i],
                percent,
            }
        })
        .filter(|c| c.bytes > 0 || c.file_count > 0)
        .collect();
    categories.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes));

    let mut top_extensions: Vec<ExtensionStat> = ext_map
        .into_iter()
        .map(|(ext, (bytes, file_count, category))| {
            let percent = if total_size > 0 {
                (bytes as f64 / total_size as f64) * 100.0
            } else {
                0.0
            };
            ExtensionStat {
                ext,
                category,
                color: category.color().to_string(),
                bytes,
                file_count,
                percent,
            }
        })
        .collect();
    top_extensions.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes));
    top_extensions.truncate(15);

    // Select top 200 largest files quickly using partial sort
    if file_sizes.len() > 200 {
        file_sizes.select_nth_unstable_by(200, |a, b| b.0.cmp(&a.0));
        file_sizes.truncate(200);
    }
    file_sizes.sort_unstable_by(|a, b| b.0.cmp(&a.0));

    let largest_files: Vec<NodeItemDto> = file_sizes
        .into_iter()
        .map(|(_, id)| index.to_dto(id, total_size))
        .collect();

    dev_junk.sort_unstable_by(|a, b| b.size.cmp(&a.size));
    let dev_junk_total_bytes: u64 = dev_junk.iter().map(|d| d.size).sum();

    // Sort cleanup suggestions: Safe first, then by size descending
    cleanup_suggestions.sort_unstable_by(|a, b| {
        let la = matches!(a.advice.level, CleanupLevel::Safe);
        let lb = matches!(b.advice.level, CleanupLevel::Safe);
        lb.cmp(&la).then_with(|| b.size.cmp(&a.size))
    });
    let safe_reclaimable_bytes: u64 = cleanup_suggestions
        .iter()
        .filter(|s| s.advice.level == CleanupLevel::Safe)
        .map(|s| s.size)
        .sum();
    let safe_suggestion_count = cleanup_suggestions
        .iter()
        .filter(|s| s.advice.level == CleanupLevel::Safe)
        .count();
    cleanup_suggestions.truncate(300);

    ScanSummary {
        root_id: 0,
        root_path: index.root_path.clone(),
        root_name: root.name.clone(),
        total_size,
        total_files,
        total_dirs,
        skipped_errors: index.skipped_errors,
        elapsed_ms: index.elapsed_ms,
        files_per_sec,
        cancelled: index.cancelled,
        categories,
        top_extensions,
        largest_files,
        dev_junk,
        dev_junk_total_bytes,
        cleanup_suggestions,
        safe_reclaimable_bytes,
        safe_suggestion_count,
    }
}

pub fn build_treemap(
    index: &ScanIndex,
    node_id: usize,
    max_depth: usize,
    max_children: usize,
) -> TreemapItemDto {
    let n = &index.nodes[node_id];
    let mut children = Vec::new();

    if n.is_dir && max_depth > 0 {
        let mut active: Vec<usize> = n
            .children
            .iter()
            .copied()
            .filter(|&cid| !index.nodes[cid].deleted && index.nodes[cid].size > 0)
            .collect();
        active.sort_unstable_by(|&a, &b| index.nodes[b].size.cmp(&index.nodes[a].size));

        let min_visible = (n.size / 400).max(1);
        let mut others_size = 0u64;
        let mut others_files = 0u64;
        let mut count = 0usize;

        for cid in active {
            let cn = &index.nodes[cid];
            if count < max_children && cn.size >= min_visible {
                children.push(build_treemap(
                    index,
                    cid,
                    max_depth - 1,
                    (max_children / 2).max(12),
                ));
                count += 1;
            } else {
                others_size += cn.size;
                others_files += if cn.is_dir { cn.file_count } else { 1 };
            }
        }

        if others_size > 0 {
            children.push(TreemapItemDto {
                id: node_id,
                name: format!("Các mục nhỏ khác ({others_files} tệp)"),
                path: index.build_path(node_id),
                is_dir: false,
                size: others_size,
                file_count: others_files,
                category: FileCategory::Other,
                color: "#BDC1C6".to_string(),
                children: Vec::new(),
            });
        }
    }

    let dominant_color = if n.is_dir {
        dominant_dir_color(index, node_id)
    } else {
        n.category.color().to_string()
    };

    TreemapItemDto {
        id: n.id,
        name: n.name.clone(),
        path: index.build_path(node_id),
        is_dir: n.is_dir,
        size: n.size,
        file_count: n.file_count,
        category: n.category,
        color: dominant_color,
        children,
    }
}

fn dominant_dir_color(index: &ScanIndex, node_id: usize) -> String {
    let n = &index.nodes[node_id];
    let mut buckets = [0u64; 7];
    for &cid in n.children.iter().take(48) {
        let cn = &index.nodes[cid];
        if cn.deleted || cn.is_dir {
            continue;
        }
        let i = match cn.category {
            FileCategory::Code => 0,
            FileCategory::Video => 1,
            FileCategory::Image => 2,
            FileCategory::Document => 3,
            FileCategory::Archive => 4,
            FileCategory::App => 5,
            FileCategory::Other => 6,
        };
        buckets[i] += cn.size;
    }
    let (best_idx, &best_val) = buckets
        .iter()
        .enumerate()
        .max_by_key(|(_, &v)| v)
        .unwrap_or((0, &0));
    if best_val > 0 {
        FileCategory::ALL[best_idx].color().to_string()
    } else {
        "#1A73E8".to_string()
    }
}

fn partial_hash_4k(path: &str, size: u64) -> Option<[u8; 32]> {
    let mut file = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 4096];

    let n = file.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);

    if size > 8192 {
        file.seek(SeekFrom::End(-4096)).ok()?;
        let n2 = file.read(&mut buf).ok()?;
        hasher.update(&buf[..n2]);
    }
    Some(*hasher.finalize().as_bytes())
}

fn full_blake3_hash(path: &str) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hasher.finalize().to_hex().to_string())
}

pub fn find_duplicates(index: &ScanIndex, min_size_bytes: u64) -> DuplicateReport {
    let start = Instant::now();

    // Stage 1: Group by exact byte size
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for n in &index.nodes {
        if !n.deleted && !n.is_dir && n.size >= min_size_bytes {
            by_size.entry(n.size).or_default().push(n.id);
        }
    }

    let size_candidates: Vec<(u64, usize, String)> = by_size
        .into_iter()
        .filter(|(_, ids)| ids.len() >= 2)
        .flat_map(|(size, ids)| {
            ids.into_iter()
                .map(move |id| (size, id, index.build_path(id)))
        })
        .collect();

    // Stage 2: Parallel 4KB head+tail partial BLAKE3 hash
    let partial_results: Vec<(u64, [u8; 32], usize, String)> = size_candidates
        .into_par_iter()
        .filter_map(|(size, id, path)| {
            let ph = partial_hash_4k(&path, size)?;
            Some((size, ph, id, path))
        })
        .collect();

    let mut by_partial: HashMap<(u64, [u8; 32]), Vec<(usize, String)>> = HashMap::new();
    for (size, ph, id, path) in partial_results {
        by_partial.entry((size, ph)).or_default().push((id, path));
    }

    let full_candidates: Vec<(u64, usize, String)> = by_partial
        .into_iter()
        .filter(|(_, list)| list.len() >= 2)
        .flat_map(|((size, _), list)| list.into_iter().map(move |(id, p)| (size, id, p)))
        .collect();

    let files_hashed = full_candidates.len();

    // Stage 3: Full parallel BLAKE3 hash
    let full_results: Vec<(u64, String, usize, String)> = full_candidates
        .into_par_iter()
        .filter_map(|(size, id, path)| {
            let h = full_blake3_hash(&path)?;
            Some((size, h, id, path))
        })
        .collect();

    let mut by_full: HashMap<(u64, String), Vec<(usize, String)>> = HashMap::new();
    for (size, hash, id, path) in full_results {
        by_full.entry((size, hash)).or_default().push((id, path));
    }

    let mut groups: Vec<DuplicateGroup> = by_full
        .into_iter()
        .filter(|(_, list)| list.len() >= 2)
        .map(|((file_size, hash), mut list)| {
            list.sort_by(|a, b| a.1.cmp(&b.1));
            let wasted_bytes = file_size.saturating_mul((list.len() - 1) as u64);
            let files = list
                .into_iter()
                .map(|(id, path)| {
                    let n = &index.nodes[id];
                    DuplicateFileItem {
                        id,
                        name: n.name.clone(),
                        path,
                        modified_unix: n.modified_unix,
                    }
                })
                .collect();
            DuplicateGroup {
                hash: hash[..16].to_string(),
                file_size,
                wasted_bytes,
                files,
            }
        })
        .collect();

    groups.sort_unstable_by(|a, b| b.wasted_bytes.cmp(&a.wasted_bytes));
    let total_groups = groups.len();
    let total_duplicate_files: usize = groups.iter().map(|g| g.files.len()).sum();
    let total_wasted_bytes: u64 = groups.iter().map(|g| g.wasted_bytes).sum();
    groups.truncate(150);

    DuplicateReport {
        groups,
        total_groups,
        total_duplicate_files,
        total_wasted_bytes,
        elapsed_ms: start.elapsed().as_millis().max(1) as u64,
        files_hashed,
    }
}
