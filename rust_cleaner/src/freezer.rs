//! Smart Auto-Freeze & Instant Foreground Auto-Resume.
//! Flat Vec storage (zero HashMap -> zero bcrypt.dll static import, cache-local scans).

use std::time::{Duration, Instant};

use crate::config::{AppConfig, BIT_AUTO_FREEZE, append_log_async};
use crate::dyn_win::local_timestamp;
use crate::win_sys::{self, ProcessGroup};

const IDLE_IO_MAX_BPS: u64 = 13_107;
const IDLE_CPU_MAX_PCT: f32 = 2.0;

struct FrozenEntry {
    key: String,
    display: String,
    pids: Vec<u32>,
}

#[derive(Default)]
pub struct FreezeManager {
    frozen: Vec<FrozenEntry>,
    idle_since: Vec<(String, Instant)>,
    last_boosted_fg_pid: u32,
}

impl FreezeManager {
    #[inline]
    pub fn is_frozen(&self, name: &str) -> bool {
        self.frozen.iter().any(|e| e.key.eq_ignore_ascii_case(name))
    }

    #[inline]
    pub fn frozen_count(&self) -> usize {
        self.frozen.len()
    }

    pub fn freeze_group(&mut self, group: &ProcessGroup, reason: &str) -> Result<usize, String> {
        if win_sys::is_freeze_forbidden(&group.name) {
            return Err(format!("{} nằm trong danh sách bảo vệ hệ thống.", group.name));
        }
        if self.is_frozen(&group.name) {
            return Ok(0);
        }
        let fg = win_sys::foreground_pid();
        if group.pids.contains(&fg) {
            return Err(format!("{} đang ở cửa sổ chính, không đóng băng.", group.name));
        }

        let count = win_sys::suspend_pids(&group.pids);
        if count > 0 {
            self.frozen.push(FrozenEntry {
                key: group.name_lower.clone(),
                display: group.name.clone(),
                pids: group.pids.clone(),
            });
            self.idle_since
                .retain(|(k, _)| !k.eq_ignore_ascii_case(&group.name));
            let ts = local_timestamp();
            let mb = group.ram_bytes as f64 / 1_048_576.0;
            append_log_async(format!(
                "[{ts}] {reason} | Dong bang {} ({count} proc, truoc ~{mb:.0} MB)",
                group.name
            ));
        }
        Ok(count)
    }

    pub fn resume_by_name(&mut self, name: &str, reason: &str) -> usize {
        let Some(pos) = self
            .frozen
            .iter()
            .position(|e| e.key.eq_ignore_ascii_case(name))
        else {
            return 0;
        };
        let entry = self.frozen.swap_remove(pos);
        let count = win_sys::resume_pids(&entry.pids);
        let _ = win_sys::set_eco_qos_for_pids(&entry.pids, false);
        self.idle_since
            .retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        let ts = local_timestamp();
        append_log_async(format!(
            "[{ts}] {reason} | Ra dong {} ({count} proc)",
            entry.display
        ));
        count
    }

    pub fn resume_all(&mut self, reason: &str) -> usize {
        let mut total = 0usize;
        while let Some(entry) = self.frozen.pop() {
            let count = win_sys::resume_pids(&entry.pids);
            let _ = win_sys::set_eco_qos_for_pids(&entry.pids, false);
            let ts = local_timestamp();
            append_log_async(format!(
                "[{ts}] {reason} | Ra dong {} ({count} proc)",
                entry.display
            ));
            total += count;
        }
        self.idle_since.clear();
        total
    }

    pub fn check_foreground_resume(&mut self, auto_fg_boost: bool) -> Option<String> {
        let fg = win_sys::foreground_pid();
        if fg <= 4 {
            return None;
        }

        if let Some(pos) = self.frozen.iter().position(|e| e.pids.contains(&fg)) {
            let display = self.frozen[pos].display.clone();
            let key = self.frozen[pos].key.clone();
            self.resume_by_name(&key, "Auto-Resume");
            self.last_boosted_fg_pid = fg;
            return Some(format!("Đã tự rã đông {display} tức thì!"));
        }

        if auto_fg_boost && fg != self.last_boosted_fg_pid {
            self.last_boosted_fg_pid = fg;
            let _ = win_sys::set_eco_qos_for_pids(&[fg], false);
        }

        None
    }

    pub fn tick_auto_freeze(&mut self, groups: &[ProcessGroup], cfg: &AppConfig) -> Vec<String> {
        if !cfg.flag(BIT_AUTO_FREEZE) {
            self.idle_since.clear();
            return Vec::new();
        }

        let fg = win_sys::foreground_pid();
        let idle_required = Duration::from_secs((cfg.auto_freeze_idle_min.max(1) as u64) * 60);
        let now = Instant::now();
        let mut newly_frozen = Vec::new();
        let mut live_targets: Vec<&str> = Vec::with_capacity(16);

        for g in groups {
            if self.is_frozen(&g.name) || win_sys::is_freeze_forbidden(&g.name) {
                continue;
            }
            let is_target = cfg
                .auto_freeze_targets
                .iter()
                .any(|t| t.eq_ignore_ascii_case(&g.name));
            if !is_target {
                continue;
            }
            live_targets.push(&g.name_lower);

            let ram_mb = g.ram_bytes / 1_048_576;
            let is_truly_idle = !g.pids.contains(&fg)
                && g.cpu_pct < IDLE_CPU_MAX_PCT
                && g.io_bytes_per_sec < IDLE_IO_MAX_BPS
                && ram_mb >= 40;

            if !is_truly_idle {
                self.idle_since
                    .retain(|(k, _)| !k.eq_ignore_ascii_case(&g.name));
                continue;
            }

            let start = match self
                .idle_since
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&g.name))
            {
                Some((_, t)) => *t,
                None => {
                    self.idle_since.push((g.name_lower.clone(), now));
                    now
                }
            };

            if now.duration_since(start) >= idle_required
                && let Ok(n) = self.freeze_group(g, "Smart Auto-Freeze")
                && n > 0
            {
                newly_frozen.push(g.name.clone());
            }
        }

        self.idle_since
            .retain(|(k, _)| live_targets.iter().any(|live| live.eq_ignore_ascii_case(k)));
        newly_frozen
    }
}
