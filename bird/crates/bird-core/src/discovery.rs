use crate::config::BirdConfig;
use crate::phpmyadmin::PhpMyAdminLocation;
use crate::types::{FrameworkKind, PhpInstallation, PhpVersion, SiteEntry, SiteOrigin};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct XamppDiscovery {
    pub root: PathBuf,
    pub mysqld_exe: Option<PathBuf>,
    pub mysql_exe: Option<PathBuf>,
    pub mysqladmin_exe: Option<PathBuf>,
    pub mysqldump_exe: Option<PathBuf>,
    pub mysql_data_dir: Option<PathBuf>,
    pub mysql_version: Option<String>,
    pub phpmyadmin_dir: Option<PathBuf>,
    pub database_dirs: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct HerdValetConfig {
    tld: Option<String>,
    paths: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct ComposerJson {
    require: Option<BTreeMap<String, String>>,
}

pub fn herd_config_root() -> Option<PathBuf> {
    let profile = std::env::var("USERPROFILE").ok()?;
    let path = PathBuf::from(profile).join(".config").join("herd");
    path.exists().then_some(path)
}

pub fn discover_php_installations(runtime_dir: &Path) -> BTreeMap<PhpVersion, PhpInstallation> {
    let mut found = BTreeMap::new();

    let bird_php_root = runtime_dir.join("php");
    for ver in PhpVersion::ALL {
        let dir = bird_php_root.join(ver.herd_dir_name());
        let php_exe = dir.join("php.exe");
        let php_cgi_exe = dir.join("php-cgi.exe");
        if php_exe.exists() && php_cgi_exe.exists() {
            let ini_path = dir.join("php.ini");
            let full_version = query_php_version(&php_exe)
                .unwrap_or_else(|| format!("PHP {}", ver.label()));
            found.insert(
                ver,
                PhpInstallation {
                    version: ver,
                    php_exe,
                    php_cgi_exe,
                    ini_path: ini_path.exists().then_some(ini_path),
                    full_version,
                    source: "Bird Standalone".to_string(),
                },
            );
        }
    }

    if let Some(herd_root) = herd_config_root() {
        let bin_root = herd_root.join("bin");
        for ver in PhpVersion::ALL {
            if found.contains_key(&ver) {
                continue;
            }
            let dir = bin_root.join(ver.herd_dir_name());
            let php_exe = dir.join("php.exe");
            let php_cgi_exe = dir.join("php-cgi.exe");
            if php_exe.exists() && php_cgi_exe.exists() {
                let ini_path = dir.join("php.ini");
                let full_version = query_php_version(&php_exe)
                    .unwrap_or_else(|| format!("PHP {}", ver.label()));
                found.insert(
                    ver,
                    PhpInstallation {
                        version: ver,
                        php_exe,
                        php_cgi_exe,
                        ini_path: ini_path.exists().then_some(ini_path),
                        full_version,
                        source: "Laravel Herd (Fallback)".to_string(),
                    },
                );
            }
        }
    }

    found
}

fn query_php_version(php_exe: &Path) -> Option<String> {
    let mut cmd = Command::new(php_exe);
    cmd.arg("-r").arg("echo PHP_VERSION;");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

pub fn discover_xampp() -> Option<XamppDiscovery> {
    let candidates = collect_xampp_candidates();
    let root = candidates
        .iter()
        .find(|p| is_valid_xampp_root(p))
        .cloned()
        .or_else(|| candidates.into_iter().find(|p| p.exists()))?;
    let mysql_bin = root.join("mysql").join("bin");
    let mysqld_exe = mysql_bin.join("mysqld.exe");
    let mysql_exe = mysql_bin.join("mysql.exe");
    let mysqladmin_exe = mysql_bin.join("mysqladmin.exe");
    let mysqldump_exe = mysql_bin.join("mysqldump.exe");
    let data_dir = root.join("mysql").join("data");
    let phpmyadmin_dir = root.join("phpMyAdmin");

    let mysql_version = if mysqld_exe.exists() {
        let mut cmd = Command::new(&mysqld_exe);
        cmd.arg("--version");
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| parse_mysql_version_line(&String::from_utf8_lossy(&o.stdout)))
    } else {
        None
    };

    let mut database_dirs = Vec::new();
    if data_dir.exists() {
        if let Ok(entries) = fs::read_dir(&data_dir) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if !matches!(
                        name.as_str(),
                        "mysql" | "performance_schema" | "information_schema" | "sys"
                    ) {
                        database_dirs.push(name);
                    }
                }
            }
        }
    }
    database_dirs.sort();

    Some(XamppDiscovery {
        root,
        mysqld_exe: mysqld_exe.exists().then_some(mysqld_exe),
        mysql_exe: mysql_exe.exists().then_some(mysql_exe),
        mysqladmin_exe: mysqladmin_exe.exists().then_some(mysqladmin_exe),
        mysqldump_exe: mysqldump_exe.exists().then_some(mysqldump_exe),
        mysql_data_dir: data_dir.exists().then_some(data_dir),
        mysql_version,
        phpmyadmin_dir: phpmyadmin_dir
            .join("index.php")
            .exists()
            .then_some(phpmyadmin_dir),
        database_dirs,
    })
}

