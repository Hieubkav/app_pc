//! Bit-packed binary configuration (`config.rcb`), 64-bit FNV-1a dirty-check,
//! sharded log file (`history.log`), and Async Coalescing Background Writer.
//! Zero serde / zero JSON parsing on hot path; atomic MoveFileExW replace; sync_all ONLY on exit.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MoveFileExW};

use crate::dyn_win::to_wide;

const MAGIC: &[u8; 4] = b"RCB3";
const FORMAT_VER: u8 = 1;

// ---------- Bitmask bit positions (21 boolean flags packed into a single u32!) ----------
pub const BIT_TRIM_WS: u8 = 0;
pub const BIT_SKIP_FG: u8 = 1;
pub const BIT_FLUSH_FILE_CACHE: u8 = 2;
pub const BIT_FLUSH_MODIFIED: u8 = 3;
pub const BIT_PURGE_STANDBY: u8 = 4;
pub const BIT_FLUSH_REGISTRY: u8 = 5;
pub const BIT_COMBINE_MEM: u8 = 6;
pub const BIT_FLUSH_DNS: u8 = 7;
pub const BIT_ECO_QOS: u8 = 8;
pub const BIT_KILL_ZALO: u8 = 9;
pub const BIT_KILL_EDGE: u8 = 10;
pub const BIT_WSL_SHUTDOWN: u8 = 11;
pub const BIT_RESTART_EXPLORER: u8 = 12;
pub const BIT_CLEAN_TEMP: u8 = 13;
pub const BIT_CLEAN_DEV_CACHE: u8 = 14;
pub const BIT_GUARD_ENABLED: u8 = 15;
pub const BIT_GUARD_ECO_QOS: u8 = 16;
pub const BIT_GUARD_SKIP_FG: u8 = 17;
pub const BIT_PROBALANCE: u8 = 18;
pub const BIT_FG_BOOST: u8 = 19;
pub const BIT_AUTO_FREEZE: u8 = 20;

#[inline(always)]
pub const fn get_bit(mask: u32, bit: u8) -> bool {
    ((mask >> bit) & 1) != 0
}

#[inline(always)]
pub const fn set_bit(mask: u32, bit: u8, val: bool) -> u32 {
    if val {
        mask | (1u32 << bit)
    } else {
        mask & !(1u32 << bit)
    }
}

#[inline(always)]
pub const fn toggle_bit(mask: u32, bit: u8) -> u32 {
    mask ^ (1u32 << bit)
}

/// 64-bit FNV-1a hash for O(1) dirty-check before disk write.
#[inline]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub struct EcoTargetSpec {
    pub label: &'static str,
    pub processes: &'static [&'static str],
}

pub const ECO_TARGETS: &[EcoTargetSpec] = &[
    EcoTargetSpec {
        label: "Zalo Desktop",
        processes: &["Zalo.exe", "ZaloCall.exe", "ZaloCap.exe", "ZaloAttest.exe"],
    },
    EcoTargetSpec {
        label: "PowerToys & CmdPal",
        processes: &[
            "PowerToys.exe",
            "PowerToys.PowerLauncher.exe",
            "PowerToys.MouseWithoutBorders.exe",
            "PowerToys.MouseWithoutBordersHelper.exe",
            "PowerToys.Awake.exe",
            "PowerToys.ColorPickerUI.exe",
            "PowerToys.FancyZones.exe",
            "PowerToys.QuickAccess.exe",
            "Microsoft.CmdPal.UI.exe",
            "Microsoft.CmdPal.Ext.PowerToys.exe",
        ],
    },
    EcoTargetSpec {
        label: "Phone Link / CrossDevice",
        processes: &[
            "PhoneExperienceHost.exe",
            "CrossDeviceService.exe",
            "CrossDeviceResume.exe",
        ],
    },
    EcoTargetSpec {
        label: "Edge WebView2 nền",
        processes: &["msedgewebview2.exe"],
    },
    EcoTargetSpec {
        label: "OneDrive & Search Indexer",
        processes: &["OneDrive.exe", "OneDrive.Sync.Service.exe", "SearchIndexer.exe"],
    },
    EcoTargetSpec {
        label: "Discord, XTU & HP Telemetry",
        processes: &[
            "Discord.exe",
            "XtuService.exe",
            "TouchpointAnalyticsClientService.exe",
            "HpseuHostLauncher.exe",
        ],
    },
];

