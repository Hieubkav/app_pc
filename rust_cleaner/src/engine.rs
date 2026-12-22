use std::time::Instant;

use crate::cleaner::{self, DiskCleanResult};
use crate::config::{
    AppConfig, BIT_CLEAN_DEV_CACHE, BIT_CLEAN_TEMP, BIT_COMBINE_MEM, BIT_ECO_QOS, BIT_FLUSH_DNS,
    BIT_FLUSH_FILE_CACHE, BIT_FLUSH_MODIFIED, BIT_FLUSH_REGISTRY, BIT_GUARD_ECO_QOS,
    BIT_GUARD_SKIP_FG, BIT_KILL_EDGE, BIT_KILL_ZALO, BIT_PURGE_STANDBY, BIT_RESTART_EXPLORER,
    BIT_SKIP_FG, BIT_TRIM_WS, BIT_WSL_SHUTDOWN, append_log_async,
};
use crate::dyn_win::local_timestamp;
use crate::win_sys::{self, EcoResult, KernelMemResult};

#[derive(Debug, Clone)]
pub struct RunReport {
    pub timestamp: String,
    pub source: String,
    pub elapsed_ms: u128,
    pub before_used_gb: f64,
    pub after_used_gb: f64,
    pub total_gb: f64,
    pub kernel: KernelMemResult,
    pub eco: EcoResult,
    pub killed_count: usize,
    pub disk: DiskCleanResult,
}

impl RunReport {
    pub fn freed_gb(&self) -> f64 {
        (self.before_used_gb - self.after_used_gb).max(0.0)
    }

    pub fn summary_line(&self) -> String {
        let mut s = format!(
            "[{}] {} ({}ms) | RAM: {:.2} -> {:.2}/{:.1} GB (-{:.2} GB)",
            self.timestamp,
            self.source,
            self.elapsed_ms,
            self.before_used_gb,
            self.after_used_gb,
            self.total_gb,
            self.freed_gb()
        );
        if self.kernel.trimmed > 0 {
            s.push_str(&format!(" | Trim: {}", self.kernel.trimmed));
        }
        if self.kernel.flushed_file_cache {
            s.push_str(" | FileCache: OK");
        }
        if self.kernel.purged_standby {
            s.push_str(" | Standby: OK");
        }
        if self.kernel.combined_pages > 0 {
            let mb = (self.kernel.combined_pages as f64 * 4.0) / 1024.0;
            s.push_str(&format!(" | Combine: {:.0}MB", mb));
        }
        if self.eco.affected > 0 {
            s.push_str(&format!(" | EcoQoS: {}", self.eco.affected));
        }
        if self.killed_count > 0 {
            s.push_str(&format!(" | Kill: {}", self.killed_count));
        }
        if self.disk.bytes_freed > 0 {
            let mb = self.disk.bytes_freed as f64 / 1_048_576.0;
            s.push_str(&format!(" | Rac: {:.1}MB", mb));
        }
        s
    }
}