fn is_valid_xampp_root(root: &Path) -> bool {
    root.join("mysql").join("bin").join("mysqld.exe").exists()
        || root.join("phpMyAdmin").join("index.php").exists()
}

fn collect_xampp_candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        let key = p.to_string_lossy().to_ascii_lowercase();
        if seen.insert(key) {
            list.push(p);
        }
    };

    if let Ok(custom) = std::env::var("BIRD_XAMPP_ROOT") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            push(PathBuf::from(trimmed));
        }
    }

    #[cfg(windows)]
    {
        for root in discover_xampp_roots_from_registry() {
            push(root);
        }
    }

    push(PathBuf::from(r"C:\xampp"));
    push(PathBuf::from(r"D:\xampp"));
    push(PathBuf::from(r"E:\xampp"));

    if let Ok(profile) = std::env::var("USERPROFILE") {
        push(PathBuf::from(profile).join("Downloads").join("xampp"));
    }

    list
}

#[cfg(windows)]
fn discover_xampp_roots_from_registry() -> Vec<PathBuf> {
    use winreg::{RegKey, enums::*};

    let mut roots = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

    if let Ok(xampp_key) = hklm.open_subkey_with_flags(r"SOFTWARE\xampp", KEY_READ) {
        if let Ok(dir) = xampp_key.get_value::<String, _>("Install_Dir") {
            let trimmed = dir.trim();
            if !trimmed.is_empty() {
                roots.push(PathBuf::from(trimmed));
            }
        }
    }

    for svc in ["mysql", "Apache2.4"] {
        let subkey = format!(r"SYSTEM\CurrentControlSet\Services\{svc}");
        if let Ok(key) = hklm.open_subkey_with_flags(&subkey, KEY_READ) {
            if let Ok(image_path) = key.get_value::<String, _>("ImagePath") {
                if let Some(root) = xampp_root_from_service_image(&image_path) {
                    roots.push(root);
                }
            }
        }
    }

    roots
}

fn xampp_root_from_service_image(image_path: &str) -> Option<PathBuf> {
    let trimmed = image_path.trim();
    let exe_str = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        trimmed.split_whitespace().next()?
    };
    let exe_path = Path::new(exe_str);
    // e.g. D:\hieubkav\downloads\xampp\mysql\bin\mysqld.exe -> 3 parents up
    let bin_dir = exe_path.parent()?;
    let comp_dir = bin_dir.parent()?;
    let comp_name = comp_dir.file_name()?.to_string_lossy().to_ascii_lowercase();
    if comp_name == "mysql" || comp_name == "apache" {
        return comp_dir.parent().map(Path::to_path_buf);
    }
    None
}

fn parse_mysql_version_line(raw: &str) -> String {
    if let Some(pos) = raw.find("Ver ") {
        let after = &raw[pos + 4..];
        let token = after.split_whitespace().next().unwrap_or(after).trim();
        return token.to_string();
    }
    raw.trim().to_string()
}

pub fn discover_herd_park_paths() -> (String, Vec<PathBuf>) {
    let mut tld = "test".to_string();
    let mut paths = Vec::new();

    if let Some(herd_root) = herd_config_root() {
        let valet_cfg = herd_root.join("config").join("valet").join("config.json");
        if let Ok(raw) = fs::read_to_string(valet_cfg) {
            if let Ok(parsed) = serde_json::from_str::<HerdValetConfig>(&raw) {
                if let Some(t) = parsed.tld {
                    if !t.trim().is_empty() {
                        tld = t.trim().to_string();
                    }
                }
                if let Some(list) = parsed.paths {
                    for p in list {
                        let pb = PathBuf::from(&p);
                        let lower = p.to_ascii_lowercase();
                        if pb.exists() && !lower.ends_with(r"valet\sites") {
                            paths.push(pb);
                        }
                    }
                }
            }
        }
    }

    (tld, paths)
}

