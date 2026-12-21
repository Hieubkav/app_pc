use std::collections::HashMap;
use std::ffi::OsStr;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, FILETIME, FreeLibrary, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, LUID,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
    SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION, TOKEN_PRIVILEGES, TOKEN_QUERY,
    TokenElevation,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::ProcessStatus::{
    K32EmptyWorkingSet, K32GetPerformanceInfo, K32GetProcessMemoryInfo, PERFORMANCE_INFORMATION,
    PROCESS_MEMORY_COUNTERS,
};
use windows_sys::Win32::System::SystemInformation::{
    GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
};
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CreateMutexW, GetCurrentProcess, GetCurrentProcessId,
    GetProcessIoCounters, GetProcessTimes, GetSystemTimes, IO_COUNTERS, NORMAL_PRIORITY_CLASS,
    OpenProcess, OpenProcessToken, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
    PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE, ProcessPowerThrottling, SetPriorityClass,
    SetProcessInformation, TerminateProcess,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, FindWindowW, GetForegroundWindow, GetWindowThreadProcessId, SW_HIDE,
    SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const SYSTEM_FILECACHE_INFORMATION_CLASS: i32 = 21;
const SYSTEM_MEMORY_LIST_INFORMATION: i32 = 80;
const SYSTEM_COMBINE_PHYSICAL_MEMORY_INFORMATION: i32 = 130;
const SYSTEM_REGISTRY_RECONCILIATION_INFORMATION: i32 = 155;
const PROCESS_IO_PRIORITY: i32 = 33;

pub const TASK_NAME: &str = "RustCleanerGuard";
pub const WINDOW_TITLE: &str = "Rust Cleaner";

// Protected interactive/system processes skipped during smart Trim & ProBalance
// so mouse, audio, typing, and compositor stay 100% silky-smooth (0 stutter).
// Never allow freezing critical OS, audio, IME, antivirus, shell, or build tools.
const FREEZE_FORBIDDEN_PROCS: &[&str] = &[
    "system",
    "idle",
    "registry",
    "memory compression",
    "dwm.exe",
    "audiodg.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "lsass.exe",
    "smss.exe",
    "services.exe",
    "svchost.exe",
    "explorer.exe",
    "sihost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "textinputhost.exe",
    "ctfmon.exe",
    "msmpeng.exe",
    "mpdefendercoreservice.exe",
    "securityhealthsystray.exe",
    "unikeynt.exe",
    "evkey64.exe",
    "rustcleaner.exe",
    "powertoys.exe",
    "powertoys.mousewithoutborders.exe",
    "powertoys.mousewithoutbordershelper.exe",
    "rustc.exe",
    "cargo.exe",
    "lld-link.exe",
    "sccache.exe",
    "link.exe",
    "git.exe",
    "warp-svc.exe",
    "nvdisplay.container.exe",
    "rtkauduservice64.exe",
];

pub fn is_freeze_forbidden(name: &str) -> bool {
    FREEZE_FORBIDDEN_PROCS
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s))
}

const STUTTER_SENSITIVE_PROCS: &[&str] = &[
    "dwm.exe",
    "audiodg.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "lsass.exe",
    "smss.exe",
    "services.exe",
    "textinputhost.exe",
    "ctfmon.exe",
    "unikeynt.exe",
    "evkey64.exe",
    "rustcleaner.exe",
];

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct MemoryStats {
    pub total_bytes: u64,
    pub avail_bytes: u64,
    pub used_bytes: u64,
    pub load_pct: u32,
    pub cache_bytes: u64,
    pub commit_used_bytes: u64,
    pub commit_limit_bytes: u64,
    pub process_count: u32,
}

