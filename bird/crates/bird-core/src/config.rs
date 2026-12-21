use crate::types::PhpVersion;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualSiteRecord {
    pub name: String,
    pub domain: String,
    pub root_path: PathBuf,
    pub php_version: PhpVersion,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BirdConfig {
    pub proxy_port: u16,
    pub preferred_port_80: bool,
    pub default_php: PhpVersion,
    #[serde(default = "default_global_php")]
    pub global_php: PhpVersion,
    pub phpmyadmin_php: PhpVersion,
    pub php_workers_per_version: usize,
    pub mysql_port: u16,
    pub mysql_user: String,
    pub mysql_password: String,
    pub park_paths: Vec<PathBuf>,
    pub site_php_overrides: BTreeMap<String, PhpVersion>,
    pub disabled_sites: Vec<String>,
    pub manual_sites: Vec<ManualSiteRecord>,
}

impl Default for BirdConfig {
    fn default() -> Self {
        Self {
            proxy_port: 8080,
            preferred_port_80: true,
            default_php: PhpVersion::Php83,
            global_php: PhpVersion::Php83,
            phpmyadmin_php: PhpVersion::Php82,
            php_workers_per_version: 3,
            mysql_port: 3306,
            mysql_user: "root".to_string(),
            mysql_password: String::new(),
            park_paths: Vec::new(),
            site_php_overrides: BTreeMap::new(),
            disabled_sites: Vec::new(),
            manual_sites: Vec::new(),
        }
    }
}

fn default_global_php() -> PhpVersion {
    PhpVersion::Php83
}

pub fn resolve_runtime_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("BIRD_RUNTIME_DIR") {
        let p = PathBuf::from(custom);
        let _ = fs::create_dir_all(&p);
        return p;
    }

    let portable = PathBuf::from(r"E:\stondy\app_PC\bird\runtime");
    if portable.parent().is_some_and(|p| p.exists()) {
        let _ = fs::create_dir_all(&portable);
        return portable;
    }

    let local_app = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let dir = local_app.join("Bird").join("runtime");
    let _ = fs::create_dir_all(&dir);
    dir
}

impl BirdConfig {
    pub fn config_path(runtime_dir: &Path) -> PathBuf {
        runtime_dir.join("bird-config.json")
    }

    pub fn load_or_default(runtime_dir: &Path) -> Self {
        let path = Self::config_path(runtime_dir);
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<Self>(&raw) {
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save(&self, runtime_dir: &Path) -> Result<()> {
        fs::create_dir_all(runtime_dir)?;
        let path = Self::config_path(runtime_dir);
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }
}
