use std::time::Instant;

use chrono::Local;

use crate::cleaner::{self, DiskCleanResult};
use crate::config::{AppConfig, append_log};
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
        let mut parts = vec![format!(
            "[{}] {} ({}ms) | RAM: {:.2} -> {:.2}/{:.1} GB (-{:.2} GB)",
            self.timestamp,
            self.source,
            self.elapsed_ms,
            self.before_used_gb,
            self.after_used_gb,
            self.total_gb,
            self.freed_gb()
        )];
        if self.kernel.trimmed > 0 {
            parts.push(format!("Trim: {}", self.kernel.trimmed));
        }
        if self.kernel.flushed_file_cache {
            parts.push("FileCache: OK".into());
        }
        if self.kernel.purged_standby {
            parts.push("Standby: OK".into());
        }
        if self.kernel.combined_pages > 0 {
            let mb = (self.kernel.combined_pages as f64 * 4.0) / 1024.0;
            parts.push(format!("Combine: {:.0}MB", mb));
        }
        if self.eco.affected > 0 {
            parts.push(format!("EcoQoS: {}", self.eco.affected));
        }
        if self.killed_count > 0 {
            parts.push(format!("Kill: {}", self.killed_count));
        }
        if self.disk.bytes_freed > 0 {
            let mb = self.disk.bytes_freed as f64 / 1_048_576.0;
            parts.push(format!("Rac: {:.1}MB", mb));
        }
        parts.join(" | ")
    }
}

pub fn execute_tick_clean(cfg: &AppConfig, source: &str) -> RunReport {
    let t0 = Instant::now();
    win_sys::enable_memory_privileges();
    let before = win_sys::get_memory_stats();

    let mut killed_count = 0usize;
    if cfg.tick_kill_zalo {
        killed_count +=
            win_sys::kill_by_exe_names(&["Zalo.exe", "ZaloCall.exe", "ZaloCap.exe", "ZaloAttest.exe"]);
    }
    if cfg.tick_kill_edge {
        killed_count += win_sys::kill_by_exe_names(&["msedge.exe"]);
    }
    if cfg.tick_wsl_shutdown {
        let _ = win_sys::wsl_shutdown();
    }
    if cfg.tick_restart_explorer {
        let _ = win_sys::restart_explorer();
    }

    let mut eco = EcoResult::default();
    if cfg.tick_eco_qos_enabled {
        let names: Vec<String> = cfg
            .eco_targets
            .iter()
            .filter(|t| t.enabled)
            .flat_map(|t| t.processes.clone())
            .collect();
        if !names.is_empty() {
            eco = win_sys::set_eco_qos_by_names(&names, true);
        }
    }

    // Optimal Kernel Sequence (MemReduct + RAMMap best practice):
    // 1. Flush System File Cache (~500MB-1.5GB resident cache -> standby)
    // 2. Flush Registry Cache
    // 3. Parallel Working Set Trim (background apps -> standby/modified, skips foreground & dwm/audio)
    // 4. Flush Modified Page List -> SSD pagefile -> standby
    // 5. Purge Standby List + Low-Priority Standby (reclaims everything from steps 1-4!)
    // 6. Optional Combine Physical Memory (Deep mode only)
    let mut kernel = KernelMemResult::default();

    if cfg.tick_flush_file_cache {
        kernel.flushed_file_cache = win_sys::flush_system_file_cache();
    }
    if cfg.tick_flush_registry {
        kernel.flushed_registry = win_sys::flush_registry_cache();
    }
    if cfg.tick_trim_working_sets {
        let (ok, fail) = win_sys::trim_all_working_sets(cfg.tick_skip_foreground);
        kernel.trimmed = ok;
        kernel.trim_failed = fail;
    }
    if cfg.tick_flush_modified {
        kernel.flushed_modified = win_sys::nt_memory_list_command(3);
    }
    if cfg.tick_purge_standby {
        kernel.purged_standby = win_sys::nt_memory_list_command(4);
        kernel.purged_low_standby = win_sys::nt_memory_list_command(5);
    }
    if cfg.tick_combine_memory {
        kernel.combined_pages = win_sys::nt_combine_memory_lists();
    }
    if cfg.tick_flush_dns {
        kernel.dns_flushed = win_sys::flush_dns_native();
    }

    let mut disk = DiskCleanResult::default();
    if cfg.tick_clean_temp {
        let r = cleaner::clean_temp_files();
        disk.bytes_freed += r.bytes_freed;
        disk.files_deleted += r.files_deleted;
        disk.skipped += r.skipped;
    }
    if cfg.tick_clean_dev_cache {
        let r = cleaner::clean_dev_caches();
        disk.bytes_freed += r.bytes_freed;
        disk.files_deleted += r.files_deleted;
        disk.skipped += r.skipped;
    }

    std::thread::sleep(std::time::Duration::from_millis(120));
    let after = win_sys::get_memory_stats();

    let report = RunReport {
        timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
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
    append_log(&report.summary_line());
    report
}

pub fn execute_auto_guard_clean(cfg: &AppConfig) -> RunReport {
    let mut guard_cfg = cfg.clone();
    // Auto-Guard is ALWAYS fast, non-destructive & zero-stutter
    guard_cfg.tick_trim_working_sets = true;
    guard_cfg.tick_skip_foreground = cfg.guard_skip_foreground;
    guard_cfg.tick_flush_file_cache = true;
    guard_cfg.tick_flush_registry = true;
    guard_cfg.tick_flush_modified = true;
    guard_cfg.tick_purge_standby = true;
    guard_cfg.tick_combine_memory = false;
    guard_cfg.tick_flush_dns = false;
    guard_cfg.tick_eco_qos_enabled = cfg.guard_also_eco_qos;
    guard_cfg.tick_kill_zalo = false;
    guard_cfg.tick_kill_edge = false;
    guard_cfg.tick_wsl_shutdown = false;
    guard_cfg.tick_restart_explorer = false;
    guard_cfg.tick_clean_temp = false;
    guard_cfg.tick_clean_dev_cache = false;

    execute_tick_clean(&guard_cfg, "Auto-Guard")
}

pub fn execute_eco_only(cfg: &AppConfig, enable: bool) -> EcoResult {
    win_sys::enable_memory_privileges();
    let names: Vec<String> = cfg
        .eco_targets
        .iter()
        .filter(|t| t.enabled)
        .flat_map(|t| t.processes.clone())
        .collect();
    let res = win_sys::set_eco_qos_by_names(&names, enable);
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
    let action = if enable { "Bat EcoQoS" } else { "Khoi phuc Priority" };
    append_log(&format!(
        "[{ts}] {action} | Anh huong: {} proc (bo qua: {})",
        res.affected, res.failed
    ));
    res
}
