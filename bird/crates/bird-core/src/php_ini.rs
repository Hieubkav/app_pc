use crate::types::{PhpExtensionItem, PhpIniProfile, PhpInstallation, PhpQuickSettings};
use anyhow::{Context, Result, anyhow};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const ZEND_EXTENSIONS: &[&str] = &["opcache", "xdebug"];

pub fn read_php_ini_profile(install: &PhpInstallation) -> Result<PhpIniProfile> {
    let ini_path = install
        .ini_path
        .as_ref()
        .ok_or_else(|| anyhow!("Không tìm thấy file php.ini cho PHP {}", install.version))?;
    let raw_content = fs::read_to_string(ini_path)
        .with_context(|| format!("Không đọc được {}", ini_path.display()))?;

    let ext_dir = install
        .php_exe
        .parent()
        .map(|p| p.join("ext"))
        .unwrap_or_default();

    let mut dll_names: BTreeSet<String> = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(&ext_dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            let lower = fname.to_ascii_lowercase();
            if lower.starts_with("php_") && lower.ends_with(".dll") {
                let short = lower
                    .trim_start_matches("php_")
                    .trim_end_matches(".dll")
                    .to_string();
                if !matches!(short.as_str(), "dl_test" | "zend_test") {
                    dll_names.insert(short);
                }
            }
        }
    }

    let mut ini_states: BTreeMap<String, (bool, bool)> = BTreeMap::new();
    for line in raw_content.lines() {
        if let Some((name, enabled, is_zend)) = parse_extension_line(line) {
            ini_states
                .entry(name)
                .and_modify(|(cur_enabled, cur_zend)| {
                    if enabled {
                        *cur_enabled = true;
                    }
                    if is_zend {
                        *cur_zend = true;
                    }
                })
                .or_insert((enabled, is_zend));
        }
    }

    let mut all_names: BTreeSet<String> = dll_names.clone();
    for k in ini_states.keys() {
        if dll_names.contains(k) {
            all_names.insert(k.clone());
        }
    }

    let mut extensions: Vec<PhpExtensionItem> = all_names
        .into_iter()
        .map(|name| {
            let (enabled, is_zend_from_ini) = ini_states.get(&name).copied().unwrap_or((false, false));
            let is_zend = is_zend_from_ini || ZEND_EXTENSIONS.contains(&name.as_str());
            let dll_file = format!("php_{name}.dll");
            let description = extension_description(&name).to_string();
            PhpExtensionItem {
                name,
                dll_file,
                enabled,
                is_zend,
                description,
            }
        })
        .collect();

    extensions.sort_by(|a, b| b.enabled.cmp(&a.enabled).then(a.name.cmp(&b.name)));

    let settings = parse_quick_settings(&raw_content);

    Ok(PhpIniProfile {
        version: install.version,
        full_version: install.full_version.clone(),
        ini_path: ini_path.to_string_lossy().to_string(),
        ext_dir: ext_dir.to_string_lossy().to_string(),
        extensions,
        settings,
        raw_content,
    })
}

pub fn toggle_extension_in_file(
    install: &PhpInstallation,
    ext_name: &str,
    enable: bool,
) -> Result<PhpIniProfile> {
    let ini_path = install
        .ini_path
        .as_ref()
        .ok_or_else(|| anyhow!("Không tìm thấy php.ini cho PHP {}", install.version))?;
    ensure_backup_once(ini_path);

    let raw = fs::read_to_string(ini_path)?;
    let updated = apply_extension_toggle(&raw, ext_name, enable);
    fs::write(ini_path, updated)?;
    read_php_ini_profile(install)
}

pub fn update_quick_settings_in_file(
    install: &PhpInstallation,
    settings: &PhpQuickSettings,
) -> Result<PhpIniProfile> {
    let ini_path = install
        .ini_path
        .as_ref()
        .ok_or_else(|| anyhow!("Không tìm thấy php.ini cho PHP {}", install.version))?;
    ensure_backup_once(ini_path);

    let mut content = fs::read_to_string(ini_path)?;
    let pairs = [
        ("memory_limit", settings.memory_limit.trim()),
        ("upload_max_filesize", settings.upload_max_filesize.trim()),
        ("post_max_size", settings.post_max_size.trim()),
        ("max_execution_time", settings.max_execution_time.trim()),
        ("max_input_vars", settings.max_input_vars.trim()),
        ("display_errors", settings.display_errors.trim()),
        ("date.timezone", settings.date_timezone.trim()),
    ];

    for (key, val) in pairs {
        if !val.is_empty() {
            content = upsert_ini_directive(&content, key, val);
        }
    }

    fs::write(ini_path, content)?;
    read_php_ini_profile(install)
}