pub fn execute_tick_clean(cfg: &AppConfig, source: &str) -> RunReport {
    let t0 = Instant::now();
    win_sys::enable_memory_privileges();
    let before = win_sys::get_memory_stats();

    let mut killed_count = 0usize;
    if cfg.flag(BIT_KILL_ZALO) {
        killed_count +=
            win_sys::kill_by_exe_names(&["Zalo.exe", "ZaloCall.exe", "ZaloCap.exe", "ZaloAttest.exe"]);
    }
    if cfg.flag(BIT_KILL_EDGE) {
        killed_count += win_sys::kill_by_exe_names(&["msedge.exe"]);
    }
    if cfg.flag(BIT_WSL_SHUTDOWN) {
        let _ = win_sys::wsl_shutdown();
    }
    if cfg.flag(BIT_RESTART_EXPLORER) {
        let _ = win_sys::restart_explorer();
    }

    let mut eco = EcoResult::default();
    if cfg.flag(BIT_ECO_QOS) {
        let names = cfg.enabled_eco_process_names();
        if !names.is_empty() {
            eco = win_sys::set_eco_qos_by_names(&names, true);
        }
    }

    let mut kernel = KernelMemResult::default();
    if cfg.flag(BIT_FLUSH_FILE_CACHE) {
        kernel.flushed_file_cache = win_sys::flush_system_file_cache();
    }
    if cfg.flag(BIT_FLUSH_REGISTRY) {
        kernel.flushed_registry = win_sys::flush_registry_cache();
    }
    if cfg.flag(BIT_TRIM_WS) {
        let (ok, fail) = win_sys::trim_all_working_sets(cfg.flag(BIT_SKIP_FG));
        kernel.trimmed = ok;
        kernel.trim_failed = fail;
    }
    if cfg.flag(BIT_FLUSH_MODIFIED) {
        kernel.flushed_modified = win_sys::nt_memory_list_command(3);
    }
    if cfg.flag(BIT_PURGE_STANDBY) {
        kernel.purged_standby = win_sys::nt_memory_list_command(4);
        kernel.purged_low_standby = win_sys::nt_memory_list_command(5);
    }
    if cfg.flag(BIT_COMBINE_MEM) {
        kernel.combined_pages = win_sys::nt_combine_memory_lists();
    }
    if cfg.flag(BIT_FLUSH_DNS) {
        kernel.dns_flushed = win_sys::flush_dns_native();
    }

    let mut disk = DiskCleanResult::default();
    if cfg.flag(BIT_CLEAN_TEMP) {
        let r = cleaner::clean_temp_files();
        disk.bytes_freed += r.bytes_freed;
        disk.files_deleted += r.files_deleted;
        disk.skipped += r.skipped;
    }
    if cfg.flag(BIT_CLEAN_DEV_CACHE) {
        let r = cleaner::clean_dev_caches();
        disk.bytes_freed += r.bytes_freed;
        disk.files_deleted += r.files_deleted;
        disk.skipped += r.skipped;
    }

    std::thread::sleep(std::time::Duration::from_millis(120));
    let after = win_sys::get_memory_stats();

    let report = RunReport {
        timestamp: local_timestamp(),
        source: source.to_string(),
        elapsed_ms: t0.elapsed().as_millis(),
        before_used_gb: before.used_gb(),
        after_used_gb: after.used_gb(),
        total_gb: before.total_gb(),
        kernel,
        eco,
        killed_count,
        disk,
    };
    append_log_async(report.summary_line());
    report
}

pub fn execute_auto_guard_clean(cfg: &AppConfig) -> RunReport {
    let mut guard_cfg = cfg.clone();
    guard_cfg.set_flag(BIT_TRIM_WS, true);
    guard_cfg.set_flag(BIT_SKIP_FG, cfg.flag(BIT_GUARD_SKIP_FG));
    guard_cfg.set_flag(BIT_FLUSH_FILE_CACHE, true);
    guard_cfg.set_flag(BIT_FLUSH_REGISTRY, true);
    guard_cfg.set_flag(BIT_FLUSH_MODIFIED, true);
    guard_cfg.set_flag(BIT_PURGE_STANDBY, true);
    guard_cfg.set_flag(BIT_COMBINE_MEM, false);
    guard_cfg.set_flag(BIT_FLUSH_DNS, false);
    guard_cfg.set_flag(BIT_ECO_QOS, cfg.flag(BIT_GUARD_ECO_QOS));
    guard_cfg.set_flag(BIT_KILL_ZALO, false);
    guard_cfg.set_flag(BIT_KILL_EDGE, false);
    guard_cfg.set_flag(BIT_WSL_SHUTDOWN, false);
    guard_cfg.set_flag(BIT_RESTART_EXPLORER, false);
    guard_cfg.set_flag(BIT_CLEAN_TEMP, false);
    guard_cfg.set_flag(BIT_CLEAN_DEV_CACHE, false);

    execute_tick_clean(&guard_cfg, "Auto-Guard")
}

pub fn execute_eco_only(cfg: &AppConfig, enable: bool) -> EcoResult {
    win_sys::enable_memory_privileges();
    let names = cfg.enabled_eco_process_names();
    let res = win_sys::set_eco_qos_by_names(&names, enable);
    let ts = local_timestamp();
    let action = if enable { "Bat EcoQoS" } else { "Khoi phuc Priority" };
    append_log_async(format!(
        "[{ts}] {action} | Anh huong: {} proc (bo qua: {})",
        res.affected, res.failed
    ));
    res
}