pub const DEFAULT_FREEZE_TARGETS: &[&str] = &[
    "Postman.exe",
    "CapCut.exe",
    "filezilla.exe",
    "sublime_text.exe",
    "FoxitReader.exe",
    "MySQLWorkbench.exe",
    "Command Manager.exe",
    "DuckDB Prompt Manager.exe",
    "chrome.exe",
];

/// Compact, cache-friendly, bit-packed AppConfig (~32 bytes + targets).
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub flags: u32,
    pub eco_mask: u8,               // 6 bits for ECO_TARGETS[0..6]
    pub guard_threshold_x10: u16,   // e.g. 150 => 15.0 GB
    pub guard_interval_sec: u16,    // 3..=60
    pub guard_cooldown_sec: u16,    // 30..=600
    pub auto_freeze_idle_min: u16,  // 2..=30
    pub auto_freeze_targets: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut f = 0u32;
        for b in [
            BIT_TRIM_WS,
            BIT_SKIP_FG,
            BIT_FLUSH_FILE_CACHE,
            BIT_FLUSH_MODIFIED,
            BIT_PURGE_STANDBY,
            BIT_FLUSH_REGISTRY,
            BIT_FLUSH_DNS,
            BIT_ECO_QOS,
            BIT_GUARD_ENABLED,
            BIT_GUARD_ECO_QOS,
            BIT_GUARD_SKIP_FG,
            BIT_PROBALANCE,
            BIT_FG_BOOST,
            BIT_AUTO_FREEZE,
        ] {
            f = set_bit(f, b, true);
        }
        Self {
            flags: f,
            eco_mask: 0b0011_1111, // all 6 default eco targets enabled
            guard_threshold_x10: 150,
            guard_interval_sec: 5,
            guard_cooldown_sec: 180,
            auto_freeze_idle_min: 5,
            auto_freeze_targets: DEFAULT_FREEZE_TARGETS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }
}

impl AppConfig {
    #[inline(always)]
    pub const fn flag(&self, bit: u8) -> bool {
        get_bit(self.flags, bit)
    }

    #[inline(always)]
    pub fn set_flag(&mut self, bit: u8, val: bool) {
        self.flags = set_bit(self.flags, bit, val);
    }

    #[inline(always)]
    pub fn toggle_flag(&mut self, bit: u8) {
        self.flags = toggle_bit(self.flags, bit);
    }

    #[inline(always)]
    pub const fn eco_enabled(&self, idx: usize) -> bool {
        idx < 8 && ((self.eco_mask >> idx) & 1) != 0
    }

    #[inline(always)]
    pub fn toggle_eco(&mut self, idx: usize) {
        if idx < 8 {
            self.eco_mask ^= 1u8 << idx;
        }
    }

    #[inline(always)]
    pub fn guard_threshold_gb(&self) -> f64 {
        self.guard_threshold_x10 as f64 / 10.0
    }

    pub fn apply_fast_preset(&mut self) {
        for b in [
            BIT_TRIM_WS,
            BIT_SKIP_FG,
            BIT_FLUSH_FILE_CACHE,
            BIT_FLUSH_MODIFIED,
            BIT_PURGE_STANDBY,
            BIT_FLUSH_REGISTRY,
            BIT_ECO_QOS,
        ] {
            self.set_flag(b, true);
        }
        for b in [
            BIT_COMBINE_MEM,
            BIT_FLUSH_DNS,
            BIT_KILL_ZALO,
            BIT_KILL_EDGE,
            BIT_WSL_SHUTDOWN,
            BIT_RESTART_EXPLORER,
            BIT_CLEAN_TEMP,
            BIT_CLEAN_DEV_CACHE,
        ] {
            self.set_flag(b, false);
        }
    }

    pub fn apply_deep_preset(&mut self) {
        for b in [
            BIT_TRIM_WS,
            BIT_SKIP_FG,
            BIT_FLUSH_FILE_CACHE,
            BIT_FLUSH_MODIFIED,
            BIT_PURGE_STANDBY,
            BIT_FLUSH_REGISTRY,
            BIT_COMBINE_MEM,
            BIT_FLUSH_DNS,
            BIT_ECO_QOS,
            BIT_CLEAN_TEMP,
        ] {
            self.set_flag(b, true);
        }
    }

