use serde::Serialize;
use std::fs;
use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn git_cmd(root: &str, args: &[&str]) -> Result<std::process::Output, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .args(["-c", "core.quotepath=false"])
        .args(args);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output().map_err(|e| format!("Failed to run git: {e}"))
}

fn git_stdout(root: &str, args: &[&str]) -> Result<String, String> {
    let out = git_cmd(root, args)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(if !stderr.is_empty() { stderr } else { stdout })
    }
}

#[derive(Serialize)]
pub struct GitInfo {
    pub is_repo: bool,
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    pub remote_url: String,
    pub github_slug: Option<String>,
}

#[derive(Serialize)]
pub struct GitStatusEntry {
    pub path: String,
    pub status: String,
    pub staged: bool,
}

#[derive(Serialize)]
pub struct GitStatusResult {
    pub staged: Vec<GitStatusEntry>,
    pub unstaged: Vec<GitStatusEntry>,
}

#[derive(Serialize)]
pub struct GitDiffPayload {
    pub original: String,
    pub modified: String,
    pub original_label: String,
    pub modified_label: String,
}

#[derive(Serialize)]
pub struct GitCommitItem {
    pub hash: String,
    pub short_hash: String,
    pub parents: Vec<String>,
    pub refs: Vec<String>,
    pub author: String,
    pub relative_date: String,
    pub iso_date: String,
    pub subject: String,
}

#[derive(Serialize)]
pub struct GitCommitFile {
    pub status: String,
    pub path: String,
    pub old_path: Option<String>,
}

#[derive(Serialize)]
pub struct GitBranchItem {
    pub name: String,
    pub is_current: bool,
    pub is_remote: bool,
}

fn parse_github_slug(url: &str) -> Option<String> {
    let cleaned = url.trim().trim_end_matches(".git");
    if let Some(idx) = cleaned.find("github.com") {
        let rest = &cleaned[idx + "github.com".len()..];
        let trimmed = rest.trim_start_matches(|c| c == '/' || c == ':');
        if trimmed.contains('/') {
            return Some(trimmed.to_string());
        }
    }
    None
}

