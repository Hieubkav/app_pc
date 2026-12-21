use crate::cli_shim::{
    bird_bin_dir, ensure_bird_bin_on_user_path, is_bin_dir_on_user_path, sync_php_shims,
};
use crate::config::{BirdConfig, ManualSiteRecord, resolve_runtime_dir};
use crate::discovery::{
    XamppDiscovery, discover_php_installations, discover_sites, discover_xampp,
    sanitize_domain_label,
};
use crate::hosts::{check_hosts_writable, read_mapped_domains, sync_bird_hosts, windows_hosts_path};
use crate::mysql::{MysqlGuardian, is_tcp_open};
use crate::php_ini::{
    read_php_ini_profile, save_raw_ini_file, toggle_extension_in_file,
    update_quick_settings_in_file,
};
use crate::php_pool::PhpPoolManager;
use crate::phpmyadmin::{
    ensure_standalone_config, install_standalone_phpmyadmin, resolve_phpmyadmin,
};
use crate::proxy::{LogCallback, ProxyHandle, TraceCallback, start_http_proxy};
use crate::types::{
    BirdEvent, ColumnMeta, DatabaseSchemaGraph, DatabaseSummary, HttpTrace, LogEntry, LogLevel,
    PhpIniProfile, PhpInstallation, PhpQuickSettings, PhpVersion, PortConflict, ProxyStatus,
    RuntimeSnapshot, SiteEntry, SqlQueryResult, SqlTransferResult, TableRowsPage, TableSummary,
    TelemetryPoint,
};
use anyhow::{Result, anyhow};
use chrono::Utc;
use parking_lot::{Mutex, RwLock};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use sysinfo::{ProcessesToUpdate, System};
use tokio::sync::broadcast;
use uuid::Uuid;

const MAX_TRACES: usize = 200;
const MAX_LOGS: usize = 300;
const MAX_TELEMETRY: usize = 60;

pub struct BirdEngine {
    runtime_dir: PathBuf,
    config: RwLock<BirdConfig>,
    xampp: Option<XamppDiscovery>,
    php_installs: BTreeMap<PhpVersion, PhpInstallation>,
    php_pools: Arc<PhpPoolManager>,
    mysql: Arc<MysqlGuardian>,
    sites: Arc<RwLock<Vec<SiteEntry>>>,
    park_paths: RwLock<Vec<PathBuf>>,
    proxy_handle: Mutex<Option<ProxyHandle>>,
    port_conflicts: RwLock<Vec<PortConflict>>,
    hosts_writable: AtomicBool,
    global_php_on_path: AtomicBool,
    total_requests: Arc<AtomicU64>,
    active_requests: Arc<AtomicU64>,
    traces: Arc<Mutex<VecDeque<HttpTrace>>>,
    logs: Arc<Mutex<VecDeque<LogEntry>>>,
    telemetry: Arc<Mutex<VecDeque<TelemetryPoint>>>,
    events_tx: broadcast::Sender<BirdEvent>,
}