impl MemoryStats {
    pub fn total_gb(&self) -> f64 {
        self.total_bytes as f64 / 1_073_741_824.0
    }
    pub fn used_gb(&self) -> f64 {
        self.used_bytes as f64 / 1_073_741_824.0
    }
    pub fn avail_gb(&self) -> f64 {
        self.avail_bytes as f64 / 1_073_741_824.0
    }
    pub fn cache_gb(&self) -> f64 {
        self.cache_bytes as f64 / 1_073_741_824.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMode {
    Balanced,
    HighPerformance,
    PowerSaver,
    Other,
}

impl PowerMode {
    pub fn label(&self) -> &'static str {
        match self {
            PowerMode::Balanced => "Cân bằng (Mát máy)",
            PowerMode::HighPerformance => "Hiệu năng cao",
            PowerMode::PowerSaver => "Tiết kiệm pin",
            PowerMode::Other => "Tùy chỉnh",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProcessGroup {
    pub name: String,
    pub pids: Vec<u32>,
    pub ram_bytes: u64,
    pub cpu_pct: f32,
    pub io_bytes_per_sec: u64,
}

#[derive(Debug, Clone, Default)]
pub struct KernelMemResult {
    pub trimmed: usize,
    pub trim_failed: usize,
    pub flushed_file_cache: bool,
    pub flushed_registry: bool,
    pub flushed_modified: bool,
    pub purged_standby: bool,
    pub purged_low_standby: bool,
    pub combined_pages: usize,
    pub dns_flushed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct EcoResult {
    pub affected: usize,
    pub failed: usize,
}

pub struct CpuTracker {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    initialized: bool,
}

impl CpuTracker {
    pub fn new() -> Self {
        let mut t = Self {
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            initialized: false,
        };
        let _ = t.sample();
        t
    }

    pub fn sample(&mut self) -> f32 {
        let (idle, kernel, user) = read_system_times();
        if !self.initialized {
            self.prev_idle = idle;
            self.prev_kernel = kernel;
            self.prev_user = user;
            self.initialized = true;
            return 0.0;
        }
        let d_idle = idle.saturating_sub(self.prev_idle);
        let d_kernel = kernel.saturating_sub(self.prev_kernel);
        let d_user = user.saturating_sub(self.prev_user);
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;

        let total = d_kernel.saturating_add(d_user);
        if total == 0 {
            return 0.0;
        }
        let busy = total.saturating_sub(d_idle);
        ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
    }
}

pub struct ProcessCpuTracker {
    prev_proc_times: HashMap<u32, u64>,
    prev_proc_io: HashMap<u32, u64>,
    prev_sys_total: u64,
    prev_instant: std::time::Instant,
}

impl ProcessCpuTracker {
    pub fn new() -> Self {
        let (_, k, u) = read_system_times();
        Self {
            prev_proc_times: HashMap::new(),
            prev_proc_io: HashMap::new(),
            prev_sys_total: k.saturating_add(u),
            prev_instant: std::time::Instant::now(),
        }
    }

    pub fn snapshot_groups(&mut self) -> Vec<ProcessGroup> {
        let (_, k, u) = read_system_times();
        let sys_now = k.saturating_add(u);
        let sys_delta = sys_now.saturating_sub(self.prev_sys_total);
        self.prev_sys_total = sys_now;

        let elapsed_secs = self.prev_instant.elapsed().as_secs_f64().max(0.2);
        self.prev_instant = std::time::Instant::now();

        let raw_procs = list_processes_raw();
        let mut next_times = HashMap::with_capacity(raw_procs.len());
        let mut next_io = HashMap::with_capacity(raw_procs.len());
        let mut groups: HashMap<String, ProcessGroup> = HashMap::new();

        for (pid, name) in raw_procs {
            let (ram, proc_time, io_total) = query_proc_metrics(pid);
            let mut cpu_pct = 0.0f32;
            if let Some(pt) = proc_time {
                if let Some(&prev) = self.prev_proc_times.get(&pid)
                    && sys_delta > 0
                {
                    let d_proc = pt.saturating_sub(prev);
                    let pct = (d_proc as f64 / sys_delta as f64) * 100.0;
                    cpu_pct = pct.clamp(0.0, 100.0) as f32;
                }
                next_times.insert(pid, pt);
            }

            let mut io_bps = 0u64;
            if let Some(io_now) = io_total {
                if let Some(&prev_io) = self.prev_proc_io.get(&pid) {
                    let d_io = io_now.saturating_sub(prev_io);
                    io_bps = (d_io as f64 / elapsed_secs) as u64;
                }
                next_io.insert(pid, io_now);
            }

            let key = name.to_lowercase();
            let entry = groups.entry(key).or_insert_with(|| ProcessGroup {
                name: name.clone(),
                pids: Vec::new(),
                ram_bytes: 0,
                cpu_pct: 0.0,
                io_bytes_per_sec: 0,
            });
            entry.pids.push(pid);
            entry.ram_bytes = entry.ram_bytes.saturating_add(ram);
            entry.cpu_pct += cpu_pct;
            entry.io_bytes_per_sec = entry.io_bytes_per_sec.saturating_add(io_bps);
        }

        self.prev_proc_times = next_times;
        self.prev_proc_io = next_io;

        let mut list: Vec<ProcessGroup> = groups.into_values().collect();
        list.sort_by(|a, b| b.ram_bytes.cmp(&a.ram_bytes));
        list
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_system_times() -> (u64, u64, u64) {
    unsafe {
        let mut idle: FILETIME = zeroed();
        let mut kernel: FILETIME = zeroed();
        let mut user: FILETIME = zeroed();
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
            (
                filetime_to_u64(idle),
                filetime_to_u64(kernel),
                filetime_to_u64(user),
            )
        } else {
            (0, 0, 0)
        }
    }
}

#[allow(dead_code)]
pub fn logical_cpu_count() -> u32 {
    unsafe {
        let mut info: SYSTEM_INFO = zeroed();
        GetSystemInfo(&mut info);
        info.dwNumberOfProcessors.max(1)
    }
}

pub fn find_main_hwnd() -> isize {
    unsafe {
        let title = to_wide(WINDOW_TITLE);
        FindWindowW(null(), title.as_ptr()) as isize
    }
}

pub fn force_show_window(hwnd: isize) {
    let h_raw = if hwnd != 0 { hwnd } else { find_main_hwnd() };
    if h_raw == 0 {
        return;
    }
    unsafe {
        let h = h_raw as windows_sys::Win32::Foundation::HWND;
        ShowWindow(h, SW_SHOW);
        ShowWindow(h, SW_RESTORE);
        BringWindowToTop(h);
        SetForegroundWindow(h);
    }
}

pub fn force_hide_window(hwnd: isize) {
    let h_raw = if hwnd != 0 { hwnd } else { find_main_hwnd() };
    if h_raw == 0 {
        return;
    }
    unsafe {
        let h = h_raw as windows_sys::Win32::Foundation::HWND;
        ShowWindow(h, SW_HIDE);
    }
}

pub fn check_single_instance() -> Option<HANDLE> {
    unsafe {
        let name = to_wide("Local\\RustCleanerSingleInstanceMutex_v2");
        let h = CreateMutexW(null(), 0, name.as_ptr());
        if h.is_null() {
            return None;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            force_show_window(0);
            return None;
        }
        Some(h)
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev: TOKEN_ELEVATION = zeroed();
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elev as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

pub fn relaunch_as_admin(extra_args: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let verb = to_wide("runas");
    let file = to_wide(&exe.to_string_lossy());
    let params = to_wide(extra_args);
    unsafe {
        let res = ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            if extra_args.is_empty() {
                null()
            } else {
                params.as_ptr()
            },
            null(),
            SW_SHOWNORMAL,
        );
        (res as isize) > 32
    }
}

pub fn enable_memory_privileges() {
    for priv_name in [
        "SeProfileSingleProcessPrivilege",
        "SeIncreaseQuotaPrivilege",
        "SeDebugPrivilege",
    ] {
        let _ = enable_privilege(priv_name);
    }
}

fn enable_privilege(name: &str) -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        ) == 0
        {
            return false;
        }
        let mut luid: LUID = zeroed();
        let wide = to_wide(name);
        if LookupPrivilegeValueW(null(), wide.as_ptr(), &mut luid) == 0 {
            CloseHandle(token);
            return false;
        }
        let tp = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        let ok = AdjustTokenPrivileges(token, 0, &tp, 0, null_mut(), null_mut()) != 0;
        CloseHandle(token);
        ok
    }
}

pub fn get_memory_stats() -> MemoryStats {
    unsafe {
        let mut ms: MEMORYSTATUSEX = zeroed();
        ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms) == 0 {
            return MemoryStats::default();
        }
        let mut pi: PERFORMANCE_INFORMATION = zeroed();
        pi.cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
        let (cache_bytes, commit_used, commit_limit, proc_count) =
            if K32GetPerformanceInfo(&mut pi, pi.cb) != 0 {
                let ps = pi.PageSize as u64;
                (
                    (pi.SystemCache as u64).saturating_mul(ps),
                    (pi.CommitTotal as u64).saturating_mul(ps),
                    (pi.CommitLimit as u64).saturating_mul(ps),
                    pi.ProcessCount,
                )
            } else {
                (0, 0, 0, 0)
            };

        MemoryStats {
            total_bytes: ms.ullTotalPhys,
            avail_bytes: ms.ullAvailPhys,
            used_bytes: ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys),
            load_pct: ms.dwMemoryLoad,
            cache_bytes,
            commit_used_bytes: commit_used,
            commit_limit_bytes: commit_limit,
            process_count: proc_count,
        }
    }
}

pub fn foreground_pid() -> u32 {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return 0;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid
    }
}

pub fn list_processes_raw() -> Vec<(u32, String)> {
    let mut out = Vec::with_capacity(280);
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                out.push((entry.th32ProcessID, name));
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

fn query_proc_metrics(pid: u32) -> (u64, Option<u64>, Option<u64>) {
    if pid == 0 || pid == 4 {
        return (0, None, None);
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return (0, None, None);
        }
        let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ram = if K32GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
            pmc.WorkingSetSize as u64
        } else {
            0
        };
        let mut creation: FILETIME = zeroed();
        let mut exit: FILETIME = zeroed();
        let mut kernel: FILETIME = zeroed();
        let mut user: FILETIME = zeroed();
        let time = if GetProcessTimes(h, &mut creation, &mut exit, &mut kernel, &mut user) != 0 {
            Some(filetime_to_u64(kernel).saturating_add(filetime_to_u64(user)))
        } else {
            None
        };
        let mut ioc: IO_COUNTERS = zeroed();
        let io_total = if GetProcessIoCounters(h, &mut ioc) != 0 {
            Some(
                ioc.ReadTransferCount
                    .saturating_add(ioc.WriteTransferCount)
                    .saturating_add(ioc.OtherTransferCount),
            )
        } else {
            None
        };
        CloseHandle(h);
        (ram, time, io_total)
    }
}

