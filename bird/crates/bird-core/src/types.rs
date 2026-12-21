use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PhpVersion {
    #[serde(rename = "8.1")]
    Php81,
    #[serde(rename = "8.2")]
    Php82,
    #[serde(rename = "8.3")]
    Php83,
    #[serde(rename = "8.4")]
    Php84,
    #[serde(rename = "8.5")]
    Php85,
}

impl PhpVersion {
    pub const ALL: [PhpVersion; 5] = [
        PhpVersion::Php81,
        PhpVersion::Php82,
        PhpVersion::Php83,
        PhpVersion::Php84,
        PhpVersion::Php85,
    ];

    pub fn herd_dir_name(self) -> &'static str {
        match self {
            PhpVersion::Php81 => "php81",
            PhpVersion::Php82 => "php82",
            PhpVersion::Php83 => "php83",
            PhpVersion::Php84 => "php84",
            PhpVersion::Php85 => "php85",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PhpVersion::Php81 => "8.1",
            PhpVersion::Php82 => "8.2",
            PhpVersion::Php83 => "8.3",
            PhpVersion::Php84 => "8.4",
            PhpVersion::Php85 => "8.5",
        }
    }

    pub fn base_fastcgi_port(self) -> u16 {
        match self {
            PhpVersion::Php81 => 9110,
            PhpVersion::Php82 => 9120,
            PhpVersion::Php83 => 9130,
            PhpVersion::Php84 => 9140,
            PhpVersion::Php85 => 9150,
        }
    }

    pub fn from_str_loose(s: &str) -> Option<Self> {
        let trimmed = s.trim();
        match trimmed {
            "8.1" | "81" | "php81" => Some(PhpVersion::Php81),
            "8.2" | "82" | "php82" => Some(PhpVersion::Php82),
            "8.3" | "83" | "php83" => Some(PhpVersion::Php83),
            "8.4" | "84" | "php84" => Some(PhpVersion::Php84),
            "8.5" | "85" | "php85" => Some(PhpVersion::Php85),
            _ => None,
        }
    }
}

impl fmt::Display for PhpVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpInstallation {
    pub version: PhpVersion,
    pub php_exe: PathBuf,
    pub php_cgi_exe: PathBuf,
    pub ini_path: Option<PathBuf>,
    pub full_version: String,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameworkKind {
    Laravel,
    Apiato,
    WordPress,
    PhpMyAdmin,
    GenericPhp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiteOrigin {
    HerdLinked,
    ParkedDir,
    Manual,
    SystemBuiltin,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteEntry {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub root_path: PathBuf,
    pub document_root: PathBuf,
    pub php_version: PhpVersion,
    pub framework: FrameworkKind,
    pub origin: SiteOrigin,
    pub composer_php_constraint: Option<String>,
    pub enabled: bool,
    pub in_hosts: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MysqlMode {
    Stopped,
    OwnedByBird,
    AttachedExternal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MysqlStatus {
    pub mode: MysqlMode,
    pub port: u16,
    pub version: Option<String>,
    pub binary_path: Option<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub pid: Option<u32>,
    pub database_count: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpPoolStatus {
    pub version: PhpVersion,
    pub installed: bool,
    pub full_version: String,
    pub running_workers: usize,
    pub target_workers: usize,
    pub base_port: u16,
    pub total_requests: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyStatus {
    pub running: bool,
    pub port: u16,
    pub coexistence_mode: bool,
    pub port_80_owner: Option<String>,
    pub total_requests: u64,
    pub active_requests: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortConflict {
    pub port: u16,
    pub pid: Option<u32>,
    pub process_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpTrace {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub method: String,
    pub host: String,
    pub site_name: String,
    pub path: String,
    pub status: u16,
    pub duration_ms: u64,
    pub bytes: usize,
    pub php_version: Option<PhpVersion>,
    pub is_static: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Info,
    Warn,
    Error,
    Debug,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub source: String,
    pub level: LogLevel,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryPoint {
    pub timestamp: DateTime<Utc>,
    pub cpu_percent: f32,
    pub memory_used_mb: u64,
    pub memory_total_mb: u64,
    pub requests_per_sec: f64,
    pub active_php_workers: usize,
    pub mysql_mode: MysqlMode,
    pub proxy_running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeSnapshot {
    pub proxy: ProxyStatus,
    pub mysql: MysqlStatus,
    pub php_pools: Vec<PhpPoolStatus>,
    pub sites: Vec<SiteEntry>,
    pub park_paths: Vec<PathBuf>,
    pub phpmyadmin_available: bool,
    pub phpmyadmin_standalone: bool,
    pub phpmyadmin_version: Option<String>,
    pub phpmyadmin_path: Option<String>,
    pub phpmyadmin_url: String,
    pub port_conflicts: Vec<PortConflict>,
    pub recent_traces: Vec<HttpTrace>,
    pub recent_logs: Vec<LogEntry>,
    pub telemetry_history: Vec<TelemetryPoint>,
    pub hosts_writable: bool,
    pub default_php: PhpVersion,
    pub global_php: PhpVersion,
    pub global_php_bin_dir: String,
    pub global_php_on_path: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum BirdEvent {
    Snapshot(Box<RuntimeSnapshot>),
    HttpTrace(HttpTrace),
    Telemetry(TelemetryPoint),
    Log(LogEntry),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseSummary {
    pub name: String,
    pub table_count: i64,
    pub size_bytes: i64,
    pub is_system: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableSummary {
    pub name: String,
    pub engine: String,
    pub row_estimate: i64,
    pub size_bytes: i64,
    pub collation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnMeta {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub key: String,
    pub default_value: Option<String>,
    pub extra: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableRowsPage {
    pub database: String,
    pub table: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    pub total_rows: i64,
    pub page: u64,
    pub page_size: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SqlQueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    pub rows_affected: u64,
    pub duration_ms: u64,
    pub is_result_set: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpExtensionItem {
    pub name: String,
    pub dll_file: String,
    pub enabled: bool,
    pub is_zend: bool,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpQuickSettings {
    pub memory_limit: String,
    pub upload_max_filesize: String,
    pub post_max_size: String,
    pub max_execution_time: String,
    pub max_input_vars: String,
    pub display_errors: String,
    pub date_timezone: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhpIniProfile {
    pub version: PhpVersion,
    pub full_version: String,
    pub ini_path: String,
    pub ext_dir: String,
    pub extensions: Vec<PhpExtensionItem>,
    pub settings: PhpQuickSettings,
    pub raw_content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaColumnNode {
    pub name: String,
    pub data_type: String,
    pub is_primary: bool,
    pub is_foreign: bool,
    pub nullable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaTableNode {
    pub name: String,
    pub engine: String,
    pub row_estimate: i64,
    pub size_bytes: i64,
    pub columns: Vec<SchemaColumnNode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SchemaEdgeKind {
    ForeignKey,
    Inferred,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaRelationEdge {
    pub id: String,
    pub from_table: String,
    pub from_column: String,
    pub to_table: String,
    pub to_column: String,
    pub kind: SchemaEdgeKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseSchemaGraph {
    pub database: String,
    pub tables: Vec<SchemaTableNode>,
    pub edges: Vec<SchemaRelationEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SqlTransferResult {
    pub database: String,
    pub file_path: String,
    pub bytes: u64,
    pub duration_ms: u64,
}