pub fn detect_framework_and_docroot(root: &Path) -> (FrameworkKind, PathBuf) {
    let public_index = root.join("public").join("index.php");
    if root.join("app").join("Containers").exists() && public_index.exists() {
        return (FrameworkKind::Apiato, root.join("public"));
    }
    if root.join("artisan").exists() && public_index.exists() {
        return (FrameworkKind::Laravel, root.join("public"));
    }
    if root.join("wp-config.php").exists() || root.join("wp-settings.php").exists() {
        return (FrameworkKind::WordPress, root.to_path_buf());
    }
    if root.join("libraries").exists() && root.join("index.php").exists() && root.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("phpMyAdmin")) {
        return (FrameworkKind::PhpMyAdmin, root.to_path_buf());
    }
    if public_index.exists() {
        return (FrameworkKind::GenericPhp, root.join("public"));
    }
    (FrameworkKind::GenericPhp, root.to_path_buf())
}

pub fn read_composer_php_constraint(root: &Path) -> Option<String> {
    let composer = root.join("composer.json");
    let raw = fs::read_to_string(composer).ok()?;
    let parsed: ComposerJson = serde_json::from_str(&raw).ok()?;
    parsed.require?.get("php").cloned()
}

pub fn infer_php_version_from_constraint(
    constraint: Option<&str>,
    available: &BTreeMap<PhpVersion, PhpInstallation>,
    fallback: PhpVersion,
) -> PhpVersion {
    if let Some(c) = constraint {
        for candidate in [
            PhpVersion::Php84,
            PhpVersion::Php83,
            PhpVersion::Php82,
            PhpVersion::Php81,
            PhpVersion::Php85,
        ] {
            if c.contains(candidate.label()) && available.contains_key(&candidate) {
                return candidate;
            }
        }
    }
    if available.contains_key(&fallback) {
        return fallback;
    }
    available.keys().next().copied().unwrap_or(fallback)
}

pub fn is_valid_web_project(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    dir.join("artisan").exists()
        || dir.join("composer.json").exists()
        || dir.join("public").join("index.php").exists()
        || dir.join("index.php").exists()
        || dir.join("index.html").exists()
}

