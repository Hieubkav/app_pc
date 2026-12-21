use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct DiskCleanResult {
    pub bytes_freed: u64,
    pub files_deleted: usize,
    pub skipped: usize,
}

fn user_temp_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(t) = std::env::var_os("TEMP") {
        dirs.push(PathBuf::from(t));
    }
    let win_temp = PathBuf::from(r"C:\Windows\Temp");
    if win_temp.exists() {
        dirs.push(win_temp);
    }
    dirs
}

fn dev_and_browser_cache_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        // Safe cache-only subfolders (never touches logins/cookies/extensions!)
        for rel in [
            r"Microsoft\Edge\User Data\Default\Cache\Cache_Data",
            r"Microsoft\Edge\User Data\Default\Code Cache",
            r"Google\Chrome\User Data\Default\Cache\Cache_Data",
            r"Google\Chrome\User Data\Default\Code Cache",
            r"npm-cache\_cacache",
            r"pip\cache",
        ] {
            let p = local.join(rel);
            if p.exists() {
                dirs.push(p);
            }
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let profile = PathBuf::from(profile);
        for rel in [r".bun\install\cache"] {
            let p = profile.join(rel);
            if p.exists() {
                dirs.push(p);
            }
        }
    }
    dirs
}

fn clean_dir_contents(dir: &Path, res: &mut DiskCleanResult, depth: usize) {
    if depth > 8 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            res.skipped += 1;
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        if meta.is_dir() {
            clean_dir_contents(&path, res, depth + 1);
            let _ = fs::remove_dir(&path);
        } else if meta.is_file() {
            let sz = meta.len();
            if fs::remove_file(&path).is_ok() {
                res.bytes_freed = res.bytes_freed.saturating_add(sz);
                res.files_deleted += 1;
            } else {
                res.skipped += 1;
            }
        }
    }
}

pub fn clean_temp_files() -> DiskCleanResult {
    let mut res = DiskCleanResult::default();
    for dir in user_temp_dirs() {
        clean_dir_contents(&dir, &mut res, 0);
    }
    res
}

pub fn clean_dev_caches() -> DiskCleanResult {
    let mut res = DiskCleanResult::default();
    for dir in dev_and_browser_cache_dirs() {
        clean_dir_contents(&dir, &mut res, 0);
    }
    res
}