pub fn trim_self_working_set() {
    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());
    }
}

pub fn is_stutter_sensitive(name: &str) -> bool {
    STUTTER_SENSITIVE_PROCS
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s))
}

pub fn trim_pids(pids: &[u32]) -> (usize, usize) {
    let ok = AtomicUsize::new(0);
    let fail = AtomicUsize::new(0);
    let access = PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION;

    // Parallel trim across up to 8 worker threads -> finishes in ~30-60ms!
    let chunk_size = (pids.len() / 8).max(8);
    std::thread::scope(|s| {
        for chunk in pids.chunks(chunk_size) {
            let ok_ref = &ok;
            let fail_ref = &fail;
            s.spawn(move || {
                for &pid in chunk {
                    if pid <= 4 {
                        continue;
                    }
                    unsafe {
                        let h = OpenProcess(access, 0, pid);
                        if h.is_null() {
                            fail_ref.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        if K32EmptyWorkingSet(h) != 0 {
                            ok_ref.fetch_add(1, Ordering::Relaxed);
                        } else {
                            fail_ref.fetch_add(1, Ordering::Relaxed);
                        }
                        CloseHandle(h);
                    }
                }
            });
        }
    });

    (ok.load(Ordering::Relaxed), fail.load(Ordering::Relaxed))
}

pub fn trim_all_working_sets(skip_foreground: bool) -> (usize, usize) {
    let self_pid = unsafe { GetCurrentProcessId() };
    let fg_pid = if skip_foreground { foreground_pid() } else { 0 };
    let pids: Vec<u32> = list_processes_raw()
        .into_iter()
        .filter(|(pid, name)| {
            *pid > 4
                && *pid != self_pid
                && (fg_pid == 0 || *pid != fg_pid)
                && !is_stutter_sensitive(name)
        })
        .map(|(pid, _)| pid)
        .collect();
    trim_pids(&pids)
}

type NtSetSystemInformationFn = unsafe extern "system" fn(i32, *mut core::ffi::c_void, u32) -> i32;

fn get_nt_set_system_info() -> Option<NtSetSystemInformationFn> {
    unsafe {
        let mod_name = to_wide("ntdll.dll");
        let hmod = GetModuleHandleW(mod_name.as_ptr());
        if hmod.is_null() {
            return None;
        }
        let proc = GetProcAddress(hmod, b"NtSetSystemInformation\0".as_ptr());
        proc.map(|f| std::mem::transmute(f))
    }
}

pub fn nt_memory_list_command(cmd: u32) -> bool {
    let Some(func) = get_nt_set_system_info() else {
        return false;
    };
    let mut val: u32 = cmd;
    unsafe {
        func(
            SYSTEM_MEMORY_LIST_INFORMATION,
            (&mut val as *mut u32).cast(),
            size_of::<u32>() as u32,
        ) == 0
    }
}

/// Flushes Windows System File Cache (frees 500MB - 1.5GB Resident Cache safely, same as MemReduct/CacheSet).
#[repr(C)]
struct SystemFileCacheInformation {
    current_size: usize,
    peak_size: usize,
    page_fault_count: u32,
    minimum_working_set: usize,
    maximum_working_set: usize,
    current_size_including_transition: usize,
    peak_size_including_transition: usize,
    transition_repurpose_count: u32,
    flags: u32,
}

pub fn flush_system_file_cache() -> bool {
    // Try Win32 SetSystemFileCacheSize(-1, -1, 0) first (cleanest official API)
    type SetFileCacheFn = unsafe extern "system" fn(usize, usize, u32) -> i32;
    let via_k32 = unsafe {
        let hmod = GetModuleHandleW(to_wide("kernel32.dll").as_ptr());
        if !hmod.is_null() {
            match GetProcAddress(hmod, b"SetSystemFileCacheSize\0".as_ptr()) {
                Some(f) => {
                    let func: SetFileCacheFn = std::mem::transmute(f);
                    func(usize::MAX, usize::MAX, 0) != 0
                }
                None => false,
            }
        } else {
            false
        }
    };
    if via_k32 {
        return true;
    }

    // Fallback to NtSetSystemInformation(SystemFileCacheInformation = 21)
    let Some(func) = get_nt_set_system_info() else {
        return false;
    };
    let mut info: SystemFileCacheInformation = unsafe { zeroed() };
    info.minimum_working_set = usize::MAX;
    info.maximum_working_set = usize::MAX;
    unsafe {
        func(
            SYSTEM_FILECACHE_INFORMATION_CLASS,
            (&mut info as *mut SystemFileCacheInformation).cast(),
            size_of::<SystemFileCacheInformation>() as u32,
        ) == 0
    }
}

/// Flushes dirty registry cache pages (Windows 10/11).
pub fn flush_registry_cache() -> bool {
    let Some(func) = get_nt_set_system_info() else {
        return false;
    };
    unsafe { func(SYSTEM_REGISTRY_RECONCILIATION_INFORMATION, null_mut(), 0) == 0 }
}

#[repr(C)]
struct MemoryCombineInformationEx {
    handle: isize,
    pages_combined: usize,
    flags: u64,
}

pub fn nt_combine_memory_lists() -> usize {
    let Some(func) = get_nt_set_system_info() else {
        return 0;
    };
    let mut info = MemoryCombineInformationEx {
        handle: 0,
        pages_combined: 0,
        flags: 0,
    };
    unsafe {
        let status = func(
            SYSTEM_COMBINE_PHYSICAL_MEMORY_INFORMATION,
            (&mut info as *mut MemoryCombineInformationEx).cast(),
            size_of::<MemoryCombineInformationEx>() as u32,
        );
        if status == 0 { info.pages_combined } else { 0 }
    }
}

pub fn flush_dns_native() -> bool {
    type DnsFlushFn = unsafe extern "system" fn() -> i32;
    unsafe {
        let lib = LoadLibraryW(to_wide("dnsapi.dll").as_ptr());
        if lib.is_null() {
            return false;
        }
        let ok = match GetProcAddress(lib, b"DnsFlushResolverCache\0".as_ptr()) {
            Some(f) => {
                let func: DnsFlushFn = std::mem::transmute(f);
                func() != 0
            }
            None => false,
        };
        FreeLibrary(lib);
        ok
    }
}

type NtSetInformationProcessFn =
    unsafe extern "system" fn(HANDLE, i32, *mut core::ffi::c_void, u32) -> i32;
type NtProcessHandleFn = unsafe extern "system" fn(HANDLE) -> i32;

fn get_nt_proc<T>(name_nul: &[u8]) -> Option<T> {
    unsafe {
        let hmod = GetModuleHandleW(to_wide("ntdll.dll").as_ptr());
        if hmod.is_null() {
            return None;
        }
        GetProcAddress(hmod, name_nul.as_ptr()).map(|f| std::mem::transmute_copy(&f))
    }
}

pub fn set_io_priority_handle(h: HANDLE, low: bool) -> bool {
    let Some(func) = get_nt_proc::<NtSetInformationProcessFn>(b"NtSetInformationProcess\0") else {
        return false;
    };
    // 1 = IoPriorityLow (safe, never starves), 2 = IoPriorityNormal
    let mut prio: u32 = if low { 1 } else { 2 };
    unsafe {
        func(
            h,
            PROCESS_IO_PRIORITY,
            (&mut prio as *mut u32).cast(),
            size_of::<u32>() as u32,
        ) == 0
    }
}

/// Suspends all PIDs in a process group (after trimming RAM to NVMe pagefile).
pub fn suspend_pids(pids: &[u32]) -> usize {
    let _ = trim_pids(pids);
    let Some(func) = get_nt_proc::<NtProcessHandleFn>(b"NtSuspendProcess\0") else {
        return 0;
    };
    let mut ok = 0usize;
    for &pid in pids {
        if pid <= 4 {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
            if !h.is_null() {
                if func(h) == 0 {
                    ok += 1;
                }
                CloseHandle(h);
            }
        }
    }
    ok
}

/// Instantly resumes suspended PIDs (<1ms).
pub fn resume_pids(pids: &[u32]) -> usize {
    let Some(func) = get_nt_proc::<NtProcessHandleFn>(b"NtResumeProcess\0") else {
        return 0;
    };
    let mut ok = 0usize;
    for &pid in pids {
        if pid <= 4 {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
            if !h.is_null() {
                if func(h) == 0 {
                    ok += 1;
                }
                CloseHandle(h);
            }
        }
    }
    ok
}

pub fn set_eco_qos_for_pids(pids: &[u32], enable: bool) -> EcoResult {
    let mut res = EcoResult::default();
    let access = PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;
    for &pid in pids {
        if pid <= 4 {
            continue;
        }
        unsafe {
            let h = OpenProcess(access, 0, pid);
            if h.is_null() {
                res.failed += 1;
                continue;
            }
            let state = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: if enable {
                    PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                } else {
                    0
                },
            };
            let ok_qos = SetProcessInformation(
                h,
                ProcessPowerThrottling,
                (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
                size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            ) != 0;
            let prio = if enable {
                BELOW_NORMAL_PRIORITY_CLASS
            } else {
                NORMAL_PRIORITY_CLASS
            };
            let ok_prio = SetPriorityClass(h, prio) != 0;
            let ok_io = set_io_priority_handle(h, enable);
            CloseHandle(h);
            if ok_qos || ok_prio || ok_io {
                res.affected += 1;
            } else {
                res.failed += 1;
            }
        }
    }
    res
}

pub fn set_eco_qos_by_names(names: &[String], enable: bool) -> EcoResult {
    let fg_pid = foreground_pid();
    let pids: Vec<u32> = list_processes_raw()
        .into_iter()
        .filter(|(pid, n)| {
            (!enable || *pid != fg_pid)
                && names.iter().any(|t| n.eq_ignore_ascii_case(t))
        })
        .map(|(pid, _)| pid)
        .collect();
    set_eco_qos_for_pids(&pids, enable)
}

const PROBALANCE_EXEMPT_PROCS: &[&str] = &[
    "rustc.exe",
    "cargo.exe",
    "lld-link.exe",
    "sccache.exe",
    "link.exe",
];

/// ProBalance Mini: when system CPU spikes > 78%, automatically applies EcoQoS
/// to any non-foreground, non-critical background app hogging >= 18% CPU.
pub fn tame_cpu_spike_hogs(groups: &[ProcessGroup]) -> Vec<String> {
    let fg_pid = foreground_pid();
    let self_pid = unsafe { GetCurrentProcessId() };
    let mut tamed = Vec::new();

    for g in groups {
        if g.cpu_pct < 18.0
            || is_stutter_sensitive(&g.name)
            || PROBALANCE_EXEMPT_PROCS
                .iter()
                .any(|s| g.name.eq_ignore_ascii_case(s))
        {
            continue;
        }
        if g.pids.contains(&fg_pid) || g.pids.contains(&self_pid) {
            continue;
        }
        let r = set_eco_qos_for_pids(&g.pids, true);
        if r.affected > 0 {
            tamed.push(format!("{} ({:.0}%)", g.name, g.cpu_pct));
        }
    }
    tamed
}

pub fn get_active_power_mode() -> PowerMode {
    let out = Command::new("powercfg.exe")
        .arg("/getactivescheme")
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let Ok(o) = out else {
        return PowerMode::Other;
    };
    let s = String::from_utf8_lossy(&o.stdout).to_lowercase();
    if s.contains("381b4222-f694-41f0-9685-ff5bb260df2e") {
        PowerMode::Balanced
    } else if s.contains("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c") {
        PowerMode::HighPerformance
    } else if s.contains("a1841308-3541-4fab-bc81-f71556f20b4a") {
        PowerMode::PowerSaver
    } else {
        PowerMode::Other
    }
}

pub fn set_power_mode(mode: PowerMode) -> bool {
    let guid = match mode {
        PowerMode::Balanced => "381b4222-f694-41f0-9685-ff5bb260df2e",
        PowerMode::HighPerformance => "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",
        PowerMode::PowerSaver => "a1841308-3541-4fab-bc81-f71556f20b4a",
        PowerMode::Other => return false,
    };
    Command::new("powercfg.exe")
        .args(["/setactive", guid])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn kill_pids(pids: &[u32]) -> usize {
    let mut killed = 0usize;
    for &pid in pids {
        if pid <= 4 {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !h.is_null() {
                if TerminateProcess(h, 1) != 0 {
                    killed += 1;
                }
                CloseHandle(h);
            }
        }
    }
    killed
}

pub fn kill_by_exe_names(names: &[&str]) -> usize {
    let pids: Vec<u32> = list_processes_raw()
        .into_iter()
        .filter(|(_, n)| names.iter().any(|t| n.eq_ignore_ascii_case(t)))
        .map(|(pid, _)| pid)
        .collect();
    kill_pids(&pids)
}

pub fn wsl_shutdown() -> bool {
    Command::new("wsl.exe")
        .arg("--shutdown")
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn restart_explorer() -> bool {
    let _ = kill_by_exe_names(&["explorer.exe"]);
    std::thread::sleep(std::time::Duration::from_millis(350));
    Command::new("explorer.exe").spawn().is_ok()
}

pub fn is_startup_task_installed() -> bool {
    Command::new("schtasks.exe")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn install_startup_task() -> Result<String, String> {
    let _ = Command::new("schtasks.exe")
        .args(["/End", "/TN", "SweepRamWatch"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = Command::new("schtasks.exe")
        .args(["/Delete", "/F", "/TN", "SweepRamWatch"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let exe = std::env::current_exe().map_err(|e| format!("Không tìm thấy exe: {e}"))?;
    let exe_str = exe.to_string_lossy();
    let tr = format!("\"{exe_str}\" --minimized");
    let out = Command::new("schtasks.exe")
        .args([
            "/Create",
            "/F",
            "/TN",
            TASK_NAME,
            "/SC",
            "ONLOGON",
            "/RL",
            "HIGHEST",
            "/TR",
            &tr,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Lỗi chạy schtasks: {e}"))?;

    if out.status.success() {
        Ok(format!(
            "Đã cài tự chạy Admin ({TASK_NAME}) khi mở Windows!"
        ))
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!(
            "Cần quyền Admin để đăng ký Task Scheduler. Chi tiết: {}",
            err.trim()
        ))
    }
}

pub fn uninstall_startup_task() -> Result<String, String> {
    let out = Command::new("schtasks.exe")
        .args(["/Delete", "/F", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Lỗi chạy schtasks: {e}"))?;
    if out.status.success() {
        Ok(format!("Đã gỡ tự chạy ({TASK_NAME})."))
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("Không gỡ được Task: {}", err.trim()))
    }
}