impl BirdEngine {
    pub fn init() -> Arc<Self> {
        let runtime_dir = resolve_runtime_dir();
        let config = BirdConfig::load_or_default(&runtime_dir);
        let php_installs = discover_php_installations(&runtime_dir);
        let xampp = discover_xampp();

        let _ = sync_php_shims(&runtime_dir, &php_installs, config.global_php);

        let (events_tx, _) = broadcast::channel(512);
        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_LOGS)));
        let traces = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_TRACES)));
        let telemetry = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_TELEMETRY)));

        let log_tx = events_tx.clone();
        let log_store = Arc::clone(&logs);
        let on_log: Arc<dyn Fn(&str, LogLevel, String) + Send + Sync> =
            Arc::new(move |source, level, message| {
                let entry = LogEntry {
                    id: Uuid::new_v4().to_string(),
                    timestamp: Utc::now(),
                    source: source.to_string(),
                    level,
                    message,
                };
                {
                    let mut guard = log_store.lock();
                    if guard.len() >= MAX_LOGS {
                        guard.pop_front();
                    }
                    guard.push_back(entry.clone());
                }
                let _ = log_tx.send(BirdEvent::Log(entry));
            });

        let _ = ensure_standalone_config(
            &runtime_dir,
            config.mysql_port,
            &config.mysql_user,
            &config.mysql_password,
        );
        let pma_loc = resolve_phpmyadmin(&runtime_dir, xampp.as_ref());
        let hosts_domains = read_mapped_domains(&windows_hosts_path());
        let (sites_vec, park_paths_vec) =
            discover_sites(&config, &php_installs, pma_loc.as_ref(), &hosts_domains);

        let php_pools = Arc::new(PhpPoolManager::new(
            php_installs.clone(),
            config.php_workers_per_version,
        ));
        let mysql = Arc::new(MysqlGuardian::new(
            runtime_dir.clone(),
            config.mysql_port,
            config.mysql_user.clone(),
            config.mysql_password.clone(),
            xampp.clone(),
            Arc::clone(&on_log),
        ));

        let bin_dir = bird_bin_dir(&runtime_dir);
        let on_path = is_bin_dir_on_user_path(&bin_dir);
        let hosts_ok = check_hosts_writable(&windows_hosts_path());

        let engine = Arc::new(Self {
            runtime_dir,
            config: RwLock::new(config),
            xampp,
            php_installs,
            php_pools,
            mysql,
            sites: Arc::new(RwLock::new(sites_vec)),
            park_paths: RwLock::new(park_paths_vec),
            proxy_handle: Mutex::new(None),
            port_conflicts: RwLock::new(Vec::new()),
            hosts_writable: AtomicBool::new(hosts_ok),
            global_php_on_path: AtomicBool::new(on_path),
            total_requests: Arc::new(AtomicU64::new(0)),
            active_requests: Arc::new(AtomicU64::new(0)),
            traces,
            logs,
            telemetry,
            events_tx,
        });

        engine.push_log(
            "core",
            LogLevel::Info,
            format!(
                "Bird Core khởi tạo xong: {} bản PHP, {} sites, XAMPP MariaDB: {}.",
                engine.php_pools.installed_versions().len(),
                engine.sites.read().len(),
                engine
                    .xampp
                    .as_ref()
                    .and_then(|x| x.mysql_version.clone())
                    .unwrap_or_else(|| "Không tìm thấy".to_string())
            ),
        );

        engine
    }

    pub fn spawn_telemetry_loop(self: &Arc<Self>) {
        let engine = Arc::clone(self);
        tokio::spawn(async move {
            let mut sys = System::new_all();
            let mut last_total_req = engine.total_requests.load(Ordering::Relaxed);
            let mut interval = tokio::time::interval(Duration::from_secs(1));
            let mut tick_count: u64 = 0;

            loop {
                interval.tick().await;
                tick_count = tick_count.wrapping_add(1);
                sys.refresh_cpu_usage();
                sys.refresh_memory();

                let now_req = engine.total_requests.load(Ordering::Relaxed);
                let rps = now_req.saturating_sub(last_total_req) as f64;
                last_total_req = now_req;

                let cpu = sys.global_cpu_usage();
                let mem_used_mb = sys.used_memory() / (1024 * 1024);
                let mem_total_mb = sys.total_memory() / (1024 * 1024);
                let active_php_workers = engine.php_pools.total_running_workers();
                let mysql_mode = engine.mysql.refresh_status().mode;
                let proxy_port = engine
                    .proxy_handle
                    .lock()
                    .as_ref()
                    .filter(|h| h.is_alive())
                    .map(|h| h.port);
                let proxy_running = proxy_port.is_some();

                if tick_count % 3 == 1 {
                    let conflicts = detect_port_conflicts(proxy_port);
                    *engine.port_conflicts.write() = conflicts;
                }

                let point = TelemetryPoint {
                    timestamp: Utc::now(),
                    cpu_percent: (cpu * 10.0).round() / 10.0,
                    memory_used_mb: mem_used_mb,
                    memory_total_mb: mem_total_mb,
                    requests_per_sec: rps,
                    active_php_workers,
                    mysql_mode,
                    proxy_running,
                };

                {
                    let mut guard = engine.telemetry.lock();
                    if guard.len() >= MAX_TELEMETRY {
                        guard.pop_front();
                    }
                    guard.push_back(point.clone());
                }
                let _ = engine.events_tx.send(BirdEvent::Telemetry(point));
            }
        });
    }

    pub fn subscribe(&self) -> broadcast::Receiver<BirdEvent> {
        self.events_tx.subscribe()
    }

    pub fn push_log(&self, source: &str, level: LogLevel, message: String) {
        let entry = LogEntry {
            id: Uuid::new_v4().to_string(),
            timestamp: Utc::now(),
            source: source.to_string(),
            level,
            message,
        };
        {
            let mut guard = self.logs.lock();
            if guard.len() >= MAX_LOGS {
                guard.pop_front();
            }
            guard.push_back(entry.clone());
        }
        let _ = self.events_tx.send(BirdEvent::Log(entry));
    }

    pub fn emit_snapshot(&self) {
        let _ = self
            .events_tx
            .send(BirdEvent::Snapshot(Box::new(self.snapshot())));
    }

    pub fn snapshot(&self) -> RuntimeSnapshot {
        let cfg = self.config.read().clone();
        let proxy_guard = self.proxy_handle.lock();
        let live_port = proxy_guard
            .as_ref()
            .filter(|h| h.is_alive())
            .map(|h| h.port);
        let proxy_running = live_port.is_some();
        let active_port = live_port.unwrap_or(cfg.proxy_port);
        drop(proxy_guard);

        let port_conflicts = self.port_conflicts.read().clone();
        let port_80_owner = port_conflicts
            .iter()
            .find(|c| c.port == 80)
            .map(|c| c.process_name.clone());

        let pma_loc = resolve_phpmyadmin(&self.runtime_dir, self.xampp.as_ref());
        let phpmyadmin_available = pma_loc.is_some();
        let phpmyadmin_standalone = pma_loc.as_ref().is_some_and(|p| p.standalone);
        let phpmyadmin_version = pma_loc.as_ref().and_then(|p| p.version.clone());
        let phpmyadmin_path = pma_loc
            .as_ref()
            .map(|p| p.path.to_string_lossy().to_string());
        let phpmyadmin_url = if active_port == 80 {
            "http://127.0.0.1/phpmyadmin/".to_string()
        } else {
            format!("http://127.0.0.1:{active_port}/phpmyadmin/")
        };

        RuntimeSnapshot {
            proxy: ProxyStatus {
                running: proxy_running,
                port: active_port,
                coexistence_mode: active_port != 80,
                port_80_owner,
                total_requests: self.total_requests.load(Ordering::Relaxed),
                active_requests: self.active_requests.load(Ordering::Relaxed),
            },
            mysql: self.mysql.refresh_status(),
            php_pools: self.php_pools.statuses(),
            sites: self.sites.read().clone(),
            park_paths: self.park_paths.read().clone(),
            phpmyadmin_available,
            phpmyadmin_standalone,
            phpmyadmin_version,
            phpmyadmin_path,
            phpmyadmin_url,
            port_conflicts,
            recent_traces: self.traces.lock().iter().cloned().collect(),
            recent_logs: self.logs.lock().iter().cloned().collect(),
            telemetry_history: self.telemetry.lock().iter().cloned().collect(),
            hosts_writable: self.hosts_writable.load(Ordering::Relaxed),
            default_php: cfg.default_php,
            global_php: cfg.global_php,
            global_php_bin_dir: bird_bin_dir(&self.runtime_dir)
                .to_string_lossy()
                .to_string(),
            global_php_on_path: self.global_php_on_path.load(Ordering::Relaxed),
        }
    }

    pub fn set_global_php(&self, version: PhpVersion) -> Result<RuntimeSnapshot> {
        let bin_dir = sync_php_shims(&self.runtime_dir, &self.php_installs, version)?;
        match ensure_bird_bin_on_user_path(&bin_dir) {
            Ok(_) => self.global_php_on_path.store(true, Ordering::Relaxed),
            Err(err) => {
                self.push_log(
                    "cli",
                    LogLevel::Warn,
                    format!("Đã cập nhật shim PHP {version} nhưng chưa ghi được User PATH: {err}"),
                );
            }
        }
        {
            let mut cfg = self.config.write();
            cfg.global_php = version;
            cfg.default_php = version;
            cfg.save(&self.runtime_dir)?;
        }
        self.push_log(
            "cli",
            LogLevel::Info,
            format!("Đã đặt Current PHP toàn máy (php -v) → PHP {version}"),
        );
        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub async fn start_proxy(&self, requested_port: Option<u16>) -> Result<RuntimeSnapshot> {
        let existing_port = self
            .proxy_handle
            .lock()
            .as_ref()
            .filter(|h| h.is_alive())
            .map(|h| h.port);

        // If already running on the exact requested port (or any port when requested_port is None), keep it alive!
        if let Some(cur_port) = existing_port {
            if requested_port.is_none() || requested_port == Some(cur_port) {
                let snap = self.snapshot();
                self.emit_snapshot();
                return Ok(snap);
            }
        }

        let candidates: Vec<u16> = match requested_port {
            Some(p) => vec![p],
            None => {
                let preferred_80 = self.config.read().preferred_port_80;
                if preferred_80 {
                    vec![80, 8080, 8081, 8082, 8888]
                } else {
                    vec![8080, 8081, 8082, 8888, 80]
                }
            }
        };

        let traces_store = Arc::clone(&self.traces);
        let events_tx = self.events_tx.clone();
        let on_trace: TraceCallback = Arc::new(move |trace: HttpTrace| {
            {
                let mut guard = traces_store.lock();
                if guard.len() >= MAX_TRACES {
                    guard.pop_front();
                }
                guard.push_back(trace.clone());
            }
            let _ = events_tx.send(BirdEvent::HttpTrace(trace));
        });

        let log_store = Arc::clone(&self.logs);
        let log_tx = self.events_tx.clone();
        let on_log: LogCallback = Arc::new(move |source: &str, level: LogLevel, message: String| {
            let entry = LogEntry {
                id: Uuid::new_v4().to_string(),
                timestamp: Utc::now(),
                source: source.to_string(),
                level,
                message,
            };
            {
                let mut guard = log_store.lock();
                if guard.len() >= MAX_LOGS {
                    guard.pop_front();
                }
                guard.push_back(entry.clone());
            }
            let _ = log_tx.send(BirdEvent::Log(entry));
        });

        // Try binding the new port FIRST without killing an existing working proxy!
        let mut bound_handle = None;
        let mut last_err = None;
        for &port in &candidates {
            if requested_port.is_none() && is_tcp_open(port) {
                continue;
            }
            match start_http_proxy(
                port,
                Arc::clone(&self.sites),
                Arc::clone(&self.php_pools),
                Arc::clone(&self.total_requests),
                Arc::clone(&self.active_requests),
                Arc::clone(&on_trace),
                Arc::clone(&on_log),
            )
            .await
            {
                Ok(h) => {
                    if requested_port.is_none() && candidates.first() == Some(&80) && port != 80 {
                        self.push_log(
                            "proxy",
                            LogLevel::Warn,
                            format!("Cổng 80 đang bận. Bird tự chuyển sang cổng dự phòng {port}."),
                        );
                    }
                    bound_handle = Some(h);
                    break;
                }
                Err(err) => {
                    last_err = Some(err);
                }
            }
        }

        let Some(handle) = bound_handle else {
            self.emit_snapshot();
            return Err(last_err.unwrap_or_else(|| {
                anyhow!("Không tìm được cổng HTTP khả dụng để khởi chạy Bird Proxy.")
            }));
        };

        // Only stop the previous proxy AFTER the new one is safely bound
        let bound_port = handle.port;
        let old = self.proxy_handle.lock().replace(handle);
        if let Some(old_handle) = old {
            old_handle.stop();
        }
        {
            let mut cfg = self.config.write();
            cfg.proxy_port = bound_port;
            let _ = cfg.save(&self.runtime_dir);
        }

        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub fn stop_proxy(&self) -> RuntimeSnapshot {
        if let Some(old) = self.proxy_handle.lock().take() {
            old.stop();
        }
        let snap = self.snapshot();
        self.emit_snapshot();
        snap
    }

    pub fn warm_php(&self, version: PhpVersion) -> Result<RuntimeSnapshot> {
        let count = self.php_pools.warm_version(version)?;
        self.push_log(
            "php",
            LogLevel::Info,
            format!("Đã khởi động {count} worker cho PHP {version}"),
        );
        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub fn stop_php(&self, version: PhpVersion) -> RuntimeSnapshot {
        self.php_pools.stop_version(version);
        self.push_log("php", LogLevel::Info, format!("Đã dừng pool PHP {version}"));
        let snap = self.snapshot();
        self.emit_snapshot();
        snap
    }

    pub fn set_site_php(&self, site_id: &str, version: PhpVersion) -> Result<RuntimeSnapshot> {
        {
            let mut sites = self.sites.write();
            let site = sites
                .iter_mut()
                .find(|s| s.id == site_id || s.domain.eq_ignore_ascii_case(site_id))
                .ok_or_else(|| anyhow!("Không tìm thấy site '{site_id}'"))?;
            site.php_version = version;
        }
        {
            let mut cfg = self.config.write();
            cfg.site_php_overrides.insert(site_id.to_ascii_lowercase(), version);
            cfg.save(&self.runtime_dir)?;
        }
        self.push_log(
            "sites",
            LogLevel::Info,
            format!("Đã chuyển site '{site_id}' sang PHP {version} (áp dụng tức thì)"),
        );
        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub fn toggle_site(&self, site_id: &str, enabled: bool) -> Result<RuntimeSnapshot> {
        {
            let mut sites = self.sites.write();
            let site = sites
                .iter_mut()
                .find(|s| s.id == site_id)
                .ok_or_else(|| anyhow!("Không tìm thấy site '{site_id}'"))?;
            site.enabled = enabled;
        }
        {
            let mut cfg = self.config.write();
            let key = site_id.to_ascii_lowercase();
            cfg.disabled_sites.retain(|x| !x.eq_ignore_ascii_case(&key));
            if !enabled {
                cfg.disabled_sites.push(key);
            }
            cfg.save(&self.runtime_dir)?;
        }
        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub fn add_park_path(&self, path: PathBuf) -> Result<RuntimeSnapshot> {
        if !path.is_dir() {
            return Err(anyhow!("Thư mục không tồn tại: {}", path.display()));
        }
        {
            let mut cfg = self.config.write();
            if !cfg
                .park_paths
                .iter()
                .any(|p| p.to_string_lossy().eq_ignore_ascii_case(&path.to_string_lossy()))
            {
                cfg.park_paths.push(path.clone());
                cfg.save(&self.runtime_dir)?;
            }
        }
        self.rescan_sites();
        self.push_log(
            "sites",
            LogLevel::Info,
            format!("Đã thêm thư mục park: {}", path.display()),
        );
        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub fn add_manual_site(
        &self,
        name: String,
        root_path: PathBuf,
        php_version: PhpVersion,
    ) -> Result<RuntimeSnapshot> {
        if !root_path.is_dir() {
            return Err(anyhow!("Thư mục project không tồn tại: {}", root_path.display()));
        }
        let slug = sanitize_domain_label(&name);
        if slug.is_empty() {
            return Err(anyhow!("Tên site không hợp lệ"));
        }
        let domain = if slug.ends_with(".test") {
            slug
        } else {
            format!("{slug}.test")
        };
        {
            let mut cfg = self.config.write();
            cfg.manual_sites
                .retain(|m| !m.domain.eq_ignore_ascii_case(&domain));
            cfg.manual_sites.push(ManualSiteRecord {
                name: name.clone(),
                domain: domain.clone(),
                root_path,
                php_version,
            });
            cfg.save(&self.runtime_dir)?;
        }
        self.rescan_sites();
        self.push_log(
            "sites",
            LogLevel::Info,
            format!("Đã link site '{domain}' dùng PHP {php_version}"),
        );
        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub fn rescan_sites(&self) -> RuntimeSnapshot {
        let cfg = self.config.read().clone();
        let php_installs = discover_php_installations(&self.runtime_dir);
        let pma_loc = resolve_phpmyadmin(&self.runtime_dir, self.xampp.as_ref());
        let hosts_domains = read_mapped_domains(&windows_hosts_path());
        let (sites_vec, park_paths_vec) =
            discover_sites(&cfg, &php_installs, pma_loc.as_ref(), &hosts_domains);
        *self.sites.write() = sites_vec;
        *self.park_paths.write() = park_paths_vec;
        let snap = self.snapshot();
        self.emit_snapshot();
        snap
    }

    pub fn install_standalone_phpmyadmin(&self) -> Result<RuntimeSnapshot> {
        let cfg = self.config.read().clone();
        self.push_log(
            "phpmyadmin",
            LogLevel::Info,
            "Đang tải và cài đặt phpMyAdmin độc lập cho Bird...".to_string(),
        );
        let loc = install_standalone_phpmyadmin(
            &self.runtime_dir,
            cfg.mysql_port,
            &cfg.mysql_user,
            &cfg.mysql_password,
        )?;
        self.push_log(
            "phpmyadmin",
            LogLevel::Info,
            format!(
                "Đã cài đặt phpMyAdmin {} độc lập tại {}",
                loc.version.as_deref().unwrap_or("latest"),
                loc.path.display()
            ),
        );
        Ok(self.rescan_sites())
    }

    pub fn sync_hosts(&self) -> Result<(usize, RuntimeSnapshot)> {
        let domains: Vec<String> = self
            .sites
            .read()
            .iter()
            .filter(|s| s.enabled)
            .map(|s| s.domain.clone())
            .collect();
        let count = sync_bird_hosts(&windows_hosts_path(), &domains)?;
        self.push_log(
            "hosts",
            LogLevel::Info,
            format!("Đã đồng bộ {count} domain .test vào block riêng của Bird trong file hosts."),
        );
        let snap = self.rescan_sites();
        Ok((count, snap))
    }

    pub fn start_mysql(&self) -> Result<RuntimeSnapshot> {
        self.mysql.start()?;
        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub fn stop_mysql(&self) -> Result<RuntimeSnapshot> {
        self.mysql.stop()?;
        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub async fn start_all(&self) -> Result<RuntimeSnapshot> {
        self.start_proxy(None).await?;

        let mysql = Arc::clone(&self.mysql);
        let mysql_res = tokio::task::spawn_blocking(move || mysql.start()).await;
        if let Ok(Err(err)) = mysql_res {
            self.push_log(
                "mysql",
                LogLevel::Warn,
                format!("Không thể tự bật MariaDB: {err}"),
            );
        }

        let mut versions_to_warm = BTreeSet::new();
        {
            let cfg = self.config.read();
            versions_to_warm.insert(cfg.global_php);
            versions_to_warm.insert(cfg.default_php);
        }
        for site in self.sites.read().iter().filter(|s| s.enabled) {
            versions_to_warm.insert(site.php_version);
        }

        let mut warm_handles = Vec::new();
        for ver in versions_to_warm {
            let pools = Arc::clone(&self.php_pools);
            warm_handles.push(tokio::task::spawn_blocking(move || {
                (ver, pools.warm_version(ver))
            }));
        }
        for h in warm_handles {
            if let Ok((ver, Ok(count))) = h.await {
                self.push_log(
                    "php",
                    LogLevel::Info,
                    format!("Đã bật sẵn {count} workers cho PHP {ver}"),
                );
            }
        }

        let snap = self.snapshot();
        self.emit_snapshot();
        Ok(snap)
    }

    pub fn stop_all(&self) -> RuntimeSnapshot {
        self.stop_proxy();
        self.php_pools.stop_all();
        let _ = self.mysql.stop();
        self.push_log("core", LogLevel::Info, "Đã dừng sạch toàn bộ dịch vụ của Bird.".to_string());
        let snap = self.snapshot();
        self.emit_snapshot();
        snap
    }

    pub fn clear_traces(&self) {
        self.traces.lock().clear();
        self.emit_snapshot();
    }

    pub fn clear_logs(&self) {
        self.logs.lock().clear();
        self.emit_snapshot();
    }

    pub async fn db_list_databases(&self) -> Result<Vec<DatabaseSummary>> {
        self.mysql.list_databases().await
    }

    pub async fn db_list_tables(&self, database: &str) -> Result<Vec<TableSummary>> {
        self.mysql.list_tables(database).await
    }

    pub async fn db_describe_table(&self, database: &str, table: &str) -> Result<Vec<ColumnMeta>> {
        self.mysql.describe_table(database, table).await
    }

    pub async fn db_browse_table(
        &self,
        database: &str,
        table: &str,
        page: u64,
        page_size: u64,
        search: Option<&str>,
        sort_by: Option<&str>,
        sort_dir: Option<&str>,
    ) -> Result<TableRowsPage> {
        self.mysql
            .browse_table(database, table, page, page_size, search, sort_by, sort_dir)
            .await
    }

    pub async fn db_execute_sql(
        &self,
        database: Option<&str>,
        sql: &str,
    ) -> Result<SqlQueryResult> {
        self.mysql.execute_sql(database, sql).await
    }

    pub async fn db_create_database(&self, name: &str) -> Result<()> {
        self.mysql.create_database(name).await?;
        self.emit_snapshot();
        Ok(())
    }

    pub async fn db_drop_database(&self, name: &str) -> Result<()> {
        self.mysql.drop_database(name).await?;
        self.emit_snapshot();
        Ok(())
    }

    pub fn db_backup_database(&self, database: &str) -> Result<String> {
        let p = self.mysql.backup_database(database)?;
        Ok(p.to_string_lossy().to_string())
    }

    pub fn db_export_database(
        &self,
        database: &str,
        dest_path: Option<PathBuf>,
    ) -> Result<SqlTransferResult> {
        self.mysql
            .export_database_to_path(database, dest_path.as_deref())
    }

    pub fn db_import_sql_file(
        &self,
        database: &str,
        sql_path: PathBuf,
    ) -> Result<SqlTransferResult> {
        let res = self.mysql.import_sql_file(database, &sql_path)?;
        self.emit_snapshot();
        Ok(res)
    }

    pub async fn db_get_schema_graph(&self, database: &str) -> Result<DatabaseSchemaGraph> {
        self.mysql.get_schema_graph(database).await
    }

    pub fn php_ini_read(&self, version: PhpVersion) -> Result<PhpIniProfile> {
        let install = self
            .php_installs
            .get(&version)
            .ok_or_else(|| anyhow!("Chưa cài đặt PHP {version}"))?;
        read_php_ini_profile(install)
    }

    pub fn php_ini_toggle_extension(
        &self,
        version: PhpVersion,
        ext_name: &str,
        enable: bool,
    ) -> Result<PhpIniProfile> {
        let install = self
            .php_installs
            .get(&version)
            .ok_or_else(|| anyhow!("Chưa cài đặt PHP {version}"))?;
        let profile = toggle_extension_in_file(install, ext_name, enable)?;
        self.restart_php_pool_if_running(version);
        self.push_log(
            "php-ini",
            LogLevel::Info,
            format!(
                "PHP {version}: {} extension '{ext_name}'",
                if enable { "Đã bật" } else { "Đã tắt" }
            ),
        );
        Ok(profile)
    }

    pub fn php_ini_update_settings(
        &self,
        version: PhpVersion,
        settings: &PhpQuickSettings,
    ) -> Result<PhpIniProfile> {
        let install = self
            .php_installs
            .get(&version)
            .ok_or_else(|| anyhow!("Chưa cài đặt PHP {version}"))?;
        let profile = update_quick_settings_in_file(install, settings)?;
        self.restart_php_pool_if_running(version);
        self.push_log(
            "php-ini",
            LogLevel::Info,
            format!(
                "PHP {version}: Đã cập nhật cấu hình php.ini (memory_limit={}, upload_max_filesize={})",
                settings.memory_limit, settings.upload_max_filesize
            ),
        );
        Ok(profile)
    }

    pub fn php_ini_save_raw(
        &self,
        version: PhpVersion,
        raw_content: &str,
    ) -> Result<PhpIniProfile> {
        let install = self
            .php_installs
            .get(&version)
            .ok_or_else(|| anyhow!("Chưa cài đặt PHP {version}"))?;
        let profile = save_raw_ini_file(install, raw_content)?;
        self.restart_php_pool_if_running(version);
        self.push_log(
            "php-ini",
            LogLevel::Info,
            format!("PHP {version}: Đã lưu file php.ini tùy chỉnh"),
        );
        Ok(profile)
    }

    fn restart_php_pool_if_running(&self, version: PhpVersion) {
        let was_running = self
            .php_pools
            .statuses()
            .into_iter()
            .find(|p| p.version == version)
            .is_some_and(|p| p.running_workers > 0);
        if was_running {
            self.php_pools.stop_version(version);
            let _ = self.php_pools.warm_version(version);
            self.emit_snapshot();
        }
    }
}

fn detect_port_conflicts(bird_proxy_port: Option<u16>) -> Vec<PortConflict> {
    let mut conflicts = Vec::new();
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let find_proc = |names: &[&str]| -> Option<(u32, String)> {
        for (pid, p) in sys.processes() {
            let n = p.name().to_string_lossy().to_ascii_lowercase();
            if names.iter().any(|candidate| n == *candidate) {
                return Some((pid.as_u32(), p.name().to_string_lossy().to_string()));
            }
        }
        None
    };

    if bird_proxy_port != Some(80) && is_tcp_open(80) {
        let (pid, name) = find_proc(&["nginx.exe", "httpd.exe", "caddy.exe"])
            .map(|(id, n)| (Some(id), n))
            .unwrap_or((None, "External HTTP Server (Herd/Apache/IIS)".to_string()));
        conflicts.push(PortConflict {
            port: 80,
            pid,
            process_name: name,
        });
    }

    if is_tcp_open(3306) {
        if let Some((id, n)) = find_proc(&["mysqld.exe", "mariadbd.exe"]) {
            conflicts.push(PortConflict {
                port: 3306,
                pid: Some(id),
                process_name: n,
            });
        }
    }

    conflicts
}