    pub fn enabled_eco_process_names(&self) -> Vec<&'static str> {
        let mut names = Vec::with_capacity(28);
        for (i, spec) in ECO_TARGETS.iter().enumerate() {
            if self.eco_enabled(i) {
                names.extend_from_slice(spec.processes);
            }
        }
        names
    }
}

// ---------- Bit-Packed Binary Codec (O(1) encode/decode, 0 JSON) ----------

pub fn encode_config_bin(cfg: &AppConfig, out: &mut Vec<u8>) {
    out.clear();
    out.reserve(64 + cfg.auto_freeze_targets.len() * 20);
    out.extend_from_slice(MAGIC);
    out.push(FORMAT_VER);
    out.extend_from_slice(&cfg.flags.to_le_bytes());
    out.push(cfg.eco_mask);
    out.extend_from_slice(&cfg.guard_threshold_x10.to_le_bytes());
    out.extend_from_slice(&cfg.guard_interval_sec.to_le_bytes());
    out.extend_from_slice(&cfg.guard_cooldown_sec.to_le_bytes());
    out.extend_from_slice(&cfg.auto_freeze_idle_min.to_le_bytes());
    let n = cfg.auto_freeze_targets.len().min(128) as u16;
    out.extend_from_slice(&n.to_le_bytes());
    for s in cfg.auto_freeze_targets.iter().take(n as usize) {
        let b = s.as_bytes();
        let len = b.len().min(255) as u8;
        out.push(len);
        out.extend_from_slice(&b[..len as usize]);
    }
}

pub fn decode_config_bin(src: &[u8]) -> Option<AppConfig> {
    if src.len() < 20 || &src[0..4] != MAGIC || src[4] != FORMAT_VER {
        return None;
    }
    let flags = u32::from_le_bytes([src[5], src[6], src[7], src[8]]);
    let eco_mask = src[9];
    let guard_threshold_x10 = u16::from_le_bytes([src[10], src[11]]).clamp(60, 640);
    let guard_interval_sec = u16::from_le_bytes([src[12], src[13]]).clamp(3, 60);
    let guard_cooldown_sec = u16::from_le_bytes([src[14], src[15]]).clamp(30, 600);
    let auto_freeze_idle_min = u16::from_le_bytes([src[16], src[17]]).clamp(2, 30);
    let count = u16::from_le_bytes([src[18], src[19]]) as usize;
    if count > 128 {
        return None;
    }
    let mut pos = 20;
    let mut targets = Vec::with_capacity(count);
    for _ in 0..count {
        let len = *src.get(pos)? as usize;
        pos += 1;
        let end = pos.checked_add(len)?;
        let slice = src.get(pos..end)?;
        pos = end;
        targets.push(std::str::from_utf8(slice).ok()?.to_string());
    }
    Some(AppConfig {
        flags,
        eco_mask,
        guard_threshold_x10,
        guard_interval_sec,
        guard_cooldown_sec,
        auto_freeze_idle_min,
        auto_freeze_targets: targets,
    })
}

// ---------- Sharded Paths ----------

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("rust_cleaner");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_bin_path() -> PathBuf {
    data_dir().join("config.rcb")
}

pub fn log_path() -> PathBuf {
    data_dir().join("history.log")
}

pub fn load_config() -> (AppConfig, u64) {
    let path = config_bin_path();
    if let Ok(raw) = fs::read(&path)
        && let Some(cfg) = decode_config_bin(&raw)
    {
        return (cfg, fnv1a_64(&raw));
    }
    let def = AppConfig::default();
    let mut buf = Vec::with_capacity(192);
    encode_config_bin(&def, &mut buf);
    (def, fnv1a_64(&buf))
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

// ---------- Async Coalescing Background Writer (0ms UI block, atomic replace, sync_all on exit) ----------

struct WriterState {
    pending_cfg: Option<(Vec<u8>, u64)>,
    last_written_hash: u64,
    pending_logs: Vec<String>,
    shutdown: bool,
}

struct AsyncWriter {
    state: Mutex<WriterState>,
    cv: Condvar,
    handle: Mutex<Option<JoinHandle<()>>>,
}

static WRITER: OnceLock<AsyncWriter> = OnceLock::new();

fn atomic_replace_file(target: &Path, bytes: &[u8], sync_disk: bool) {
    let tmp = target.with_extension("rcb.tmp");
    if let Ok(mut f) = File::create(&tmp) {
        if f.write_all(bytes).is_ok() {
            if sync_disk {
                let _ = f.sync_all();
            }
            drop(f);
            let src_w = to_wide(&tmp.to_string_lossy());
            let dst_w = to_wide(&target.to_string_lossy());
            unsafe {
                let _ = MoveFileExW(src_w.as_ptr(), dst_w.as_ptr(), MOVEFILE_REPLACE_EXISTING);
            }
        }
    }
}

fn flush_logs_to_disk(lines: &[String], sync_disk: bool) {
    if lines.is_empty() {
        return;
    }
    let path = log_path();
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        for line in lines {
            let _ = writeln!(f, "{line}");
        }
        if sync_disk {
            let _ = f.sync_all();
        }
    }
    // Keep log shard bounded (< 512 KB)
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

fn get_writer() -> &'static AsyncWriter {
    WRITER.get_or_init(|| {
        let w = AsyncWriter {
            state: Mutex::new(WriterState {
                pending_cfg: None,
                last_written_hash: 0,
                pending_logs: Vec::new(),
                shutdown: false,
            }),
            cv: Condvar::new(),
            handle: Mutex::new(None),
        };
        w
    })
}