#[tauri::command]
pub fn git_info(root: String) -> Result<GitInfo, String> {
    let check = git_cmd(&root, &["rev-parse", "--is-inside-work-tree"]);
    let is_repo = match check {
        Ok(o) => o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "true",
        Err(_) => false,
    };
    if !is_repo {
        return Ok(GitInfo {
            is_repo: false,
            branch: String::new(),
            ahead: 0,
            behind: 0,
            remote_url: String::new(),
            github_slug: None,
        });
    }

    let branch = git_stdout(&root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_default()
        .trim()
        .to_string();

    let mut ahead = 0u32;
    let mut behind = 0u32;
    if let Ok(ab) = git_stdout(&root, &["rev-list", "--left-right", "--count", "@{u}...HEAD"]) {
        let parts: Vec<&str> = ab.split_whitespace().collect();
        if parts.len() == 2 {
            behind = parts[0].parse().unwrap_or(0);
            ahead = parts[1].parse().unwrap_or(0);
        }
    }

    let remote_url = git_stdout(&root, &["remote", "get-url", "origin"])
        .unwrap_or_default()
        .trim()
        .to_string();
    let github_slug = parse_github_slug(&remote_url);

    Ok(GitInfo {
        is_repo: true,
        branch,
        ahead,
        behind,
        remote_url,
        github_slug,
    })
}

#[tauri::command]
pub fn git_status(root: String) -> Result<GitStatusResult, String> {
    let out = git_stdout(&root, &["status", "--porcelain=v1", "-uall"])?;
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();

    for line in out.lines() {
        if line.len() < 4 {
            continue;
        }
        let bytes = line.as_bytes();
        let x = bytes[0] as char;
        let y = bytes[1] as char;
        let raw_path = line[3..].trim();
        let path = if let Some((_, new_p)) = raw_path.split_once(" -> ") {
            new_p.to_string()
        } else {
            raw_path.to_string()
        };

        if x == '?' && y == '?' {
            unstaged.push(GitStatusEntry {
                path,
                status: "U".to_string(),
                staged: false,
            });
            continue;
        }
        if x != ' ' {
            staged.push(GitStatusEntry {
                path: path.clone(),
                status: x.to_string(),
                staged: true,
            });
        }
        if y != ' ' {
            unstaged.push(GitStatusEntry {
                path,
                status: y.to_string(),
                staged: false,
            });
        }
    }

    Ok(GitStatusResult { staged, unstaged })
}

#[tauri::command]
pub fn git_diff_file(
    root: String,
    rel_path: String,
    mode: String,
    commit_hash: Option<String>,
    old_path: Option<String>,
) -> Result<GitDiffPayload, String> {
    let norm = rel_path.replace('\\', "/");
    let norm_old = old_path
        .map(|p| p.replace('\\', "/"))
        .unwrap_or_else(|| norm.clone());

    match mode.as_str() {
        "working" => {
            let orig = git_stdout(&root, &["show", &format!(":{norm}")])
                .or_else(|_| git_stdout(&root, &["show", &format!("HEAD:{norm}")]))
                .unwrap_or_default();
            let full = Path::new(&root).join(&rel_path);
            let modi = fs::read_to_string(&full).unwrap_or_default();
            Ok(GitDiffPayload {
                original: orig,
                modified: modi,
                original_label: format!("{norm} (Index/HEAD)"),
                modified_label: format!("{norm} (Working Tree)"),
            })
        }
        "staged" => {
            let orig = git_stdout(&root, &["show", &format!("HEAD:{norm_old}")]).unwrap_or_default();
            let modi = git_stdout(&root, &["show", &format!(":{norm}")]).unwrap_or_default();
            Ok(GitDiffPayload {
                original: orig,
                modified: modi,
                original_label: format!("{norm} (HEAD)"),
                modified_label: format!("{norm} (Staged)"),
            })
        }
        "commit" => {
            let hash = commit_hash.ok_or("Missing commit_hash")?;
            let short: String = hash.chars().take(7).collect();
            let orig = git_stdout(&root, &["show", &format!("{hash}^:{norm_old}")]).unwrap_or_default();
            let modi = git_stdout(&root, &["show", &format!("{hash}:{norm}")]).unwrap_or_default();
            Ok(GitDiffPayload {
                original: orig,
                modified: modi,
                original_label: format!("{norm_old} ({short}^)"),
                modified_label: format!("{norm} ({short})"),
            })
        }
        "branch" => {
            let base = commit_hash.ok_or("Missing base branch")?;
            let orig = git_stdout(&root, &["show", &format!("{base}:{norm_old}")]).unwrap_or_default();
            let full = Path::new(&root).join(&rel_path);
            let modi = fs::read_to_string(&full)
                .or_else(|_| git_stdout(&root, &["show", &format!("HEAD:{norm}")]))
                .unwrap_or_default();
            Ok(GitDiffPayload {
                original: orig,
                modified: modi,
                original_label: format!("{norm_old} ({base})"),
                modified_label: format!("{norm} (Current)"),
            })
        }
        _ => Err(format!("Unsupported diff mode: {mode}")),
    }
}

#[tauri::command]
pub fn git_stage(root: String, paths: Vec<String>) -> Result<(), String> {
    if paths.is_empty() {
        git_stdout(&root, &["add", "-A"])?;
    } else {
        let mut args = vec!["add", "--"];
        let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
        args.extend(refs);
        git_stdout(&root, &args)?;
    }
    Ok(())
}

#[tauri::command]
pub fn git_unstage(root: String, paths: Vec<String>) -> Result<(), String> {
    if paths.is_empty() {
        git_stdout(&root, &["reset", "HEAD"])?;
    } else {
        let mut args = vec!["reset", "HEAD", "--"];
        let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
        args.extend(refs);
        git_stdout(&root, &args)?;
    }
    Ok(())
}

#[tauri::command]
pub fn git_discard(root: String, rel_path: String, untracked: bool) -> Result<(), String> {
    if untracked {
        let full = Path::new(&root).join(&rel_path);
        if full.is_dir() {
            fs::remove_dir_all(&full).map_err(|e| e.to_string())?;
        } else if full.exists() {
            fs::remove_file(&full).map_err(|e| e.to_string())?;
        }
    } else {
        git_stdout(&root, &["checkout", "--", &rel_path])?;
    }
    Ok(())
}

#[tauri::command]
pub fn git_commit(root: String, message: String) -> Result<String, String> {
    let msg = message.trim();
    if msg.is_empty() {
        return Err("Vui lòng nhập nội dung commit.".to_string());
    }
    git_stdout(&root, &["commit", "-m", msg])
}

#[tauri::command]
pub fn git_commits(root: String, limit: u32, all_branches: bool) -> Result<Vec<GitCommitItem>, String> {
    let lim = format!("-n{}", limit.clamp(10, 500));
    let fmt = "--pretty=format:%H%x1f%h%x1f%P%x1f%D%x1f%an%x1f%ar%x1f%ai%x1f%s%x1e";
    let mut args = vec!["log", &lim, fmt];
    if all_branches {
        args.push("--all");
    }
    let out = git_stdout(&root, &args)?;
    let mut commits = Vec::new();

    for rec in out.split('\x1e') {
        let rec = rec.trim();
        if rec.is_empty() {
            continue;
        }
        let cols: Vec<&str> = rec.split('\x1f').collect();
        if cols.len() < 8 {
            continue;
        }
        let parents: Vec<String> = cols[2]
            .split_whitespace()
            .map(|s| s.to_string())
            .collect();
        let refs: Vec<String> = cols[3]
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        commits.push(GitCommitItem {
            hash: cols[0].to_string(),
            short_hash: cols[1].to_string(),
            parents,
            refs,
            author: cols[4].to_string(),
            relative_date: cols[5].to_string(),
            iso_date: cols[6].to_string(),
            subject: cols[7].to_string(),
        });
    }
    Ok(commits)
}

#[tauri::command]
pub fn git_commit_files(root: String, hash: String) -> Result<Vec<GitCommitFile>, String> {
    let out = git_stdout(
        &root,
        &["show", "--name-status", "--format=", "--first-parent", &hash],
    )?;
    let mut files = Vec::new();
    for line in out.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 3 && (parts[0].starts_with('R') || parts[0].starts_with('C')) {
            files.push(GitCommitFile {
                status: parts[0].chars().next().unwrap_or('R').to_string(),
                old_path: Some(parts[1].to_string()),
                path: parts[2].to_string(),
            });
        } else if parts.len() >= 2 {
            files.push(GitCommitFile {
                status: parts[0].chars().next().unwrap_or('M').to_string(),
                old_path: None,
                path: parts[1].to_string(),
            });
        }
    }
    Ok(files)
}

