use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::Local;

use crate::config::{AppConfig, append_log};
use crate::win_sys::{self, ProcessGroup};

/// Threshold below which an app is considered truly I/O-idle (~12.8 KB/s = 128 KB / 10s).
/// Any active download, video stream buffer, upload, or render easily exceeds this!
const IDLE_IO_MAX_BPS: u64 = 13_107;
/// CPU % threshold below which an app is considered CPU-idle.
const IDLE_CPU_MAX_PCT: f32 = 2.0;

#[derive(Debug, Default)]
pub struct FreezeManager {
    /// lowercase exe name -> (display name, frozen PIDs)
    frozen: HashMap<String, (String, Vec<u32>)>,
    /// lowercase exe name -> instant when app first became completely idle (not foreground, low CPU, low I/O)
    idle_since: HashMap<String, Instant>,
    /// last foreground PID that had its EcoQoS automatically lifted
    last_boosted_fg_pid: u32,
}

impl FreezeManager {
    pub fn is_frozen(&self, name: &str) -> bool {
        self.frozen.contains_key(&name.to_lowercase())
    }

    pub fn frozen_count(&self) -> usize {
        self.frozen.len()
    }

    #[allow(dead_code)]
    pub fn frozen_names(&self) -> Vec<String> {
        self.frozen.values().map(|(n, _)| n.clone()).collect()
    }

    pub fn freeze_group(&mut self, group: &ProcessGroup, reason: &str) -> Result<usize, String> {
        if win_sys::is_freeze_forbidden(&group.name) {
            return Err(format!("{} nằm trong danh sách bảo vệ hệ thống.", group.name));
        }
        let key = group.name.to_lowercase();
        if self.frozen.contains_key(&key) {
            return Ok(0);
        }
        let fg = win_sys::foreground_pid();
        if group.pids.contains(&fg) {
            return Err(format!("{} đang ở cửa sổ chính, không đóng băng.", group.name));
        }

        let count = win_sys::suspend_pids(&group.pids);
        if count > 0 {
            self.frozen.insert(key.clone(), (group.name.clone(), group.pids.clone()));
            self.idle_since.remove(&key);
            let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
            let mb = group.ram_bytes as f64 / 1_048_576.0;
            append_log(&format!(
                "[{ts}] {reason} | Dong bang {} ({count} proc, truoc ~{mb:.0} MB)",
                group.name
            ));
        }
        Ok(count)
    }

    pub fn resume_by_name(&mut self, name: &str, reason: &str) -> usize {
        let key = name.to_lowercase();
        if let Some((display, pids)) = self.frozen.remove(&key) {
            let count = win_sys::resume_pids(&pids);
            let _ = win_sys::set_eco_qos_for_pids(&pids, false);
            self.idle_since.remove(&key);
            let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
            append_log(&format!("[{ts}] {reason} | Ra dong {display} ({count} proc)"));
            count
        } else {
            0
        }
    }

    pub fn resume_all(&mut self, reason: &str) -> usize {
        let keys: Vec<String> = self.frozen.keys().cloned().collect();
        let mut total = 0usize;
        for k in keys {
            total += self.resume_by_name(&k, reason);
        }
        total
    }

    /// Ultra-fast check (called every ~120ms when any app is frozen) so clicking a frozen app
    /// on the Taskbar or Alt-Tabbing to it wakes it up in <150ms (0 "Not Responding"!).
    pub fn check_foreground_resume(&mut self, auto_fg_boost: bool) -> Option<String> {
        let fg = win_sys::foreground_pid();
        if fg <= 4 {
            return None;
        }

        // 1. Instant auto-resume if user clicked a frozen app!
        let mut matched_key: Option<String> = None;
        for (k, (_, pids)) in &self.frozen {
            if pids.contains(&fg) {
                matched_key = Some(k.clone());
                break;
            }
        }
        if let Some(key) = matched_key {
            let display = self
                .frozen
                .get(&key)
                .map(|(n, _)| n.clone())
                .unwrap_or_else(|| key.clone());
            self.resume_by_name(&key, "Auto-Resume");
            self.last_boosted_fg_pid = fg;
            return Some(format!("Đã tự rã đông {display} tức thì!"));
        }

        // 2. Foreground Boost: ensure the window the user is actively working in is NEVER stuck in EcoQoS/Low IO
        if auto_fg_boost && fg != self.last_boosted_fg_pid {
            self.last_boosted_fg_pid = fg;
            let _ = win_sys::set_eco_qos_for_pids(&[fg], false);
        }

        None
    }

    /// Evaluates the 4 smart activity sensors across all eligible auto-freeze targets.
    /// Returns names of any newly auto-frozen apps.
    pub fn tick_auto_freeze(&mut self, groups: &[ProcessGroup], cfg: &AppConfig) -> Vec<String> {
        if !cfg.auto_freeze_enabled {
            self.idle_since.clear();
            return Vec::new();
        }

        let fg = win_sys::foreground_pid();
        let idle_required = Duration::from_secs(cfg.auto_freeze_idle_min.max(1) * 60);
        let now = Instant::now();
        let mut newly_frozen = Vec::new();

        // Keep track of live eligible keys to clean up exited apps
        let mut seen = std::collections::HashSet::new();

        for g in groups {
            let key = g.name.to_lowercase();
            if self.frozen.contains_key(&key) {
                // Clean up if all PIDs died
                continue;
            }
            if win_sys::is_freeze_forbidden(&g.name) {
                continue;
            }
            let is_target = cfg
                .auto_freeze_targets
                .iter()
                .any(|t| t.eq_ignore_ascii_case(&g.name));
            if !is_target {
                continue;
            }
            seen.insert(key.clone());

            // 4 SENSORS:
            // 1. Not foreground
            // 2. CPU < 2% (not rendering/compiling/exporting)
            // 3. Disk+Network I/O < 12.8 KB/s (not downloading/streaming/uploading)
            // 4. Worth freezing (RAM >= 40 MB)
            let ram_mb = g.ram_bytes / 1_048_576;
            let is_truly_idle = !g.pids.contains(&fg)
                && g.cpu_pct < IDLE_CPU_MAX_PCT
                && g.io_bytes_per_sec < IDLE_IO_MAX_BPS
                && ram_mb >= 40;

            if !is_truly_idle {
                self.idle_since.remove(&key);
                continue;
            }

            let start = *self.idle_since.entry(key.clone()).or_insert(now);
            if now.duration_since(start) >= idle_required
                && let Ok(n) = self.freeze_group(g, "Smart Auto-Freeze")
                && n > 0
            {
                newly_frozen.push(g.name.clone());
            }
        }

        self.idle_since.retain(|k, _| seen.contains(k));
        newly_frozen
    }
}