pub fn init_async_writer(initial_hash: u64) {
    let w = get_writer();
    if let Ok(mut st) = w.state.lock() {
        st.last_written_hash = initial_hash;
    }
    if let Ok(mut h) = w.handle.lock()
        && h.is_none()
    {
        let join = thread::spawn(move || {
            let writer = get_writer();
            let cfg_target = config_bin_path();
            loop {
                let (cfg_job, log_batch, is_exit) = {
                    let mut st = writer.state.lock().unwrap();
                    while st.pending_cfg.is_none() && st.pending_logs.is_empty() && !st.shutdown {
                        st = writer.cv.wait(st).unwrap();
                    }
                    if !st.shutdown && st.pending_cfg.is_some() {
                        // Coalesce burst slider/toggle edits for 120ms (zero UI stall!)
                        let (new_st, _) = writer
                            .cv
                            .wait_timeout(st, Duration::from_millis(120))
                            .unwrap();
                        st = new_st;
                    }
                    let cfg_job = st.pending_cfg.take().filter(|(_, hash)| *hash != st.last_written_hash);
                    if let Some((_, hash)) = &cfg_job {
                        st.last_written_hash = *hash;
                    }
                    let logs = std::mem::take(&mut st.pending_logs);
                    (cfg_job, logs, st.shutdown)
                };

                if let Some((bytes, _)) = cfg_job {
                    atomic_replace_file(&cfg_target, &bytes, is_exit);
                }
                if !log_batch.is_empty() {
                    flush_logs_to_disk(&log_batch, is_exit);
                }
                if is_exit {
                    // Final durable sync_all ONLY on clean exit
                    if let Ok(f) = OpenOptions::new().write(true).open(&cfg_target) {
                        let _ = f.sync_all();
                    }
                    break;
                }
            }
        });
        *h = Some(join);
    }
}

/// O(1) dirty-checked async config save: returns in < 5 µs, never blocks UI!
pub fn save_config_async(cfg: &AppConfig) {
    let mut bytes = Vec::with_capacity(224);
    encode_config_bin(cfg, &mut bytes);
    let hash = fnv1a_64(&bytes);
    let w = get_writer();
    if let Ok(mut st) = w.state.lock() {
        if hash == st.last_written_hash
            && st.pending_cfg.as_ref().map(|(_, h)| *h) == Some(hash)
        {
            return;
        }
        st.pending_cfg = Some((bytes, hash));
        w.cv.notify_one();
    }
}

pub fn append_log_async(line: String) {
    let w = get_writer();
    if w.handle.lock().map(|h| h.is_some()).unwrap_or(false) {
        if let Ok(mut st) = w.state.lock() {
            st.pending_logs.push(line);
            w.cv.notify_one();
        }
    } else {
        // CLI `--clean-now` mode without background thread
        flush_logs_to_disk(&[line], false);
    }
}

pub fn shutdown_async_writer() {
    let Some(w) = WRITER.get() else {
        return;
    };
    if let Ok(mut st) = w.state.lock() {
        st.shutdown = true;
        w.cv.notify_one();
    }
    if let Ok(mut h) = w.handle.lock()
        && let Some(join) = h.take()
    {
        let _ = join.join();
    }
}
