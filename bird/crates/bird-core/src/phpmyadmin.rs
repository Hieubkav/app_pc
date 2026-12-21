use crate::discovery::XamppDiscovery;
use anyhow::{Context, Result, anyhow};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const PHPMYADMIN_VERSION: &str = "5.2.3";
pub const PHPMYADMIN_DOWNLOAD_URL: &str =
    "https://files.phpmyadmin.net/phpMyAdmin/5.2.3/phpMyAdmin-5.2.3-all-languages.zip";

#[derive(Debug, Clone)]
pub struct PhpMyAdminLocation {
    pub path: PathBuf,
    pub standalone: bool,
    pub version: Option<String>,
}

pub fn bird_phpmyadmin_dir(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join("phpmyadmin")
}

pub fn resolve_phpmyadmin(
    runtime_dir: &Path,
    xampp: Option<&XamppDiscovery>,
) -> Option<PhpMyAdminLocation> {
    let standalone_dir = bird_phpmyadmin_dir(runtime_dir);
    if standalone_dir.join("index.php").is_file() {
        let version = read_phpmyadmin_version(&standalone_dir);
        return Some(PhpMyAdminLocation {
            path: standalone_dir,
            standalone: true,
            version,
        });
    }

    if let Some(x) = xampp {
        if let Some(pma_dir) = &x.phpmyadmin_dir {
            if pma_dir.join("index.php").is_file() {
                let version = read_phpmyadmin_version(pma_dir);
                return Some(PhpMyAdminLocation {
                    path: pma_dir.clone(),
                    standalone: false,
                    version,
                });
            }
        }
    }

    None
}

pub fn read_phpmyadmin_version(pma_dir: &Path) -> Option<String> {
    if let Ok(entries) = fs::read_dir(pma_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(ver) = name.strip_prefix("RELEASE-DATE-") {
                let trimmed = ver.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }

    if let Ok(raw) = fs::read_to_string(pma_dir.join("package.json")) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(v) = val.get("version").and_then(|x| x.as_str()) {
                if !v.trim().is_empty() {
                    return Some(v.trim().to_string());
                }
            }
        }
    }

    None
}

fn escape_php_single_quoted(input: &str) -> String {
    input.replace('\\', "\\\\").replace('\'', "\\'")
}

pub fn write_standalone_config(
    pma_dir: &Path,
    mysql_port: u16,
    mysql_user: &str,
    mysql_password: &str,
) -> Result<()> {
    let tmp_dir = pma_dir.join("tmp");
    fs::create_dir_all(&tmp_dir)
        .with_context(|| format!("Không tạo được thư mục tmp cho phpMyAdmin: {}", tmp_dir.display()))?;

    let secret = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let blowfish = &secret[..32];
    let tmp_str = escape_php_single_quoted(&tmp_dir.to_string_lossy().replace('\\', "/"));
    let user_str = escape_php_single_quoted(mysql_user);
    let pass_str = escape_php_single_quoted(mysql_password);

    let config_php = format!(
        "<?php\n\
         declare(strict_types=1);\n\
         \n\
         // Managed by Bird — Standalone phpMyAdmin Configuration\n\
         $cfg['blowfish_secret'] = '{blowfish}';\n\
         $cfg['AllowThirdPartyFraming'] = true;\n\
         $cfg['DefaultLang'] = 'vi';\n\
         $cfg['Lang'] = '';\n\
         $cfg['SendErrorReports'] = 'never';\n\
         $cfg['VersionCheck'] = false;\n\
         $cfg['TempDir'] = '{tmp_str}';\n\
         \n\
         $i = 1;\n\
         $cfg['Servers'][$i]['auth_type'] = 'config';\n\
         $cfg['Servers'][$i]['host'] = '127.0.0.1';\n\
         $cfg['Servers'][$i]['port'] = '{mysql_port}';\n\
         $cfg['Servers'][$i]['connect_type'] = 'tcp';\n\
         $cfg['Servers'][$i]['compress'] = false;\n\
         $cfg['Servers'][$i]['user'] = '{user_str}';\n\
         $cfg['Servers'][$i]['password'] = '{pass_str}';\n\
         $cfg['Servers'][$i]['AllowNoPassword'] = true;\n\
         \n\
         $cfg['UploadDir'] = '';\n\
         $cfg['SaveDir'] = '';\n"
    );

    let config_path = pma_dir.join("config.inc.php");
    fs::write(&config_path, config_php)
        .with_context(|| format!("Không ghi được {}", config_path.display()))?;
    Ok(())
}