#[tauri::command]
pub fn git_fetch(root: String) -> Result<String, String> {
    let out = git_cmd(&root, &["fetch", "--all", "--prune"])?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();
    if out.status.success() {
        Ok(if combined.is_empty() {
            "Fetch thành công (đã đồng bộ mới nhất từ GitHub).".to_string()
        } else {
            combined
        })
    } else {
        Err(combined)
    }
}

#[tauri::command]
pub fn git_pull(root: String) -> Result<String, String> {
    let out = git_cmd(&root, &["pull"])?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();
    if out.status.success() {
        Ok(combined)
    } else {
        Err(combined)
    }
}

#[tauri::command]
pub fn git_push(root: String) -> Result<String, String> {
    let out = git_cmd(&root, &["push"])?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();
    if out.status.success() {
        Ok(if combined.is_empty() {
            "Push thành công lên GitHub.".to_string()
        } else {
            combined
        })
    } else {
        Err(combined)
    }
}

#[tauri::command]
pub fn git_branches(root: String) -> Result<Vec<GitBranchItem>, String> {
    let out = git_stdout(&root, &["branch", "-a", "--format=%(HEAD)|%(refname:short)"])?;
    let mut branches = Vec::new();
    for line in out.lines() {
        if let Some((head, name)) = line.split_once('|') {
            let name = name.trim();
            if name.is_empty() || name.ends_with("/HEAD") {
                continue;
            }
            branches.push(GitBranchItem {
                name: name.to_string(),
                is_current: head.trim() == "*",
                is_remote: name.starts_with("origin/"),
            });
        }
    }
    Ok(branches)
}

#[tauri::command]
pub fn git_checkout(root: String, branch: String) -> Result<String, String> {
    let target = branch.strip_prefix("origin/").unwrap_or(&branch);
    git_stdout(&root, &["checkout", target])
}

#[tauri::command]
pub fn git_create_branch(root: String, name: String) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("Tên nhánh không được để trống.".to_string());
    }
    git_stdout(&root, &["checkout", "-b", n])
}

#[tauri::command]
pub fn git_compare_branch(root: String, base_branch: String) -> Result<Vec<GitCommitFile>, String> {
    let out = git_stdout(&root, &["diff", "--name-status", &base_branch])?;
    let mut files = Vec::new();
    for line in out.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 3 && (parts[0].starts_with('R') || parts[0].starts_with('C')) {
            files.push(GitCommitFile {
                status: parts[0].chars().next().unwrap_or('R').to_string(),
                old_path: Some(parts[1].to_string()),
                path: parts[2].to_string(),
            });
        } else if parts.len() >= 2 {
            files.push(GitCommitFile {
                status: parts[0].chars().next().unwrap_or('M').to_string(),
                old_path: None,
                path: parts[1].to_string(),
            });
        }
    }
    Ok(files)
}