pub fn save_raw_ini_file(install: &PhpInstallation, raw_content: &str) -> Result<PhpIniProfile> {
    let ini_path = install
        .ini_path
        .as_ref()
        .ok_or_else(|| anyhow!("Không tìm thấy php.ini cho PHP {}", install.version))?;
    ensure_backup_once(ini_path);
    fs::write(ini_path, raw_content)?;
    read_php_ini_profile(install)
}

fn ensure_backup_once(ini_path: &Path) {
    let backup = ini_path.with_extension("ini.bird-backup");
    if !backup.exists() {
        let _ = fs::copy(ini_path, backup);
    }
}

pub fn parse_extension_line(line: &str) -> Option<(String, bool, bool)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (enabled, after_comment) = if let Some(rest) = trimmed.strip_prefix(';') {
        (false, rest.trim_start())
    } else {
        (true, trimmed)
    };

    let (is_zend, value_part) = if let Some(rest) = strip_prefix_ignore_ascii_case(after_comment, "zend_extension") {
        (true, rest.trim_start())
    } else if let Some(rest) = strip_prefix_ignore_ascii_case(after_comment, "extension") {
        (false, rest.trim_start())
    } else {
        return None;
    };

    let after_eq = value_part.strip_prefix('=')?.trim_start();
    let val_no_comment = after_eq.split(';').next()?.trim().trim_matches('"').trim_matches('\'');
    if val_no_comment.is_empty()
        || val_no_comment.contains('/')
        || val_no_comment.contains('\\')
        || val_no_comment.eq_ignore_ascii_case("modulename")
    {
        return None;
    }

    let normalized = normalize_ext_name(val_no_comment);
    if normalized.is_empty() {
        return None;
    }
    Some((normalized, enabled, is_zend))
}

fn normalize_ext_name(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    lower
        .trim_start_matches("php_")
        .trim_end_matches(".dll")
        .trim_end_matches(".so")
        .to_string()
}

pub fn apply_extension_toggle(raw: &str, target_name: &str, enable: bool) -> String {
    let target = normalize_ext_name(target_name);
    let is_zend = ZEND_EXTENSIONS.contains(&target.as_str());
    let line_ending = if raw.contains("\r\n") { "\r\n" } else { "\n" };

    let mut matched = false;
    let mut out_lines: Vec<String> = Vec::new();

    for line in raw.lines() {
        if let Some((name, _currently_enabled, line_is_zend)) = parse_extension_line(line) {
            if name == target {
                matched = true;
                let directive = if line_is_zend || is_zend {
                    "zend_extension"
                } else {
                    "extension"
                };
                let inline_comment = extract_inline_comment(line);
                let new_line = if enable {
                    format!("{directive}={target}{inline_comment}")
                } else {
                    format!(";{directive}={target}{inline_comment}")
                };
                out_lines.push(new_line);
                continue;
            }
        }
        out_lines.push(line.to_string());
    }

    if !matched && enable {
        let directive = if is_zend { "zend_extension" } else { "extension" };
        out_lines.push(format!("{directive}={target}"));
    }

    let mut joined = out_lines.join(line_ending);
    joined.push_str(line_ending);
    joined
}

fn extract_inline_comment(line: &str) -> String {
    let stripped = line.trim_start().trim_start_matches(';');
    if let Some(pos) = stripped.find(';') {
        format!("  {}", &stripped[pos..])
    } else {
        String::new()
    }
}

pub fn parse_quick_settings(raw: &str) -> PhpQuickSettings {
    let mut settings = PhpQuickSettings {
        memory_limit: "128M".to_string(),
        upload_max_filesize: "2M".to_string(),
        post_max_size: "8M".to_string(),
        max_execution_time: "30".to_string(),
        max_input_vars: "1000".to_string(),
        display_errors: "On".to_string(),
        date_timezone: String::new(),
    };

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('[') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.split(';').next().unwrap_or("").trim().trim_matches('"').to_string();
        match key.as_str() {
            "memory_limit" => settings.memory_limit = val,
            "upload_max_filesize" => settings.upload_max_filesize = val,
            "post_max_size" => settings.post_max_size = val,
            "max_execution_time" => settings.max_execution_time = val,
            "max_input_vars" => settings.max_input_vars = val,
            "display_errors" => settings.display_errors = val,
            "date.timezone" => settings.date_timezone = val,
            _ => {}
        }
    }

    settings
}