pub fn ensure_standalone_config(
    runtime_dir: &Path,
    mysql_port: u16,
    mysql_user: &str,
    mysql_password: &str,
) -> Result<()> {
    let pma_dir = bird_phpmyadmin_dir(runtime_dir);
    if !pma_dir.join("index.php").is_file() {
        return Ok(());
    }
    let config_path = pma_dir.join("config.inc.php");
    if !config_path.is_file() {
        write_standalone_config(&pma_dir, mysql_port, mysql_user, mysql_password)?;
    } else {
        let _ = fs::create_dir_all(pma_dir.join("tmp"));
    }
    Ok(())
}

pub fn install_standalone_phpmyadmin(
    runtime_dir: &Path,
    mysql_port: u16,
    mysql_user: &str,
    mysql_password: &str,
) -> Result<PhpMyAdminLocation> {
    let target_dir = bird_phpmyadmin_dir(runtime_dir);
    let stage_root = runtime_dir.join(format!("_pma_install_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&stage_root)
        .with_context(|| format!("Không tạo được thư mục tạm {}", stage_root.display()))?;

    let res = (|| -> Result<PhpMyAdminLocation> {
        let zip_path = stage_root.join(format!("phpMyAdmin-{PHPMYADMIN_VERSION}.zip"));
        let extract_dir = stage_root.join("extracted");
        fs::create_dir_all(&extract_dir)?;

        let mut curl = Command::new("curl.exe");
        curl.args([
            "-fsSL",
            "--retry",
            "2",
            "-o",
            &zip_path.to_string_lossy(),
            PHPMYADMIN_DOWNLOAD_URL,
        ]);
        #[cfg(windows)]
        curl.creation_flags(CREATE_NO_WINDOW);
        let curl_out = curl
            .output()
            .context("Không chạy được curl.exe để tải phpMyAdmin")?;
        if !curl_out.status.success() {
            let err = String::from_utf8_lossy(&curl_out.stderr);
            return Err(anyhow!("Tải phpMyAdmin {PHPMYADMIN_VERSION} thất bại: {err}"));
        }

        let mut tar = Command::new("tar.exe");
        tar.args([
            "-xf",
            &zip_path.to_string_lossy(),
            "-C",
            &extract_dir.to_string_lossy(),
        ]);
        #[cfg(windows)]
        tar.creation_flags(CREATE_NO_WINDOW);
        let tar_out = tar
            .output()
            .context("Không chạy được tar.exe để giải nén phpMyAdmin")?;
        if !tar_out.status.success() {
            let err = String::from_utf8_lossy(&tar_out.stderr);
            return Err(anyhow!("Giải nén phpMyAdmin thất bại: {err}"));
        }

        let extracted_root = find_extracted_pma_root(&extract_dir)
            .ok_or_else(|| anyhow!("Không tìm thấy index.php sau khi giải nén phpMyAdmin"))?;

        if target_dir.exists() {
            fs::remove_dir_all(&target_dir).with_context(|| {
                format!(
                    "Không thể thay thế thư mục phpMyAdmin cũ {}",
                    target_dir.display()
                )
            })?;
        }
        fs::rename(&extracted_root, &target_dir).with_context(|| {
            format!(
                "Không thể di chuyển phpMyAdmin vào {}",
                target_dir.display()
            )
        })?;

        write_standalone_config(&target_dir, mysql_port, mysql_user, mysql_password)?;

        let version = read_phpmyadmin_version(&target_dir)
            .or_else(|| Some(PHPMYADMIN_VERSION.to_string()));
        Ok(PhpMyAdminLocation {
            path: target_dir,
            standalone: true,
            version,
        })
    })();

    let _ = fs::remove_dir_all(&stage_root);
    res
}

fn find_extracted_pma_root(extract_dir: &Path) -> Option<PathBuf> {
    if extract_dir.join("index.php").is_file() {
        return Some(extract_dir.to_path_buf());
    }
    let entries = fs::read_dir(extract_dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("index.php").is_file() {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn writes_standalone_config_and_resolves_standalone_first() {
        let dir = tempdir().unwrap();
        let pma_dir = bird_phpmyadmin_dir(dir.path());
        fs::create_dir_all(&pma_dir).unwrap();
        fs::write(pma_dir.join("index.php"), "<?php echo 'ok';").unwrap();
        fs::write(pma_dir.join("RELEASE-DATE-5.2.3"), "2025-10-08").unwrap();

        ensure_standalone_config(dir.path(), 3306, "root", "").unwrap();

        let cfg = fs::read_to_string(pma_dir.join("config.inc.php")).unwrap();
        assert!(cfg.contains("AllowThirdPartyFraming'] = true"));
        assert!(cfg.contains("DefaultLang'] = 'vi'"));
        assert!(pma_dir.join("tmp").is_dir());

        let loc = resolve_phpmyadmin(dir.path(), None).expect("should resolve standalone");
        assert!(loc.standalone);
        assert_eq!(loc.version.as_deref(), Some("5.2.3"));
    }
}
