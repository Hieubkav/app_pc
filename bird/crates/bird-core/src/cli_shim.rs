use crate::types::{PhpInstallation, PhpVersion};
use anyhow::{Context, Result, anyhow};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(windows)]
use winreg::{RegKey, RegValue, enums::*};

pub fn bird_bin_dir(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join("bin")
}

pub fn sync_php_shims(
    runtime_dir: &Path,
    installs: &BTreeMap<PhpVersion, PhpInstallation>,
    global_php: PhpVersion,
) -> Result<PathBuf> {
    let target = installs
        .get(&global_php)
        .ok_or_else(|| anyhow!("Không tìm thấy bản PHP {global_php} để đặt làm Current PHP"))?;

    let bin_dir = bird_bin_dir(runtime_dir);
    fs::create_dir_all(&bin_dir)?;

    let php_exe_win = target.php_exe.to_string_lossy().to_string();
    let php_cgi_win = target.php_cgi_exe.to_string_lossy().to_string();
    let php_exe_posix = to_posix_path(&target.php_exe);

    let php_bat = format!(
        "@echo off\r\nsetlocal\r\n\"{php_exe_win}\" %*\r\nexit /b %ERRORLEVEL%\r\n"
    );
    fs::write(bin_dir.join("php.bat"), php_bat).context("Không ghi được shim php.bat")?;

    let php_cgi_bat = format!(
        "@echo off\r\nsetlocal\r\n\"{php_cgi_win}\" %*\r\nexit /b %ERRORLEVEL%\r\n"
    );
    fs::write(bin_dir.join("php-cgi.bat"), php_cgi_bat)
        .context("Không ghi được shim php-cgi.bat")?;

    let php_sh = format!("#!/usr/bin/env sh\nexec \"{php_exe_posix}\" \"$@\"\n");
    fs::write(bin_dir.join("php"), php_sh).context("Không ghi được shim php cho Git Bash")?;

    for (ver, inst) in installs {
        let alias = ver.herd_dir_name();
        let bat_path = bin_dir.join(format!("{alias}.bat"));
        if !bat_path.exists() {
            let exe_win = inst.php_exe.to_string_lossy().to_string();
            let ver_bat = format!(
                "@echo off\r\nsetlocal\r\n\"{exe_win}\" %*\r\nexit /b %ERRORLEVEL%\r\n"
            );
            let _ = fs::write(bat_path, ver_bat);
        }

        let sh_path = bin_dir.join(alias);
        if !sh_path.exists() {
            let exe_posix = to_posix_path(&inst.php_exe);
            let ver_sh = format!("#!/usr/bin/env sh\nexec \"{exe_posix}\" \"$@\"\n");
            let _ = fs::write(sh_path, ver_sh);
        }
    }

    fs::write(runtime_dir.join("current_php.txt"), global_php.label())?;
    Ok(bin_dir)
}

#[cfg(windows)]
pub fn is_bin_dir_on_user_path(bin_dir: &Path) -> bool {
    let target = normalize_path_cmp(bin_dir);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(env_key) = hkcu.open_subkey_with_flags("Environment", KEY_READ) else {
        return false;
    };
    let Ok(raw): Result<String, _> = env_key.get_value("Path") else {
        return false;
    };
    raw.split(';').any(|entry| normalize_str_cmp(entry) == target)
}

#[cfg(not(windows))]
pub fn is_bin_dir_on_user_path(_bin_dir: &Path) -> bool {
    false
}

#[cfg(windows)]
pub fn ensure_bird_bin_on_user_path(bin_dir: &Path) -> Result<bool> {
    let bin_str = bin_dir.to_string_lossy().to_string();
    let target_norm = normalize_str_cmp(&bin_str);

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let env_key = hkcu
        .open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)
        .context("Không mở được HKCU\\Environment để cập nhật User PATH")?;

    let current: String = env_key.get_value("Path").unwrap_or_default();
    let entries: Vec<&str> = current
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let already_first = entries
        .first()
        .is_some_and(|first| normalize_str_cmp(first) == target_norm);
    let has_herd = entries
        .iter()
        .any(|e| normalize_str_cmp(e).contains(r"\.config\herd\bin"));

    if already_first && !has_herd {
        return Ok(false);
    }

    let mut filtered: Vec<String> = Vec::with_capacity(entries.len() + 1);
    filtered.push(bin_str);
    for entry in entries {
        let norm = normalize_str_cmp(entry);
        if norm != target_norm && !norm.contains(r"\.config\herd\bin") {
            filtered.push(entry.to_string());
        }
    }

    let new_path = filtered.join(";");
    let mut utf16: Vec<u16> = new_path.encode_utf16().collect();
    utf16.push(0);
    let bytes: Vec<u8> = utf16.iter().flat_map(|u| u.to_le_bytes()).collect();
    let reg_val = RegValue {
        bytes: bytes.into(),
        vtype: REG_EXPAND_SZ,
    };
    env_key
        .set_raw_value("Path", &reg_val)
        .context("Không ghi được User PATH vào Registry")?;

    Ok(true)
}

#[cfg(not(windows))]
pub fn ensure_bird_bin_on_user_path(_bin_dir: &Path) -> Result<bool> {
    Ok(false)
}

fn to_posix_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    if raw.len() >= 2 && raw.as_bytes()[1] == b':' {
        let drive = (raw.as_bytes()[0] as char).to_ascii_lowercase();
        format!("/{drive}{}", &raw[2..])
    } else {
        raw
    }
}

fn normalize_path_cmp(p: &Path) -> String {
    normalize_str_cmp(&p.to_string_lossy())
}

fn normalize_str_cmp(s: &str) -> String {
    s.trim()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_windows_drive_path_to_posix() {
        let p = Path::new(r"E:\stondy\app_PC\bird\runtime\php\php84\php.exe");
        assert_eq!(
            to_posix_path(p),
            "/e/stondy/app_PC/bird/runtime/php/php84/php.exe"
        );
    }
}