pub fn upsert_ini_directive(raw: &str, key: &str, value: &str) -> String {
    let line_ending = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let key_lower = key.to_ascii_lowercase();
    let mut lines: Vec<String> = raw.lines().map(String::from).collect();

    let mut active_idx: Option<usize> = None;
    let mut commented_idx: Option<usize> = None;

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let (is_commented, body) = if let Some(rest) = trimmed.strip_prefix(';') {
            (true, rest.trim_start())
        } else {
            (false, trimmed)
        };
        if let Some((k, _)) = body.split_once('=') {
            if k.trim().eq_ignore_ascii_case(&key_lower) {
                if !is_commented {
                    active_idx = Some(idx);
                } else if commented_idx.is_none() {
                    commented_idx = Some(idx);
                }
            }
        }
    }

    let formatted = format!("{key} = {value}");
    if let Some(i) = active_idx {
        lines[i] = formatted;
    } else if let Some(i) = commented_idx {
        lines[i] = formatted;
    } else {
        lines.push(formatted);
    }

    let mut joined = lines.join(line_ending);
    joined.push_str(line_ending);
    joined
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() {
        return None;
    }
    if s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn extension_description(name: &str) -> &'static str {
    match name {
        "bz2" => "Nén / giải nén định dạng Bzip2",
        "com_dotnet" => "Tích hợp COM / .NET trên Windows",
        "curl" => "Gọi HTTP/HTTPS API (cURL)",
        "dba" => "Cơ sở dữ liệu dạng key-value (DBA)",
        "enchant" => "Kiểm tra chính tả (Enchant)",
        "exif" => "Đọc metadata ảnh EXIF (cần mbstring)",
        "ffi" => "Gọi thư viện C/DLL trực tiếp từ PHP",
        "fileinfo" => "Nhận diện MIME type file (bắt buộc cho Laravel)",
        "ftp" => "Kết nối máy chủ FTP / FTPS",
        "gd" => "Xử lý, resize, tạo ảnh PNG/JPG/WebP",
        "gettext" => "Đa ngôn ngữ GNU gettext",
        "gmp" => "Tính toán số nguyên lớn chính xác cao",
        "intl" => "Định dạng tiền tệ, ngày giờ quốc tế (ICU)",
        "ldap" => "Đăng nhập & truy vấn thư mục LDAP/AD",
        "mbstring" => "Xử lý chuỗi Unicode/UTF-8 tiếng Việt",
        "mysqli" => "Driver kết nối MySQL / MariaDB (MySQLi)",
        "odbc" => "Kết nối cơ sở dữ liệu qua ODBC",
        "opcache" => "Zend OPcache — tăng tốc thực thi PHP",
        "openssl" => "Mã hóa SSL/TLS & HTTPS",
        "pdo_firebird" => "PDO driver cho Firebird",
        "pdo_mysql" => "PDO driver cho MySQL / MariaDB (Laravel)",
        "pdo_odbc" => "PDO driver cho ODBC",
        "pdo_pgsql" => "PDO driver cho PostgreSQL",
        "pdo_sqlite" => "PDO driver cho SQLite",
        "pgsql" => "Driver kết nối PostgreSQL native",
        "shmop" => "Bộ nhớ chia sẻ (Shared Memory)",
        "snmp" => "Giám sát mạng SNMP",
        "soap" => "Web Service SOAP client & server",
        "sockets" => "Giao tiếp TCP/UDP socket mức thấp",
        "sodium" => "Mã hóa hiện đại Libsodium",
        "sqlite3" => "Cơ sở dữ liệu SQLite3 nhẹ",
        "sysvshm" => "System V Shared Memory",
        "tidy" => "Dọn dẹp & kiểm tra HTML/XML",
        "xdebug" => "Debug từng dòng & profiler PHP",
        "xsl" => "Chuyển đổi XML với XSLT",
        "zip" => "Đọc/ghi file nén ZIP (Composer, Excel)",
        _ => "PHP Extension",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_extensions_and_preserves_comments() {
        let sample = ";extension=ftp\r\nextension=exif  ; Must be after mbstring\r\nzend_extension=opcache\r\n";
        let out1 = apply_extension_toggle(sample, "ftp", true);
        assert!(out1.contains("extension=ftp\r\n"));

        let out2 = apply_extension_toggle(&out1, "exif", false);
        assert!(out2.contains(";extension=exif  ; Must be after mbstring"));

        let out3 = apply_extension_toggle(&out2, "opcache", false);
        assert!(out3.contains(";zend_extension=opcache"));
    }

    #[test]
    fn upserts_commented_and_active_ini_directives() {
        let sample = "memory_limit = 128M\r\n;date.timezone =\r\n";
        let out = upsert_ini_directive(sample, "memory_limit", "512M");
        let out = upsert_ini_directive(&out, "date.timezone", "Asia/Ho_Chi_Minh");
        assert!(out.contains("memory_limit = 512M"));
        assert!(out.contains("date.timezone = Asia/Ho_Chi_Minh"));
    }
}