pub fn discover_sites(
    config: &BirdConfig,
    available_php: &BTreeMap<PhpVersion, PhpInstallation>,
    phpmyadmin: Option<&PhpMyAdminLocation>,
    hosts_domains: &HashSet<String>,
) -> (Vec<SiteEntry>, Vec<PathBuf>) {
    let (tld, herd_park_paths) = discover_herd_park_paths();
    let mut all_park_paths = Vec::new();
    let mut seen_park = HashSet::new();

    for p in herd_park_paths.into_iter().chain(config.park_paths.iter().cloned()) {
        let norm = p.to_string_lossy().to_ascii_lowercase();
        if p.exists() && seen_park.insert(norm) {
            all_park_paths.push(p);
        }
    }

    let mut sites_by_domain: BTreeMap<String, SiteEntry> = BTreeMap::new();
    let disabled: HashSet<String> = config
        .disabled_sites
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    if let Some(herd_root) = herd_config_root() {
        let linked_dir = herd_root.join("config").join("valet").join("Sites");
        if let Ok(entries) = fs::read_dir(linked_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let target = fs::read_link(entry.path()).unwrap_or_else(|_| entry.path());
                if !target.exists() {
                    continue;
                }
                let domain = format!("{}.{}", name.to_ascii_lowercase(), tld);
                let (framework, docroot) = detect_framework_and_docroot(&target);
                let constraint = read_composer_php_constraint(&target);
                let php_version = config
                    .site_php_overrides
                    .get(&domain)
                    .copied()
                    .unwrap_or_else(|| {
                        infer_php_version_from_constraint(
                            constraint.as_deref(),
                            available_php,
                            config.default_php,
                        )
                    });
                sites_by_domain.insert(
                    domain.clone(),
                    SiteEntry {
                        id: domain.clone(),
                        name,
                        in_hosts: hosts_domains.contains(&domain),
                        enabled: !disabled.contains(&domain),
                        domain,
                        root_path: target,
                        document_root: docroot,
                        php_version,
                        framework,
                        origin: SiteOrigin::HerdLinked,
                        composer_php_constraint: constraint,
                    },
                );
            }
        }
    }

    for park in &all_park_paths {
        if let Ok(entries) = fs::read_dir(park) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !is_valid_web_project(&path) {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                let slug = sanitize_domain_label(&name);
                let domain = format!("{slug}.{tld}");
                if sites_by_domain.contains_key(&domain) {
                    continue;
                }
                let (framework, docroot) = detect_framework_and_docroot(&path);
                let constraint = read_composer_php_constraint(&path);
                let php_version = config
                    .site_php_overrides
                    .get(&domain)
                    .copied()
                    .unwrap_or_else(|| {
                        infer_php_version_from_constraint(
                            constraint.as_deref(),
                            available_php,
                            config.default_php,
                        )
                    });
                sites_by_domain.insert(
                    domain.clone(),
                    SiteEntry {
                        id: domain.clone(),
                        name,
                        in_hosts: hosts_domains.contains(&domain),
                        enabled: !disabled.contains(&domain),
                        domain,
                        root_path: path,
                        document_root: docroot,
                        php_version,
                        framework,
                        origin: SiteOrigin::ParkedDir,
                        composer_php_constraint: constraint,
                    },
                );
            }
        }
    }

    for manual in &config.manual_sites {
        if !manual.root_path.exists() {
            continue;
        }
        let domain = manual.domain.to_ascii_lowercase();
        let (framework, docroot) = detect_framework_and_docroot(&manual.root_path);
        let constraint = read_composer_php_constraint(&manual.root_path);
        let php_version = config
            .site_php_overrides
            .get(&domain)
            .copied()
            .unwrap_or(manual.php_version);
        sites_by_domain.insert(
            domain.clone(),
            SiteEntry {
                id: domain.clone(),
                name: manual.name.clone(),
                in_hosts: hosts_domains.contains(&domain),
                enabled: !disabled.contains(&domain),
                domain,
                root_path: manual.root_path.clone(),
                document_root: docroot,
                php_version,
                framework,
                origin: SiteOrigin::Manual,
                composer_php_constraint: constraint,
            },
        );
    }

    if let Some(pma) = phpmyadmin {
        let domain = format!("phpmyadmin.bird.{tld}");
        let preferred_php = config
            .site_php_overrides
            .get(&domain)
            .copied()
            .unwrap_or(config.phpmyadmin_php);
        let php_version = if available_php.contains_key(&preferred_php) {
            preferred_php
        } else if available_php.contains_key(&config.default_php) {
            config.default_php
        } else {
            available_php
                .keys()
                .next_back()
                .copied()
                .unwrap_or(preferred_php)
        };
        let name = if pma.standalone {
            match &pma.version {
                Some(v) => format!("phpMyAdmin {v} (Bird Standalone)"),
                None => "phpMyAdmin (Bird Standalone)".to_string(),
            }
        } else {
            "phpMyAdmin (XAMPP Fallback)".to_string()
        };
        sites_by_domain.insert(
            domain.clone(),
            SiteEntry {
                id: domain.clone(),
                name,
                in_hosts: hosts_domains.contains(&domain),
                enabled: true,
                domain,
                root_path: pma.path.clone(),
                document_root: pma.path.clone(),
                php_version,
                framework: FrameworkKind::PhpMyAdmin,
                origin: SiteOrigin::SystemBuiltin,
                composer_php_constraint: None,
            },
        );
    }

    (sites_by_domain.into_values().collect(), all_park_paths)
}

pub fn sanitize_domain_label(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mariadb_version_line() {
        let sample = "C:\\xampp\\mysql\\bin\\mysqld.exe  Ver 10.4.32-MariaDB for Win64 on AMD64";
        assert_eq!(parse_mysql_version_line(sample), "10.4.32-MariaDB");
    }

    #[test]
    fn sanitizes_domain_labels_cleanly() {
        assert_eq!(sanitize_domain_label("Project Fanpage"), "project-fanpage");
        assert_eq!(sanitize_domain_label("superdong-be"), "superdong-be");
    }

    #[test]
    fn extracts_xampp_root_from_service_image_paths() {
        assert_eq!(
            xampp_root_from_service_image(
                r"D:\hieubkav\downloads\xampp\mysql\bin\mysqld.exe --defaults-file=d:\hieubkav\downloads\xampp\mysql\bin\my.ini mysql"
            ),
            Some(PathBuf::from(r"D:\hieubkav\downloads\xampp"))
        );
        assert_eq!(
            xampp_root_from_service_image(
                r#""D:\hieubkav\downloads\xampp\apache\bin\httpd.exe" -k runservice"#
            ),
            Some(PathBuf::from(r"D:\hieubkav\downloads\xampp"))
        );
    }
}
