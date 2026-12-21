use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    // Tick-Tick: RAM Kernel (Optimal Fast & Deep)
    pub tick_trim_working_sets: bool,
    pub tick_skip_foreground: bool,
    pub tick_flush_file_cache: bool,
    pub tick_flush_modified: bool,
    pub tick_purge_standby: bool,
    pub tick_flush_registry: bool,
    pub tick_combine_memory: bool,
    pub tick_flush_dns: bool,

    // Tick-Tick: CPU EcoQoS
    pub tick_eco_qos_enabled: bool,
    pub eco_targets: Vec<EcoTarget>,

    // Tick-Tick: Optional Kill / Disk Clean (default false for safety)
    pub tick_kill_zalo: bool,
    pub tick_kill_edge: bool,
    pub tick_wsl_shutdown: bool,
    pub tick_restart_explorer: bool,
    pub tick_clean_temp: bool,
    pub tick_clean_dev_cache: bool,

    // Auto-Guard (thay thế SweepRamWatch) + ProBalance + Smart Auto-Freeze
    pub guard_enabled: bool,
    pub guard_threshold_gb: f64,
    pub guard_interval_sec: u64,
    pub guard_cooldown_sec: u64,
    pub guard_also_eco_qos: bool,
    pub guard_skip_foreground: bool,
    pub probalance_enabled: bool,
    pub auto_foreground_boost: bool,
    pub auto_freeze_enabled: bool,
    pub auto_freeze_idle_min: u64,
    pub auto_freeze_targets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcoTarget {
    pub label: String,
    pub processes: Vec<String>,
    pub enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            tick_trim_working_sets: true,
            tick_skip_foreground: true,
            tick_flush_file_cache: true,
            tick_flush_modified: true,
            tick_purge_standby: true,
            tick_flush_registry: true,
            tick_combine_memory: false, // Tắt mặc định để giựt siêu nhanh <300ms không tăng CPU
            tick_flush_dns: true,

            tick_eco_qos_enabled: true,
            eco_targets: default_eco_targets(),

            tick_kill_zalo: false,
            tick_kill_edge: false,
            tick_wsl_shutdown: false,
            tick_restart_explorer: false,
            tick_clean_temp: false,
            tick_clean_dev_cache: false,

            guard_enabled: true,
            guard_threshold_gb: 15.0,
            guard_interval_sec: 5,
            guard_cooldown_sec: 180,
            guard_also_eco_qos: true,
            guard_skip_foreground: true,
            probalance_enabled: true,
            auto_foreground_boost: true,
            auto_freeze_enabled: true,
            auto_freeze_idle_min: 5,
            auto_freeze_targets: default_auto_freeze_targets(),
        }
    }
}

pub fn default_auto_freeze_targets() -> Vec<String> {
    vec![
        "Postman.exe".into(),
        "CapCut.exe".into(),
        "filezilla.exe".into(),
        "sublime_text.exe".into(),
        "FoxitReader.exe".into(),
        "MySQLWorkbench.exe".into(),
        "Command Manager.exe".into(),
        "DuckDB Prompt Manager.exe".into(),
        "chrome.exe".into(),
    ]
}

impl AppConfig {
    pub fn apply_fast_preset(&mut self) {
        self.tick_trim_working_sets = true;
        self.tick_skip_foreground = true;
        self.tick_flush_file_cache = true;
        self.tick_flush_modified = true;
        self.tick_purge_standby = true;
        self.tick_flush_registry = true;
        self.tick_combine_memory = false;
        self.tick_flush_dns = false;
        self.tick_eco_qos_enabled = true;
        self.tick_kill_zalo = false;
        self.tick_kill_edge = false;
        self.tick_wsl_shutdown = false;
        self.tick_restart_explorer = false;
        self.tick_clean_temp = false;
        self.tick_clean_dev_cache = false;
    }

    pub fn apply_deep_preset(&mut self) {
        self.tick_trim_working_sets = true;
        self.tick_skip_foreground = true;
        self.tick_flush_file_cache = true;
        self.tick_flush_modified = true;
        self.tick_purge_standby = true;
        self.tick_flush_registry = true;
        self.tick_combine_memory = true;
        self.tick_flush_dns = true;
        self.tick_eco_qos_enabled = true;
        self.tick_clean_temp = true;
    }
}

pub fn default_eco_targets() -> Vec<EcoTarget> {
    vec![
        EcoTarget {
            label: "Zalo Desktop".into(),
            processes: vec![
                "Zalo.exe".into(),
                "ZaloCall.exe".into(),
                "ZaloCap.exe".into(),
                "ZaloAttest.exe".into(),
            ],
            enabled: true,
        },
        EcoTarget {
            label: "PowerToys & CmdPal".into(),
            processes: vec![
                "PowerToys.exe".into(),
                "PowerToys.PowerLauncher.exe".into(),
                "PowerToys.MouseWithoutBorders.exe".into(),
                "PowerToys.MouseWithoutBordersHelper.exe".into(),
                "PowerToys.Awake.exe".into(),
                "PowerToys.ColorPickerUI.exe".into(),
                "PowerToys.FancyZones.exe".into(),
                "PowerToys.QuickAccess.exe".into(),
                "Microsoft.CmdPal.UI.exe".into(),
                "Microsoft.CmdPal.Ext.PowerToys.exe".into(),
            ],
            enabled: true,
        },
        EcoTarget {
            label: "Phone Link / CrossDevice".into(),
            processes: vec![
                "PhoneExperienceHost.exe".into(),
                "CrossDeviceService.exe".into(),
                "CrossDeviceResume.exe".into(),
            ],
            enabled: true,
        },
        EcoTarget {
            label: "Edge WebView2 nền".into(),
            processes: vec!["msedgewebview2.exe".into()],
            enabled: true,
        },
        EcoTarget {
            label: "OneDrive & Search Indexer".into(),
            processes: vec![
                "OneDrive.exe".into(),
                "OneDrive.Sync.Service.exe".into(),
                "SearchIndexer.exe".into(),
            ],
            enabled: true,
        },
        EcoTarget {
            label: "Discord, XTU & HP Telemetry".into(),
            processes: vec![
                "Discord.exe".into(),
                "XtuService.exe".into(),
                "TouchpointAnalyticsClientService.exe".into(),
                "HpseuHostLauncher.exe".into(),
            ],
            enabled: true,
        },
    ]
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("rust_cleaner");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn log_path() -> PathBuf {
    data_dir().join("history.log")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    if let Ok(raw) = fs::read_to_string(&path)
        && let Ok(cfg) = serde_json::from_str::<AppConfig>(&raw)
    {
        return cfg;
    }
    AppConfig::default()
}

pub fn save_config(cfg: &AppConfig) {
    let path = config_path();
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, json);
    }
}

pub fn append_log(line: &str) {
    let path = log_path();
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{line}");
    }
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() > 512 * 1024
        && let Ok(content) = fs::read_to_string(&path)
    {
        let keep_from = content.len().saturating_sub(256 * 1024);
        let sliced = match content[keep_from..].find('\n') {
            Some(idx) => &content[keep_from + idx + 1..],
            None => &content[keep_from..],
        };
        let _ = fs::write(&path, sliced);
    }
}

pub fn read_recent_logs(max_lines: usize) -> Vec<String> {
    let path = log_path();
    match fs::read_to_string(path) {
        Ok(content) => {
            let mut lines: Vec<String> = content
                .lines()
                .rev()
                .take(max_lines)
                .map(ToString::to_string)
                .collect();
            lines.reverse();
            lines
        }
        Err(_) => Vec::new(),
    }
}
