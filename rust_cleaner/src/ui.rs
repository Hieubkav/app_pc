//! Pure Rust + Win32 Native API UI for Rust Cleaner v3 (Bare-Metal).
//! - Double-buffered GDI (0 flicker, 0% idle CPU, 0 OpenGL/WebView2).
//! - First-Frame drawn before background threads / dynamic DLL loads.
//! - UI Virtualization for Process & GPU lists.
//! - Single-Instance + Native System Tray + Global Hotkey (Ctrl+Alt+R) < 1 ms toggle.
//! - Working Set trimmed & BackBuffer freed when hidden to tray.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DT_CENTER, DT_LEFT, DT_RIGHT, EndPaint, HDC, InvalidateRect, PAINTSTRUCT,
    UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::EM_SETCUEBANNER;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, ReleaseCapture, SetCapture,
    TRACKMOUSEEVENT, TME_LEAVE, TrackMouseEvent, UnregisterHotKey,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    ES_AUTOHSCROLL, GetClientRect, GetForegroundWindow, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, GWLP_USERDATA, HICON, IDC_ARROW,
    IMAGE_ICON, IsWindowVisible, KillTimer, LR_DEFAULTSIZE, LR_SHARED, LoadCursorW, LoadImageW,
    MSG, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN,
    SW_HIDE, SW_RESTORE, SW_SHOW, SendMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY,
    WM_DPICHANGED, WM_ENDSESSION, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_HOTKEY, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
    WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_CLIENTEDGE,
    WS_OVERLAPPEDWINDOW, WS_TABSTOP, MINMAXINFO,
};

use crate::config::{
    self, AppConfig, BIT_AUTO_FREEZE, BIT_CLEAN_DEV_CACHE, BIT_CLEAN_TEMP, BIT_COMBINE_MEM,
    BIT_ECO_QOS, BIT_FG_BOOST, BIT_FLUSH_FILE_CACHE, BIT_FLUSH_REGISTRY, BIT_GUARD_ECO_QOS,
    BIT_GUARD_ENABLED, BIT_KILL_EDGE, BIT_KILL_ZALO, BIT_PROBALANCE, BIT_PURGE_STANDBY,
    BIT_RESTART_EXPLORER, BIT_SKIP_FG, BIT_TRIM_WS, BIT_WSL_SHUTDOWN, ECO_TARGETS,
};
use crate::dyn_win::{self, to_wide};
use crate::engine::{self, RunReport};
use crate::freezer::FreezeManager;
use crate::gdi::{
    self, ACCENT_BRIGHT, AMBER_SOFT, BG_CANVAS, BackBuffer, ICE_TEXT, ROSE_SOFT, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY, ThemeGdi, pt_in, rect, s,
};
use crate::gpu::{self, GpuAppEntry, GpuPref, NvidiaStats};
use crate::tray::{
    NativeTray, TRAY_CMD_CLEAN, TRAY_CMD_ECO, TRAY_CMD_QUIT, TRAY_CMD_SHOW, TRAY_CMD_TOGGLE_GUARD,
    WM_APP_TRAY,
};
use crate::win_sys::{
    self, CpuTracker, MemoryStats, PowerMode, ProcessCpuTracker, ProcessGroup, WINDOW_CLASS,
    WINDOW_TITLE, WM_APP_WAKE,
};

const WM_APP_POST_INIT: u32 = WM_APP + 3;
const WM_APP_WORKER_DONE: u32 = WM_APP + 4;
const WM_APP_TELEMETRY: u32 = WM_APP + 5;
const WM_APP_INIT_DONE: u32 = WM_APP + 6;
const WM_APP_GPU_DONE: u32 = WM_APP + 7;

const TIMER_IDLE_TRIM: usize = 701;
const HOTKEY_TOGGLE_ID: i32 = 1;
const IDC_SEARCH_EDIT: usize = 2001;
const WM_MOUSELEAVE: u32 = 0x02A3;
const EN_CHANGE: u32 = 0x0300;
const WM_SETFONT: u32 = 0x0030;
const WM_SETICON: u32 = 0x0080;
const ICON_BIG: usize = 1;
const ICON_SMALL: usize = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Optimize,
    Processes,
    GpuRouter,
    GuardAndLog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Ram,
    Cpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SliderKind {
    ThresholdGb,
    IntervalSec,
    CooldownSec,
    FreezeIdleMin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitAction {
    None,
    Tab(ActiveTab),
    HideToTray,
    ElevateAdmin,
    ResumeAllFrozen,
    RunFullClean,
    RunEcoOnly(bool),
    PresetFast,
    PresetDeep,
    SwitchPower(PowerMode),
    ToggleFlag(u8),
    ToggleEco(usize),
    SortProc(SortBy),
    ProcTrim(usize),
    ProcEco(usize),
    ProcFreezeToggle(usize),
    ProcKill(usize),
    GpuSplitLoad,
    GpuAddExe,
    GpuCleanupDead,
    GpuRefresh,
    GpuSet(usize, GpuPref),
    ToggleStartupTask,
    RefreshLogs,
    Slider(SliderKind),
}

struct HitItem {
    rect: RECT,
    action: HitAction,
}

struct SharedState {
    config: AppConfig,
    mem: MemoryStats,
    cpu_pct: f32,
    processes: Vec<ProcessGroup>,
    freezer: FreezeManager,
    last_report: Option<RunReport>,
    status_toast: Option<(String, bool, Instant)>,
    logs: Vec<String>,
    guard_last_trigger: Option<Instant>,
    probalance_last_tame: Option<Instant>,
    startup_installed: bool,
    power_mode: PowerMode,
    is_admin: bool,
    gpu_apps: Vec<GpuAppEntry>,
    nvidia_stats: NvidiaStats,
}

struct AppState {
    hwnd: HWND,
    hinstance: HINSTANCE,
    app_icon: HICON,
    gdi: ThemeGdi,
    back: BackBuffer,
    tray: NativeTray,
    shared: Arc<Mutex<SharedState>>,
    busy: Arc<AtomicBool>,
    quit_flag: Arc<AtomicBool>,
    visible_flag: Arc<AtomicBool>,
    gpu_poll_active: Arc<AtomicBool>,

    active_tab: ActiveTab,
    proc_sort: SortBy,
    proc_filter_lower: String,
    proc_scroll: i32,
    gpu_scroll: i32,
    log_scroll: i32,
    search_hwnd: HWND,
    search_visible: bool,

    hits: Vec<HitItem>,
    hover_action: HitAction,
    dragging_slider: Option<(SliderKind, RECT)>,
    tracking_mouse: bool,
    start_minimized: bool,
    deferred_done: bool,
    last_tooltip_update: Instant,
    first_frame_us: u64,
    t_start: Instant,
    report_startup_bench: bool,
    cached_proc_order: Vec<usize>,
    cached_content_rect: RECT,
    max_scroll_cache: i32,
    total_ram_gb: f64,
}

#[inline]
unsafe fn get_state(hwnd: HWND) -> Option<&'static mut AppState> {
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut AppState;
    if p.is_null() {
        None
    } else {
        Some(unsafe { &mut *p })
    }
}

pub fn run_app(start_minimized: bool, t_start: Instant) {
    let report_startup = std::env::args().any(|a| a == "--bench-startup");

    let t0_cfg = t_start.elapsed().as_micros();
    let (cfg, initial_hash) = config::load_config();
    let t1_mem = t_start.elapsed().as_micros();
    let mem = win_sys::get_memory_stats();
    let t2_icon = t_start.elapsed().as_micros();
    let total_ram_gb = mem.total_gb().max(8.0);

    let hinstance = unsafe { GetModuleHandleW(null()) };
    let class_w = to_wide(WINDOW_CLASS);
    let title_w = to_wide(WINDOW_TITLE);

    // Icon loaded lazily in finish_deferred_init() so First Frame skips PNG-ICO decode (~8-10ms saved!)
    let app_icon: HICON = null_mut();
    let t3_wc = t_start.elapsed().as_micros();

    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: app_icon,
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_w.as_ptr(),
        hIconSm: app_icon,
    };
    unsafe { RegisterClassExW(&wc) };

    let sys_dpi = unsafe { GetDpiForSystem() }.max(96);
    let win_w = s(980, sys_dpi);
    let win_h = s(748, sys_dpi);
    let sx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let win_w = win_w.min((sx - 24).max(760));
    let win_h = win_h.min((sy - 48).max(580));
    let pos_x = if sx > win_w { (sx - win_w) / 2 } else { CW_USEDEFAULT };
    let pos_y = if sy > win_h { (sy - win_h) / 2 } else { CW_USEDEFAULT };

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_w.as_ptr(),
            title_w.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            pos_x,
            pos_y,
            win_w,
            win_h,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        )
    };
    if hwnd.is_null() {
        return;
    }

    if !app_icon.is_null() {
        unsafe {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG, app_icon as isize);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL, app_icon as isize);
        }
    }

    let t4_hwnd = t_start.elapsed().as_micros();
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let gdi = unsafe { ThemeGdi::new(dpi) };
    let t5_gdi = t_start.elapsed().as_micros();

    let shared = Arc::new(Mutex::new(SharedState {
        config: cfg,
        mem,
        cpu_pct: 0.0,
        processes: Vec::new(),
        freezer: FreezeManager::default(),
        last_report: None,
        status_toast: None,
        logs: Vec::new(),
        guard_last_trigger: None,
        probalance_last_tame: None,
        startup_installed: false,
        power_mode: PowerMode::Balanced,
        is_admin: false,
        gpu_apps: Vec::new(),
        nvidia_stats: NvidiaStats::default(),
    }));

    let state = Box::new(AppState {
        hwnd,
        hinstance,
        app_icon,
        gdi,
        back: BackBuffer::new(),
        tray: NativeTray::new(),
        shared,
        busy: Arc::new(AtomicBool::new(false)),
        quit_flag: Arc::new(AtomicBool::new(false)),
        visible_flag: Arc::new(AtomicBool::new(!start_minimized)),
        gpu_poll_active: Arc::new(AtomicBool::new(false)),
        active_tab: ActiveTab::Optimize,
        proc_sort: SortBy::Ram,
        proc_filter_lower: String::new(),
        proc_scroll: 0,
        gpu_scroll: 0,
        log_scroll: 0,
        search_hwnd: null_mut(),
        search_visible: false,
        hits: Vec::with_capacity(64),
        hover_action: HitAction::None,
        dragging_slider: None,
        tracking_mouse: false,
        start_minimized,
        deferred_done: false,
        last_tooltip_update: Instant::now() - Duration::from_secs(10),
        first_frame_us: 0,
        t_start,
        report_startup_bench: report_startup,
        cached_proc_order: Vec::with_capacity(128),
        cached_content_rect: rect(0, 0, 0, 0),
        max_scroll_cache: 0,
        total_ram_gb,
    });

    let state_ptr = Box::into_raw(state);
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
    }

    // 2. Paint First Frame BEFORE any background threads or shell32/advapi32/dwmapi calls!
    let t6_show = t_start.elapsed().as_micros();
    if !start_minimized {
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }
    }
    let first_frame_us = t_start.elapsed().as_micros() as u64;
    unsafe {
        (*state_ptr).first_frame_us = first_frame_us;
        if report_startup {
            println!(
                "STEPS_US: cfg={} mem={} icon={} win={} gdi={} show={} first_frame={}",
                t1_mem - t0_cfg,
                t2_icon - t1_mem,
                t3_wc - t2_icon,
                t4_hwnd - t3_wc,
                t5_gdi - t4_hwnd,
                t6_show - t5_gdi,
                first_frame_us
            );
            println!("FIRST_FRAME_US={first_frame_us}");
        }
    }

    // 3. Kick deferred init (async writer, dynamic DLLs, tray, hotkey, background threads)
    unsafe {
        PostMessageW(hwnd, WM_APP_POST_INIT, initial_hash as usize, 0);
    }

    // 4. Pure event-driven message loop (0% idle CPU!)
    let mut msg: MSG = unsafe { zeroed() };
    loop {
        let ret = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // 5. Clean teardown & durable sync_all
    let state_box = unsafe { Box::from_raw(state_ptr) };
    if let Ok(mut st) = state_box.shared.lock() {
        let _ = st.freezer.resume_all("Thoat app");
    }
    config::shutdown_async_writer();
    let _ = initial_hash;
}

impl AppState {
    unsafe fn finish_deferred_init(&mut self, initial_hash: u64) {
        if self.deferred_done {
            return;
        }
        self.deferred_done = true;

        // Lazy-load multi-res embedded icon after First Frame is already visible!
        if self.app_icon.is_null() {
            let icon = unsafe {
                LoadImageW(
                    self.hinstance,
                    1usize as *const u16,
                    IMAGE_ICON,
                    0,
                    0,
                    LR_DEFAULTSIZE | LR_SHARED,
                ) as HICON
            };
            if !icon.is_null() {
                self.app_icon = icon;
                unsafe {
                    SendMessageW(self.hwnd, WM_SETICON, ICON_BIG, icon as isize);
                    SendMessageW(self.hwnd, WM_SETICON, ICON_SMALL, icon as isize);
                }
            }
        }

        // Async coalescing background writer (0ms UI block)
        config::init_async_writer(initial_hash);

        // Apply Win11 dark title bar + rounded border via dynamic dwmapi.dll
        if !self.start_minimized {
            unsafe { dyn_win::apply_dark_window_chrome(self.hwnd, gdi::BORDER_SUBTLE) };
        }

        // Add Native System Tray via dynamic shell32.dll
        unsafe {
            self.tray
                .add(self.hwnd, self.app_icon, "Rust Cleaner v3 — Auto-Guard đang chạy");
        }

        // Register Global Hotkey Ctrl+Alt+R for < 1 ms instant show/hide!
        unsafe {
            let _ = RegisterHotKey(
                self.hwnd,
                HOTKEY_TOGGLE_ID,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                b'R' as u32,
            );
        }

        // If started minimized, trim RAM right away
        if self.start_minimized {
            unsafe { self.back.destroy() };
            win_sys::trim_self_working_set();
        }

        // Spawn one-shot init thread for non-critical startup probes (privileges, power plan, schtasks, logs)
        let shared_init = Arc::clone(&self.shared);
        let hwnd_raw = self.hwnd as isize;
        thread::spawn(move || {
            win_sys::enable_memory_privileges();
            let is_admin = win_sys::is_elevated();
            let startup_installed = win_sys::is_startup_task_installed();
            let power_mode = win_sys::get_active_power_mode();
            let logs = config::read_recent_logs(80);
            if let Ok(mut st) = shared_init.lock() {
                st.is_admin = is_admin;
                st.startup_installed = startup_installed;
                st.power_mode = power_mode;
                st.logs = logs;
            }
            unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_INIT_DONE, 0, 0) };
        });

        // Spawn dedicated background telemetry + Auto-Guard + ProBalance + Smart Auto-Freeze thread
        let shared_bg = Arc::clone(&self.shared);
        let busy_bg = Arc::clone(&self.busy);
        let quit_bg = Arc::clone(&self.quit_flag);
        let vis_bg = Arc::clone(&self.visible_flag);
        thread::spawn(move || {
            let mut cpu_tracker = CpuTracker::new();
            let mut proc_tracker = ProcessCpuTracker::new();
            let mut last_proc_scan = Instant::now() - Duration::from_secs(10);
            let mut last_guard_check = Instant::now() - Duration::from_secs(60);

            // Initial process snapshot
            let first = proc_tracker.snapshot_groups();
            if let Ok(mut st) = shared_bg.lock() {
                st.processes = first;
            }
            unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_TELEMETRY, 0, 0) };

            while !quit_bg.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(1200));
                if quit_bg.load(Ordering::Relaxed) {
                    break;
                }

                let mem_now = win_sys::get_memory_stats();
                let cpu_now = cpu_tracker.sample();

                let scan_interval = if vis_bg.load(Ordering::Relaxed) { 5 } else { 15 };
                let groups_opt = if last_proc_scan.elapsed() >= Duration::from_secs(scan_interval) {
                    last_proc_scan = Instant::now();
                    Some(proc_tracker.snapshot_groups())
                } else {
                    None
                };

                let mut trigger_guard_cfg: Option<AppConfig> = None;
                let mut probalance_groups: Option<Vec<ProcessGroup>> = None;

                if let Ok(mut st) = shared_bg.lock() {
                    st.mem = mem_now;
                    st.cpu_pct = cpu_now;

                    if let Some(g) = groups_opt {
                        let cfg_clone = st.config.clone();
                        let frozen_now = st.freezer.tick_auto_freeze(&g, &cfg_clone);
                        if !frozen_now.is_empty() {
                            st.status_toast = Some((
                                format!("Auto-Freeze (rảnh): {}", frozen_now.join(", ")),
                                false,
                                Instant::now(),
                            ));
                            st.logs = config::read_recent_logs(80);
                        }
                        st.processes = g;
                    }

                    if st.config.flag(BIT_PROBALANCE) && cpu_now >= 78.0 {
                        let pb_ok = st
                            .probalance_last_tame
                            .map(|t| t.elapsed() >= Duration::from_secs(15))
                            .unwrap_or(true);
                        if pb_ok {
                            st.probalance_last_tame = Some(Instant::now());
                            probalance_groups = Some(st.processes.clone());
                        }
                    }

                    let interval = Duration::from_secs(st.config.guard_interval_sec.max(3) as u64);
                    if st.config.flag(BIT_GUARD_ENABLED) && last_guard_check.elapsed() >= interval {
                        last_guard_check = Instant::now();
                        let cooldown =
                            Duration::from_secs(st.config.guard_cooldown_sec.max(30) as u64);
                        let cooldown_ok = st
                            .guard_last_trigger
                            .map(|t| t.elapsed() >= cooldown)
                            .unwrap_or(true);

                        if cooldown_ok
                            && mem_now.used_gb() >= st.config.guard_threshold_gb()
                            && !busy_bg.load(Ordering::SeqCst)
                        {
                            trigger_guard_cfg = Some(st.config.clone());
                        }
                    }
                }

                if let Some(groups) = probalance_groups {
                    let tamed = win_sys::tame_cpu_spike_hogs(&groups);
                    if !tamed.is_empty() {
                        let ts = dyn_win::local_timestamp();
                        config::append_log_async(format!(
                            "[{ts}] ProBalance (CPU {cpu_now:.0}%) | Ham EcoQoS: {}",
                            tamed.join(", ")
                        ));
                        if let Ok(mut st) = shared_bg.lock() {
                            st.status_toast = Some((
                                format!("ProBalance đã hãm CPU nền: {}", tamed.join(", ")),
                                false,
                                Instant::now(),
                            ));
                        }
                    }
                }

                if let Some(gcfg) = trigger_guard_cfg
                    && busy_bg
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                {
                    let report = engine::execute_auto_guard_clean(&gcfg);
                    if let Ok(mut st) = shared_bg.lock() {
                        let msg = format!(
                            "Auto-Guard tự xả ({}ms): {:.1} → {:.1} GB (-{:.2} GB)",
                            report.elapsed_ms,
                            report.before_used_gb,
                            report.after_used_gb,
                            report.freed_gb()
                        );
                        st.guard_last_trigger = Some(Instant::now());
                        st.last_report = Some(report);
                        st.status_toast = Some((msg, false, Instant::now()));
                        st.mem = win_sys::get_memory_stats();
                    }
                    busy_bg.store(false, Ordering::SeqCst);
                }

                unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_TELEMETRY, 0, 0) };
            }
        });

        // Fast Foreground Auto-Resume & Foreground Boost Watcher (< 150ms wakeup)
        let shared_fg = Arc::clone(&self.shared);
        let quit_fg = Arc::clone(&self.quit_flag);
        thread::spawn(move || {
            while !quit_fg.load(Ordering::Relaxed) {
                let sleep_ms = shared_fg
                    .lock()
                    .map(|s| if s.freezer.frozen_count() > 0 { 120 } else { 550 })
                    .unwrap_or(500);
                thread::sleep(Duration::from_millis(sleep_ms));
                if quit_fg.load(Ordering::Relaxed) {
                    break;
                }
                if let Ok(mut st) = shared_fg.lock() {
                    let boost = st.config.flag(BIT_FG_BOOST);
                    if let Some(msg) = st.freezer.check_foreground_resume(boost) {
                        st.status_toast = Some((msg, false, Instant::now()));
                        unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_TELEMETRY, 0, 0) };
                    }
                }
            }
        });

        if self.report_startup_bench {
            let total_us = self.t_start.elapsed().as_micros();
            println!(
                "STARTUP_REPORT: first_frame_ms={:.2} deferred_init_ms={:.2}",
                self.first_frame_us as f64 / 1000.0,
                total_us as f64 / 1000.0
            );
        }
    }

    unsafe fn ensure_search_edit(&mut self) {
        if !self.search_hwnd.is_null() {
            return;
        }
        let cls = to_wide("EDIT");
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_CLIENTEDGE,
                cls.as_ptr(),
                null(),
                WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                0,
                0,
                100,
                28,
                self.hwnd,
                IDC_SEARCH_EDIT as _,
                self.hinstance,
                null(),
            )
        };
        if !hwnd.is_null() {
            unsafe {
                SendMessageW(hwnd, WM_SETFONT, self.gdi.f_body as usize, 1);
                let cue = to_wide("Tìm nhanh tiến trình (edge, zalo, node...)");
                SendMessageW(hwnd, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);
            }
            self.search_hwnd = hwnd;
        }
    }

    unsafe fn update_search_visibility(&mut self, show: bool, x: i32, y: i32, w: i32, h: i32) {
        if show {
            unsafe {
                self.ensure_search_edit();
                if !self.search_hwnd.is_null() {
                    MoveWindow(self.search_hwnd, x, y, w, h, 1);
                    if !self.search_visible {
                        ShowWindow(self.search_hwnd, SW_SHOW);
                        self.search_visible = true;
                    }
                }
            }
        } else if self.search_visible && !self.search_hwnd.is_null() {
            unsafe { ShowWindow(self.search_hwnd, SW_HIDE) };
            self.search_visible = false;
        }
    }

    unsafe fn show_window_fast(&mut self) {
        self.visible_flag.store(true, Ordering::Release);
        unsafe {
            KillTimer(self.hwnd, TIMER_IDLE_TRIM);
            ShowWindow(self.hwnd, SW_RESTORE);
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    unsafe fn hide_to_tray(&mut self) {
        self.visible_flag.store(false, Ordering::Release);
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
            self.back.destroy();
            SetTimer(self.hwnd, TIMER_IDLE_TRIM, 400, None);
        }
        win_sys::trim_self_working_set();
    }

    unsafe fn toggle_window_hotkey(&mut self) {
        let vis = unsafe { IsWindowVisible(self.hwnd) != 0 };
        let fg = unsafe { GetForegroundWindow() == self.hwnd };
        if vis && fg {
            unsafe { self.hide_to_tray() };
        } else {
            unsafe { self.show_window_fast() };
        }
    }

    unsafe fn update_tray_tooltip_if_due(&mut self) {
        if self.last_tooltip_update.elapsed() < Duration::from_secs(4) {
            return;
        }
        self.last_tooltip_update = Instant::now();
        let tip = if let Ok(st) = self.shared.lock() {
            let guard = if st.config.flag(BIT_GUARD_ENABLED) {
                format!("Auto {:.1}GB", st.config.guard_threshold_gb())
            } else {
                "Auto TẮT".into()
            };
            format!(
                "Rust Cleaner | RAM {:.1}/{:.1} GB ({}%) | CPU {:.0}% | {}",
                st.mem.used_gb(),
                st.mem.total_gb(),
                st.mem.load_pct,
                st.cpu_pct,
                guard
            )
        } else {
            return;
        };
        unsafe { self.tray.set_tooltip(&tip) };
    }

    fn set_toast(&self, msg: String, is_err: bool) {
        if let Ok(mut st) = self.shared.lock() {
            st.status_toast = Some((msg, is_err, Instant::now()));
        }
    }

    fn invalidate(&self) {
        if self.visible_flag.load(Ordering::Relaxed) {
            unsafe { InvalidateRect(self.hwnd, null(), 0) };
        }
    }

    fn trigger_full_clean(&self, source: &'static str) {
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let cfg = self
            .shared
            .lock()
            .map(|s| s.config.clone())
            .unwrap_or_default();
        let shared = Arc::clone(&self.shared);
        let busy = Arc::clone(&self.busy);
        let hwnd_raw = self.hwnd as isize;
        self.invalidate();

        thread::spawn(move || {
            let report = engine::execute_tick_clean(&cfg, source);
            if let Ok(mut st) = shared.lock() {
                let msg = format!(
                    "Xong {}ms: {:.2} → {:.2} GB (-{:.2} GB)",
                    report.elapsed_ms,
                    report.before_used_gb,
                    report.after_used_gb,
                    report.freed_gb()
                );
                st.last_report = Some(report);
                st.status_toast = Some((msg, false, Instant::now()));
                st.mem = win_sys::get_memory_stats();
            }
            busy.store(false, Ordering::SeqCst);
            unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_WORKER_DONE, 0, 0) };
        });
    }

    fn trigger_eco_only(&self, enable: bool) {
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let cfg = self
            .shared
            .lock()
            .map(|s| s.config.clone())
            .unwrap_or_default();
        let shared = Arc::clone(&self.shared);
        let busy = Arc::clone(&self.busy);
        let hwnd_raw = self.hwnd as isize;
        self.invalidate();

        thread::spawn(move || {
            let res = engine::execute_eco_only(&cfg, enable);
            if let Ok(mut st) = shared.lock() {
                let label = if enable {
                    format!("Đã bật EcoQoS cho {} tiến trình nền", res.affected)
                } else {
                    format!("Đã hoàn tác Priority cho {} tiến trình", res.affected)
                };
                st.status_toast = Some((label, false, Instant::now()));
            }
            busy.store(false, Ordering::SeqCst);
            unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_WORKER_DONE, 0, 0) };
        });
    }

    fn trigger_gpu_poll(&self, discover_apps: bool) {
        if self
            .gpu_poll_active
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let flag = Arc::clone(&self.gpu_poll_active);
        let hwnd_raw = self.hwnd as isize;
        thread::spawn(move || {
            let stats = gpu::query_nvidia_nvml();
            let apps = if discover_apps {
                Some(gpu::discover_gpu_apps())
            } else {
                None
            };
            if let Ok(mut st) = shared.lock() {
                st.nvidia_stats = stats;
                if let Some(a) = apps {
                    st.gpu_apps = a;
                }
            }
            flag.store(false, Ordering::SeqCst);
            unsafe { PostMessageW(hwnd_raw as HWND, WM_APP_GPU_DONE, 0, 0) };
        });
    }

    fn read_search_text(&mut self) {
        if self.search_hwnd.is_null() {
            return;
        }
        let len = unsafe { GetWindowTextLengthW(self.search_hwnd) };
        if len <= 0 {
            self.proc_filter_lower.clear();
            self.proc_scroll = 0;
            return;
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = unsafe { GetWindowTextW(self.search_hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        let text = String::from_utf16_lossy(&buf[..copied.max(0) as usize]);
        self.proc_filter_lower = text.trim().to_ascii_lowercase();
        self.proc_scroll = 0;
    }

    unsafe fn handle_click(&mut self, action: HitAction, click_x: i32, click_rect: RECT) {
        match action {
            HitAction::None => {}
            HitAction::Tab(t) => {
                if self.active_tab != t {
                    self.active_tab = t;
                    self.proc_scroll = 0;
                    self.gpu_scroll = 0;
                    if t == ActiveTab::GpuRouter {
                        let empty = self
                            .shared
                            .lock()
                            .map(|s| s.gpu_apps.is_empty())
                            .unwrap_or(true);
                        self.trigger_gpu_poll(empty);
                    } else if t == ActiveTab::GuardAndLog {
                        if let Ok(mut st) = self.shared.lock() {
                            st.logs = config::read_recent_logs(80);
                        }
                    }
                    self.invalidate();
                }
            }
            HitAction::HideToTray => unsafe { self.hide_to_tray() },
            HitAction::ElevateAdmin => {
                if win_sys::relaunch_as_admin("") {
                    if let Ok(mut st) = self.shared.lock() {
                        let _ = st.freezer.resume_all("UAC relaunch");
                    }
                    self.quit_flag.store(true, Ordering::Release);
                    unsafe { DestroyWindow(self.hwnd) };
                } else {
                    self.set_toast("Bạn đã hủy hộp thoại UAC.".into(), true);
                    self.invalidate();
                }
            }
            HitAction::ResumeAllFrozen => {
                let resumed = self
                    .shared
                    .lock()
                    .map(|mut st| st.freezer.resume_all("Manual"))
                    .unwrap_or(0);
                self.set_toast(format!("Đã rã đông tất cả ({resumed} tiến trình)."), false);
                self.invalidate();
            }
            HitAction::RunFullClean => self.trigger_full_clean("Manual"),
            HitAction::RunEcoOnly(en) => self.trigger_eco_only(en),
            HitAction::PresetFast => {
                if let Ok(mut st) = self.shared.lock() {
                    st.config.apply_fast_preset();
                    config::save_config_async(&st.config);
                }
                self.set_toast("Đã chọn gói Nhanh & Êm (bỏ Combine nặng CPU).".into(), false);
                self.invalidate();
            }
            HitAction::PresetDeep => {
                if let Ok(mut st) = self.shared.lock() {
                    st.config.apply_deep_preset();
                    config::save_config_async(&st.config);
                }
                self.set_toast("Đã chọn gói Xả Sâu (Combine Memory + Dọn Temp).".into(), false);
                self.invalidate();
            }
            HitAction::SwitchPower(target) => {
                if win_sys::set_power_mode(target) {
                    if let Ok(mut st) = self.shared.lock() {
                        st.power_mode = win_sys::get_active_power_mode();
                    }
                    self.set_toast(format!("Đã chuyển nguồn sang: {}", target.label()), false);
                } else {
                    self.set_toast("Không đổi được Power Plan trên máy này.".into(), true);
                }
                self.invalidate();
            }
            HitAction::ToggleFlag(bit) => {
                if let Ok(mut st) = self.shared.lock() {
                    st.config.toggle_flag(bit);
                    config::save_config_async(&st.config);
                }
                self.invalidate();
            }
            HitAction::ToggleEco(idx) => {
                if let Ok(mut st) = self.shared.lock() {
                    st.config.toggle_eco(idx);
                    config::save_config_async(&st.config);
                }
                self.invalidate();
            }
            HitAction::SortProc(sby) => {
                self.proc_sort = sby;
                self.proc_scroll = 0;
                self.invalidate();
            }
            HitAction::ProcTrim(idx) => {
                if let Some((name, pids)) = self.proc_at(idx) {
                    let (ok, _) = win_sys::trim_pids(&pids);
                    self.set_toast(format!("Đã Trim {name} ({ok} proc)"), false);
                    self.invalidate();
                }
            }
            HitAction::ProcEco(idx) => {
                if let Some((name, pids)) = self.proc_at(idx) {
                    let r = win_sys::set_eco_qos_for_pids(&pids, true);
                    self.set_toast(format!("Đã bật EcoQoS cho {name} ({} proc)", r.affected), false);
                    self.invalidate();
                }
            }
            HitAction::ProcFreezeToggle(idx) => {
                let msg = if let Ok(mut st) = self.shared.lock()
                    && let Some(g) = st.processes.get(idx).cloned()
                {
                    if st.freezer.is_frozen(&g.name) {
                        let n = st.freezer.resume_by_name(&g.name, "Manual");
                        (format!("Đã rã đông {} ({n} proc)", g.name), false)
                    } else {
                        match st.freezer.freeze_group(&g, "Manual") {
                            Ok(n) => (
                                format!("Đã đóng băng {} ({n} proc) — click lại app để rã đông!", g.name),
                                false,
                            ),
                            Err(e) => (e, true),
                        }
                    }
                } else {
                    return;
                };
                self.set_toast(msg.0, msg.1);
                self.invalidate();
            }
            HitAction::ProcKill(idx) => {
                if let Some((name, pids)) = self.proc_at(idx) {
                    if let Ok(mut st) = self.shared.lock() {
                        if st.freezer.is_frozen(&name) {
                            let _ = st.freezer.resume_by_name(&name, "Before Kill");
                        }
                    }
                    let k = win_sys::kill_pids(&pids);
                    self.set_toast(format!("Đã tắt {name} ({k} proc)"), false);
                    self.invalidate();
                }
            }
            HitAction::GpuSplitLoad => {
                let ok_cnt = if let Ok(mut st) = self.shared.lock() {
                    let mut c = 0usize;
                    for app in &mut st.gpu_apps {
                        if gpu::set_gpu_preference(&app.exe_path, app.recommended) {
                            app.pref = app.recommended;
                            c += 1;
                        }
                    }
                    c
                } else {
                    0
                };
                self.set_toast(
                    format!("Đã áp dụng Split-Load 2 GPU cho {ok_cnt} app (mở lại app để hiệu lực)."),
                    false,
                );
                self.invalidate();
            }
            HitAction::GpuAddExe => {
                if let Some(picked) = gpu::pick_exe_file_dialog() {
                    if gpu::set_gpu_preference(&picked, GpuPref::NvidiaHighPerf) {
                        if let Ok(mut st) = self.shared.lock() {
                            st.gpu_apps = gpu::discover_gpu_apps();
                        }
                        self.set_toast(format!("Đã gán MX130 2GB cho: {picked}"), false);
                    } else {
                        self.set_toast("Không ghi được DirectX GPU preference.".into(), true);
                    }
                    self.invalidate();
                }
            }
            HitAction::GpuCleanupDead => {
                let removed = gpu::cleanup_dead_gpu_entries();
                if let Ok(mut st) = self.shared.lock() {
                    st.gpu_apps = gpu::discover_gpu_apps();
                }
                self.set_toast(format!("Đã dọn {removed} đường dẫn cũ trong Registry."), false);
                self.invalidate();
            }
            HitAction::GpuRefresh => {
                self.trigger_gpu_poll(true);
            }
            HitAction::GpuSet(idx, pref) => {
                let toast = if let Ok(mut st) = self.shared.lock()
                    && let Some(app) = st.gpu_apps.get_mut(idx)
                {
                    if app.pref != pref && gpu::set_gpu_preference(&app.exe_path, pref) {
                        app.pref = pref;
                        let lbl = match pref {
                            GpuPref::Auto => "Tự động",
                            GpuPref::IntelPowerSaving => "Intel iGPU",
                            GpuPref::NvidiaHighPerf => "MX130 2GB",
                        };
                        Some(format!("Đã gán {} → {lbl} (mở lại app để áp dụng)", app.display_name))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(m) = toast {
                    self.set_toast(m, false);
                }
                self.invalidate();
            }
            HitAction::ToggleStartupTask => {
                let (is_admin, installed) = self
                    .shared
                    .lock()
                    .map(|s| (s.is_admin, s.startup_installed))
                    .unwrap_or((false, false));
                if !is_admin {
                    self.set_toast("Hãy bấm 'Cấp quyền Admin' góc trên trước!".into(), true);
                } else {
                    let res = if installed {
                        win_sys::uninstall_startup_task()
                    } else {
                        win_sys::install_startup_task()
                    };
                    match res {
                        Ok(msg) => {
                            if let Ok(mut st) = self.shared.lock() {
                                st.startup_installed = win_sys::is_startup_task_installed();
                            }
                            self.set_toast(msg, false);
                        }
                        Err(e) => self.set_toast(e, true),
                    }
                }
                self.invalidate();
            }
            HitAction::RefreshLogs => {
                if let Ok(mut st) = self.shared.lock() {
                    st.logs = config::read_recent_logs(80);
                }
                self.invalidate();
            }
            HitAction::Slider(kind) => {
                self.dragging_slider = Some((kind, click_rect));
                unsafe { SetCapture(self.hwnd) };
                self.apply_slider_drag(kind, &click_rect, click_x);
            }
        }
    }

    fn apply_slider_drag(&mut self, kind: SliderKind, r: &RECT, x: i32) {
        let w = (r.right - r.left).max(1) as f64;
        let ratio = ((x - r.left) as f64 / w).clamp(0.0, 1.0);
        if let Ok(mut st) = self.shared.lock() {
            match kind {
                SliderKind::ThresholdGb => {
                    let max_gb = (self.total_ram_gb - 1.0).max(8.0);
                    let val = 6.0 + ratio * (max_gb - 6.0);
                    let stepped = (val * 2.0).round() / 2.0; // 0.5 GB step
                    st.config.guard_threshold_x10 = (stepped * 10.0).round() as u16;
                }
                SliderKind::IntervalSec => {
                    let val = 3.0 + ratio * (60.0 - 3.0);
                    st.config.guard_interval_sec = val.round().clamp(3.0, 60.0) as u16;
                }
                SliderKind::CooldownSec => {
                    let val = 30.0 + ratio * (600.0 - 30.0);
                    let stepped = (val / 15.0).round() * 15.0;
                    st.config.guard_cooldown_sec = stepped.clamp(30.0, 600.0) as u16;
                }
                SliderKind::FreezeIdleMin => {
                    let val = 2.0 + ratio * (30.0 - 2.0);
                    st.config.auto_freeze_idle_min = val.round().clamp(2.0, 30.0) as u16;
                }
            }
            config::save_config_async(&st.config);
        }
        self.invalidate();
    }

    fn proc_at(&self, idx: usize) -> Option<(String, Vec<u32>)> {
        self.shared
            .lock()
            .ok()
            .and_then(|s| s.processes.get(idx).map(|g| (g.name.clone(), g.pids.clone())))
    }

    unsafe fn paint(&mut self, screen_dc: HDC) {
        let mut client: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut client) };
        let cw = client.right - client.left;
        let ch = client.bottom - client.top;
        if cw <= 0 || ch <= 0 {
            return;
        }

        let dpi = self.gdi.dpi;
        let hdc = unsafe { self.back.ensure(screen_dc, cw, ch) };
        self.hits.clear();

        // Snapshot shared state cleanly (unlock immediately before GDI draw!)
        let is_busy = self.busy.load(Ordering::Acquire);
        let (
            cfg,
            mem,
            cpu_pct,
            last_report,
            toast,
            is_admin,
            startup_installed,
            power_mode,
            frozen_count,
            nvidia_stats,
        ) = {
            let st = self.shared.lock().unwrap();
            self.total_ram_gb = st.mem.total_gb().max(8.0);
            (
                st.config.clone(),
                st.mem,
                st.cpu_pct,
                st.last_report.clone(),
                st.status_toast.clone(),
                st.is_admin,
                st.startup_installed,
                st.power_mode,
                st.freezer.frozen_count(),
                st.nvidia_stats.clone(),
            )
        };

        let pad = s(18, dpi);
        let header_h = s(146, dpi);
        let footer_h = s(60, dpi);

        // Background canvas
        unsafe { self.gdi.fill_rect(hdc, &client, self.gdi.br_canvas) };

        // ================= HEADER SHELL =================
        let header_r = rect(0, 0, cw, header_h);
        unsafe {
            self.gdi.fill_rect(hdc, &header_r, self.gdi.br_shell);
            self.gdi.hline(hdc, 0, cw, header_h - 1, self.gdi.pen_border);
        }

        // Row 1: Brand + Admin pill + Frozen chip + Segmented Tabs + Hide button
        let row1_y = s(12, dpi);
        let row1_h = s(32, dpi);
        let brand_r = rect(pad, row1_y, pad + s(116, dpi), row1_y + row1_h);
        unsafe {
            self.gdi
                .text(hdc, "Rust Cleaner", &brand_r, self.gdi.f_brand, TEXT_PRIMARY, DT_LEFT);
        }

        let mut left_x = brand_r.right + s(6, dpi);
        if is_admin {
            let adm_r = rect(left_x, row1_y + s(4, dpi), left_x + s(68, dpi), row1_y + row1_h - s(4, dpi));
            unsafe {
                self.gdi.text(hdc, "● Admin", &adm_r, self.gdi.f_small_bold, ACCENT_BRIGHT, DT_LEFT);
            }
            left_x = adm_r.right + s(6, dpi);
        } else {
            let adm_r = rect(left_x, row1_y + s(3, dpi), left_x + s(134, dpi), row1_y + row1_h - s(3, dpi));
            let hovered = self.is_hovered(HitAction::ElevateAdmin);
            unsafe {
                self.gdi.round_box(
                    hdc,
                    &adm_r,
                    s(6, dpi),
                    if hovered { self.gdi.br_hover } else { self.gdi.br_amber_tint },
                    Some(self.gdi.pen_amber),
                );
                self.gdi.text(hdc, "▲ Cấp quyền Admin", &adm_r, self.gdi.f_small_bold, AMBER_SOFT, DT_CENTER);
            }
            self.hits.push(HitItem { rect: adm_r, action: HitAction::ElevateAdmin });
            left_x = adm_r.right + s(8, dpi);
        }

        if frozen_count > 0 {
            let fr_lbl = format!("Đóng băng: {frozen_count} · Rã đông");
            let fr_r = rect(left_x, row1_y + s(3, dpi), left_x + s(150, dpi), row1_y + row1_h - s(3, dpi));
            unsafe {
                self.gdi.round_box(hdc, &fr_r, s(6, dpi), self.gdi.br_ice_bg, Some(self.gdi.pen_ice));
                self.gdi.text(hdc, &fr_lbl, &fr_r, self.gdi.f_small_bold, ICE_TEXT, DT_CENTER);
            }
            self.hits.push(HitItem { rect: fr_r, action: HitAction::ResumeAllFrozen });
        }

        // Right side: Hide button + Segmented Tabs
        let hide_w = s(106, dpi);
        let hide_r = rect(cw - pad - hide_w, row1_y + s(2, dpi), cw - pad, row1_y + row1_h - s(2, dpi));
        let hide_hov = self.is_hovered(HitAction::HideToTray);
        unsafe {
            self.gdi.round_box(
                hdc,
                &hide_r,
                s(6, dpi),
                if hide_hov { self.gdi.br_hover } else { self.gdi.br_card },
                Some(self.gdi.pen_border),
            );
            self.gdi.text(hdc, "Ẩn xuống khay", &hide_r, self.gdi.f_small_bold, TEXT_SECONDARY, DT_CENTER);
        }
        self.hits.push(HitItem { rect: hide_r, action: HitAction::HideToTray });

        let tab_w = s(78, dpi);
        let tab_gap = s(2, dpi);
        let tab_pad = s(3, dpi);
        let seg_w = tab_w * 4 + tab_gap * 3 + tab_pad * 2;
        let seg_r = rect(hide_r.left - s(10, dpi) - seg_w, row1_y + s(1, dpi), hide_r.left - s(10, dpi), row1_y + row1_h - s(1, dpi));
        unsafe {
            self.gdi.round_box(hdc, &seg_r, s(8, dpi), self.gdi.br_canvas, Some(self.gdi.pen_border));
        }
        let tabs = [
            (ActiveTab::Optimize, "Tối ưu"),
            (ActiveTab::Processes, "Tiến trình"),
            (ActiveTab::GpuRouter, "2 GPU"),
            (ActiveTab::GuardAndLog, "Auto-Guard"),
        ];
        for (i, (tab, label)) in tabs.iter().enumerate() {
            let tx = seg_r.left + tab_pad + (i as i32) * (tab_w + tab_gap);
            let tr = rect(tx, seg_r.top + tab_pad, tx + tab_w, seg_r.bottom - tab_pad);
            let sel = self.active_tab == *tab;
            let hov = self.is_hovered(HitAction::Tab(*tab));
            if sel || hov {
                unsafe {
                    self.gdi.round_box(
                        hdc,
                        &tr,
                        s(6, dpi),
                        if sel { self.gdi.br_subtle } else { self.gdi.br_card },
                        None,
                    );
                }
            }
            unsafe {
                self.gdi.text(
                    hdc,
                    label,
                    &tr,
                    self.gdi.f_small_bold,
                    if sel { TEXT_PRIMARY } else { TEXT_SECONDARY },
                    DT_CENTER,
                );
            }
            self.hits.push(HitItem { rect: tr, action: HitAction::Tab(*tab) });
        }

        // Row 2: Live Telemetry Cards (RAM + CPU)
        let card_y = row1_y + row1_h + s(12, dpi);
        let card_h = s(78, dpi);
        let col_gap = s(12, dpi);
        let col_w = (cw - pad * 2 - col_gap) / 2;

        // RAM Card
        let ram_card = rect(pad, card_y, pad + col_w, card_y + card_h);
        unsafe {
            self.gdi.round_box(hdc, &ram_card, s(10, dpi), self.gdi.br_card, Some(self.gdi.pen_border));
        }
        let inner_p = s(14, dpi);
        let ram_ratio = (mem.used_gb() / mem.total_gb().max(1.0)).clamp(0.0, 1.0) as f32;
        let g_on = cfg.flag(BIT_GUARD_ENABLED);
        let thr_ratio = (cfg.guard_threshold_gb() / mem.total_gb().max(1.0)).clamp(0.05, 0.98) as f32;
        let ram_col = gdi::metric_color(ram_ratio);

        unsafe {
            self.gdi.text(
                hdc,
                "Bộ nhớ RAM",
                &rect(ram_card.left + inner_p, ram_card.top + s(8, dpi), ram_card.left + s(140, dpi), ram_card.top + s(30, dpi)),
                self.gdi.f_small_bold,
                TEXT_SECONDARY,
                DT_LEFT,
            );
            let ram_val = format!("{:.1} / {:.1} GB  ({}%)", mem.used_gb(), mem.total_gb(), mem.load_pct);
            self.gdi.text(
                hdc,
                &ram_val,
                &rect(ram_card.left + s(120, dpi), ram_card.top + s(6, dpi), ram_card.right - inner_p, ram_card.top + s(32, dpi)),
                self.gdi.f_mono_lg,
                ram_col,
                DT_RIGHT,
            );
            let m_rect = rect(ram_card.left + inner_p, ram_card.top + s(38, dpi), ram_card.right - inner_p, ram_card.top + s(46, dpi));
            self.gdi.meter(hdc, &m_rect, ram_ratio, if g_on { Some(thr_ratio) } else { None });
            let sub_l = format!("Trống {:.1} GB  ·  Cache {:.1} GB", mem.avail_gb(), mem.cache_gb());
            self.gdi.text(
                hdc,
                &sub_l,
                &rect(ram_card.left + inner_p, ram_card.top + s(51, dpi), ram_card.right - s(135, dpi), ram_card.bottom - s(6, dpi)),
                self.gdi.f_small,
                TEXT_SECONDARY,
                DT_LEFT,
            );
            let sub_r = if g_on {
                format!("Mốc {:.1}GB ({}s)", cfg.guard_threshold_gb(), cfg.guard_interval_sec)
            } else {
                "Auto-Guard tắt".into()
            };
            self.gdi.text(
                hdc,
                &sub_r,
                &rect(ram_card.right - s(140, dpi), ram_card.top + s(51, dpi), ram_card.right - inner_p, ram_card.bottom - s(6, dpi)),
                self.gdi.f_small,
                if g_on { ACCENT_BRIGHT } else { TEXT_MUTED },
                DT_RIGHT,
            );
        }

        // CPU Card
        let cpu_card = rect(ram_card.right + col_gap, card_y, cw - pad, card_y + card_h);
        unsafe {
            self.gdi.round_box(hdc, &cpu_card, s(10, dpi), self.gdi.br_card, Some(self.gdi.pen_border));
        }
        let cpu_ratio = (cpu_pct / 100.0).clamp(0.0, 1.0);
        let cpu_col = gdi::metric_color(cpu_ratio);
        let pb_on = cfg.flag(BIT_PROBALANCE);

        unsafe {
            self.gdi.text(
                hdc,
                "CPU & Điều tiết",
                &rect(cpu_card.left + inner_p, cpu_card.top + s(8, dpi), cpu_card.left + s(160, dpi), cpu_card.top + s(30, dpi)),
                self.gdi.f_small_bold,
                TEXT_SECONDARY,
                DT_LEFT,
            );
            let cpu_val = format!("{:.1}%", cpu_pct);
            self.gdi.text(
                hdc,
                &cpu_val,
                &rect(cpu_card.right - s(120, dpi), cpu_card.top + s(6, dpi), cpu_card.right - inner_p, cpu_card.top + s(32, dpi)),
                self.gdi.f_mono_lg,
                cpu_col,
                DT_RIGHT,
            );
            let cm_rect = rect(cpu_card.left + inner_p, cpu_card.top + s(38, dpi), cpu_card.right - inner_p, cpu_card.top + s(46, dpi));
            self.gdi.meter(hdc, &cm_rect, cpu_ratio, if pb_on { Some(0.78) } else { None });
            self.gdi.text(
                hdc,
                if pb_on { "ProBalance: Bật (>78% tự hãm)" } else { "ProBalance: Tắt" },
                &rect(cpu_card.left + inner_p, cpu_card.top + s(51, dpi), cpu_card.left + s(210, dpi), cpu_card.bottom - s(6, dpi)),
                self.gdi.f_small,
                if pb_on { ACCENT_BRIGHT } else { TEXT_MUTED },
                DT_LEFT,
            );
            let pwr_txt = format!("Nguồn: {}", power_mode.label());
            self.gdi.text(
                hdc,
                &pwr_txt,
                &rect(cpu_card.left + s(195, dpi), cpu_card.top + s(51, dpi), cpu_card.right - inner_p, cpu_card.bottom - s(6, dpi)),
                self.gdi.f_small,
                if power_mode == PowerMode::HighPerformance { AMBER_SOFT } else { TEXT_SECONDARY },
                DT_RIGHT,
            );
        }

        // ================= FOOTER STICKY BAR =================
        let footer_r = rect(0, ch - footer_h, cw, ch);
        unsafe {
            self.gdi.fill_rect(hdc, &footer_r, self.gdi.br_shell);
            self.gdi.hline(hdc, 0, cw, footer_r.top, self.gdi.pen_border);
        }
        let btn_y = footer_r.top + s(11, dpi);
        let btn_h = s(38, dpi);

        // Primary CTA
        let cta_r = rect(pad, btn_y, pad + s(198, dpi), btn_y + btn_h);
        unsafe {
            self.gdi.round_box(
                hdc,
                &cta_r,
                s(8, dpi),
                if is_busy { self.gdi.br_muted } else { self.gdi.br_accent },
                None,
            );
            self.gdi.text(
                hdc,
                if is_busy { "Đang tối ưu..." } else { "Giựt RAM & Hãm CPU" },
                &cta_r,
                self.gdi.f_heading,
                gdi::ACCENT_DARK,
                DT_CENTER,
            );
        }
        if !is_busy {
            self.hits.push(HitItem { rect: cta_r, action: HitAction::RunFullClean });
        }

        // Secondary CTA
        let eco_r = rect(cta_r.right + s(8, dpi), btn_y, cta_r.right + s(116, dpi), btn_y + btn_h);
        unsafe {
            self.gdi.round_box(
                hdc,
                &eco_r,
                s(8, dpi),
                if self.is_hovered(HitAction::RunEcoOnly(true)) { self.gdi.br_hover } else { self.gdi.br_card },
                Some(self.gdi.pen_border),
            );
            self.gdi.text(hdc, "Hãm CPU nền", &eco_r, self.gdi.f_body, TEXT_PRIMARY, DT_CENTER);
        }
        if !is_busy {
            self.hits.push(HitItem { rect: eco_r, action: HitAction::RunEcoOnly(true) });
        }

        // Tertiary Ghost
        let undo_r = rect(eco_r.right + s(6, dpi), btn_y, eco_r.right + s(104, dpi), btn_y + btn_h);
        unsafe {
            if self.is_hovered(HitAction::RunEcoOnly(false)) {
                self.gdi.round_box(hdc, &undo_r, s(8, dpi), self.gdi.br_subtle, None);
            }
            self.gdi.text(hdc, "Hoàn tác CPU", &undo_r, self.gdi.f_small_bold, TEXT_SECONDARY, DT_CENTER);
        }
        if !is_busy {
            self.hits.push(HitItem { rect: undo_r, action: HitAction::RunEcoOnly(false) });
        }

        // Footer right status
        let status_r = rect(undo_r.right + s(12, dpi), btn_y, cw - pad, btn_y + btn_h);
        if let Some((msg, is_err, ts)) = &toast
            && ts.elapsed() < Duration::from_secs(18)
        {
            unsafe {
                self.gdi.text(
                    hdc,
                    msg,
                    &status_r,
                    self.gdi.f_small_bold,
                    if *is_err { ROSE_SOFT } else { ACCENT_BRIGHT },
                    DT_RIGHT,
                );
            }
        } else if let Some(rep) = &last_report {
            let txt = format!(
                "Gần nhất: -{:.2} GB ({}ms · {})",
                rep.freed_gb(),
                rep.elapsed_ms,
                &rep.timestamp[11..]
            );
            unsafe {
                self.gdi.text(hdc, &txt, &status_r, self.gdi.f_mono, TEXT_SECONDARY, DT_RIGHT);
            }
        } else {
            let txt = format!("Pure Win32 · Hotkey Ctrl+Alt+R · First Frame {}µs", self.first_frame_us);
            unsafe {
                self.gdi.text(hdc, &txt, &status_r, self.gdi.f_small, TEXT_MUTED, DT_RIGHT);
            }
        }

        // ================= CENTRAL CONTENT =================
        let content_r = rect(pad, header_h + s(12, dpi), cw - pad, footer_r.top - s(10, dpi));
        self.cached_content_rect = content_r;

        match self.active_tab {
            ActiveTab::Optimize => {
                unsafe { self.update_search_visibility(false, 0, 0, 0, 0) };
                unsafe { self.paint_optimize_tab(hdc, content_r, &cfg, power_mode) };
            }
            ActiveTab::Processes => {
                unsafe { self.paint_processes_tab(hdc, content_r) };
            }
            ActiveTab::GpuRouter => {
                unsafe { self.update_search_visibility(false, 0, 0, 0, 0) };
                unsafe { self.paint_gpu_tab(hdc, content_r, &nvidia_stats) };
            }
            ActiveTab::GuardAndLog => {
                unsafe { self.update_search_visibility(false, 0, 0, 0, 0) };
                unsafe { self.paint_guard_tab(hdc, content_r, &cfg, startup_installed) };
            }
        }

        // Blit finished offscreen frame atomically (0 flicker!)
        unsafe { self.back.blit_to(screen_dc) };
    }

    unsafe fn paint_optimize_tab(&mut self, hdc: HDC, area: RECT, cfg: &AppConfig, power_mode: PowerMode) {
        let dpi = self.gdi.dpi;
        let top_h = s(28, dpi);

        // Quick preset strip
        let lbl_r = rect(area.left, area.top, area.left + s(96, dpi), area.top + top_h);
        unsafe {
            self.gdi.text(hdc, "Chế độ nhanh:", &lbl_r, self.gdi.f_small_bold, TEXT_SECONDARY, DT_LEFT);
        }
        let p1 = rect(lbl_r.right + s(4, dpi), area.top + s(1, dpi), lbl_r.right + s(148, dpi), area.top + top_h - s(1, dpi));
        let p2 = rect(p1.right + s(8, dpi), area.top + s(1, dpi), p1.right + s(134, dpi), area.top + top_h - s(1, dpi));
        unsafe {
            self.draw_pill(hdc, p1, "Nhanh & Êm (~0.25s)", false, HitAction::PresetFast);
            self.draw_pill(hdc, p2, "Xả Sâu (Tối đa GB)", false, HitAction::PresetDeep);
        }

        let (pwr_lbl, pwr_mode, pwr_active) = if power_mode == PowerMode::HighPerformance {
            ("Chuyển nguồn Cân bằng (hạ nhiệt)", PowerMode::Balanced, true)
        } else {
            ("Bật Hiệu năng cao", PowerMode::HighPerformance, false)
        };
        let pw_w = if pwr_active { s(222, dpi) } else { s(138, dpi) };
        let pw_r = rect(area.right - pw_w, area.top + s(1, dpi), area.right, area.top + top_h - s(1, dpi));
        unsafe {
            self.draw_pill(hdc, pw_r, pwr_lbl, pwr_active, HitAction::SwitchPower(pwr_mode));
        }

        // Gather process counts for badges
        let proc_summary: Vec<(String, usize, f64)> = self
            .shared
            .lock()
            .map(|st| {
                st.processes
                    .iter()
                    .map(|g| (g.name_lower.clone(), g.pids.len(), g.ram_bytes as f64 / 1_048_576.0))
                    .collect()
            })
            .unwrap_or_default();

        let lookup_mb = |exe: &str| -> (usize, f64) {
            proc_summary
                .iter()
                .find(|(n, _, _)| n.eq_ignore_ascii_case(exe))
                .map(|(_, c, mb)| (*c, *mb))
                .unwrap_or((0, 0.0))
        };

        let col_gap = s(12, dpi);
        let col_w = (area.right - area.left - col_gap) / 2;
        let deck_y = area.top + top_h + s(10, dpi);
        let row_h = s(27, dpi);
        let card_pad = s(12, dpi);
        let hdr_h = s(22, dpi);

        // LEFT TOP: Giựt RAM Kernel (6 toggles)
        let lt_h = card_pad * 2 + hdr_h + s(4, dpi) + row_h * 6;
        let lt_r = rect(area.left, deck_y, area.left + col_w, deck_y + lt_h);
        unsafe {
            self.draw_card(hdc, lt_r, "Giựt RAM Kernel", "An toàn · Không đóng app");
        }
        let mut ry = lt_r.top + card_pad + hdr_h + s(4, dpi);
        for (bit, label, hint) in [
            (BIT_TRIM_WS, "Cắt RAM nhàn rỗi mọi app", "Song song 8 luồng"),
            (BIT_SKIP_FG, "Giữ mượt app đang mở", "Bỏ qua cửa sổ chính"),
            (BIT_FLUSH_FILE_CACHE, "Xả System File Cache", "Thêm 0.5–1.5 GB"),
            (BIT_PURGE_STANDBY, "Xả Standby & Modified List", "Thay RAMMap"),
            (BIT_FLUSH_REGISTRY, "Dọn Registry & DNS Cache", "Nhẹ & tức thì"),
            (BIT_COMBINE_MEM, "Gộp trang nhớ trùng (Sâu)", "Tốn ~1.5s"),
        ] {
            let rr = rect(lt_r.left + s(6, dpi), ry, lt_r.right - s(6, dpi), ry + row_h);
            unsafe {
                self.draw_toggle_row(hdc, rr, cfg.flag(bit), label, hint, false, HitAction::ToggleFlag(bit));
            }
            ry += row_h;
        }

        // LEFT BOTTOM: Kill nhanh & Dọn rác (6 toggles)
        let lb_y = lt_r.bottom + s(10, dpi);
        let lb_h = card_pad * 2 + hdr_h + s(4, dpi) + row_h * 6;
        let lb_r = rect(area.left, lb_y, area.left + col_w, lb_y + lb_h);
        unsafe {
            self.draw_card(hdc, lb_r, "Kill nhanh & Dọn rác", "Mặc định tắt");
        }
        let (_, zalo_mb) = lookup_mb("zalo.exe");
        let (_, edge_mb) = lookup_mb("msedge.exe");
        let zalo_hint = format!("{zalo_mb:.0} MB");
        let edge_hint = format!("{edge_mb:.0} MB");

        ry = lb_r.top + card_pad + hdr_h + s(4, dpi);
        for (bit, label, hint) in [
            (BIT_KILL_ZALO, "Tắt hẳn Zalo Desktop", zalo_hint.as_str()),
            (BIT_KILL_EDGE, "Tắt Microsoft Edge (đóng tab)", edge_hint.as_str()),
            (BIT_WSL_SHUTDOWN, "Tắt WSL / Docker (vmmem)", "wsl --shutdown"),
            (BIT_RESTART_EXPLORER, "Khởi động lại Explorer", "~200 MB"),
            (BIT_CLEAN_TEMP, "Dọn file tạm %TEMP%", "An toàn"),
            (BIT_CLEAN_DEV_CACHE, "Dọn Cache web & npm/bun", "Giữ đăng nhập"),
        ] {
            let rr = rect(lb_r.left + s(6, dpi), ry, lb_r.right - s(6, dpi), ry + row_h);
            unsafe {
                self.draw_toggle_row(hdc, rr, cfg.flag(bit), label, hint, false, HitAction::ToggleFlag(bit));
            }
            ry += row_h;
        }

        // RIGHT TOP: Hãm CPU nền (EcoQoS)
        let rx0 = lt_r.right + col_gap;
        let rt_h = card_pad * 2 + hdr_h + s(10, dpi) + row_h * 7;
        let rt_r = rect(rx0, deck_y, area.right, deck_y + rt_h);
        unsafe {
            self.draw_card(hdc, rt_r, "Hãm CPU nền (EcoQoS)", "Chống quạt hú i5-8265U");
        }
        ry = rt_r.top + card_pad + hdr_h + s(4, dpi);
        let rr_eco = rect(rt_r.left + s(6, dpi), ry, rt_r.right - s(6, dpi), ry + row_h);
        unsafe {
            self.draw_toggle_row(
                hdc,
                rr_eco,
                cfg.flag(BIT_ECO_QOS),
                "Bật EcoQoS khi bấm Giựt",
                "Efficiency Mode",
                false,
                HitAction::ToggleFlag(BIT_ECO_QOS),
            );
        }
        ry += row_h + s(3, dpi);
        unsafe {
            self.gdi.hline(hdc, rt_r.left + card_pad, rt_r.right - card_pad, ry, self.gdi.pen_border);
        }
        ry += s(4, dpi);
        for (idx, spec) in ECO_TARGETS.iter().enumerate() {
            let mut count = 0usize;
            let mut mb_sum = 0.0f64;
            for p in spec.processes {
                let (c, mb) = lookup_mb(p);
                count += c;
                mb_sum += mb;
            }
            let badge = if count > 0 {
                format!("{count}p · {mb_sum:.0} MB")
            } else {
                "nghỉ".into()
            };
            let hi = count > 0 && mb_sum >= 80.0;
            let rr = rect(rt_r.left + s(6, dpi), ry, rt_r.right - s(6, dpi), ry + row_h);
            unsafe {
                self.draw_toggle_row(
                    hdc,
                    rr,
                    cfg.eco_enabled(idx),
                    spec.label,
                    &badge,
                    hi,
                    HitAction::ToggleEco(idx),
                );
            }
            ry += row_h;
        }

        // RIGHT BOTTOM: Bảo vệ tự động
        let rb_y = rt_r.bottom + s(10, dpi);
        let rb_h = card_pad * 2 + hdr_h + s(4, dpi) + row_h * 4;
        let rb_r = rect(rx0, rb_y, area.right, rb_y + rb_h);
        unsafe {
            self.draw_card(hdc, rb_r, "Bảo vệ tự động (Chạy ngầm)", "0% thủ công");
        }
        let guard_lbl = format!("Tự xả RAM khi >= {:.1} GB", cfg.guard_threshold_gb());
        let guard_hint = format!("Mỗi {}s", cfg.guard_interval_sec);
        let frz_lbl = format!("Smart Auto-Freeze (rảnh >={}p)", cfg.auto_freeze_idle_min);

        ry = rb_r.top + card_pad + hdr_h + s(4, dpi);
        for (bit, label, hint) in [
            (BIT_GUARD_ENABLED, guard_lbl.as_str(), guard_hint.as_str()),
            (BIT_PROBALANCE, "ProBalance chống treo CPU", ">78% tự hãm nền"),
            (BIT_FG_BOOST, "Foreground Boost cửa sổ chính", "Tự nhả EcoQoS"),
            (BIT_AUTO_FREEZE, frz_lbl.as_str(), "4 cảm biến an toàn"),
        ] {
            let rr = rect(rb_r.left + s(6, dpi), ry, rb_r.right - s(6, dpi), ry + row_h);
            unsafe {
                self.draw_toggle_row(hdc, rr, cfg.flag(bit), label, hint, false, HitAction::ToggleFlag(bit));
            }
            ry += row_h;
        }
    }

    unsafe fn paint_processes_tab(&mut self, hdc: HDC, area: RECT) {
        let dpi = self.gdi.dpi;
        let bar_h = s(30, dpi);

        // Lazy native EDIT search box
        let search_w = s(290, dpi);
        unsafe {
            self.update_search_visibility(true, area.left, area.top, search_w, bar_h - s(2, dpi));
        }

        let s1 = rect(area.left + search_w + s(12, dpi), area.top + s(1, dpi), area.left + search_w + s(124, dpi), area.top + bar_h - s(3, dpi));
        let s2 = rect(s1.right + s(6, dpi), area.top + s(1, dpi), s1.right + s(112, dpi), area.top + bar_h - s(3, dpi));
        unsafe {
            self.draw_pill(hdc, s1, "Sắp xếp: RAM", self.proc_sort == SortBy::Ram, HitAction::SortProc(SortBy::Ram));
            self.draw_pill(hdc, s2, "Sắp xếp: CPU", self.proc_sort == SortBy::Cpu, HitAction::SortProc(SortBy::Cpu));
        }

        // Snapshot & sort indices (UI Virtualization: only paint visible rows!)
        let filter = self.proc_filter_lower.clone();
        let sort_by = self.proc_sort;
        let rows: Vec<(usize, String, usize, f64, f32, bool, bool)> = {
            let st = self.shared.lock().unwrap();
            let mut idxs: Vec<usize> = (0..st.processes.len())
                .filter(|&i| filter.is_empty() || st.processes[i].name_lower.contains(&filter))
                .collect();
            match sort_by {
                SortBy::Ram => idxs.sort_unstable_by(|&a, &b| st.processes[b].ram_bytes.cmp(&st.processes[a].ram_bytes)),
                SortBy::Cpu => idxs.sort_unstable_by(|&a, &b| {
                    st.processes[b]
                        .cpu_pct
                        .partial_cmp(&st.processes[a].cpu_pct)
                        .unwrap_or(std::cmp::Ordering::Equal)
                }),
            }
            self.cached_proc_order.clear();
            self.cached_proc_order.extend_from_slice(&idxs);
            idxs.into_iter()
                .map(|i| {
                    let g = &st.processes[i];
                    let mb = g.ram_bytes as f64 / 1_048_576.0;
                    let fr = st.freezer.is_frozen(&g.name);
                    let forb = win_sys::is_freeze_forbidden(&g.name);
                    (i, g.name.clone(), g.pids.len(), mb, g.cpu_pct, fr, forb)
                })
                .collect()
        };

        let count_lbl = format!("{} nhóm tiến trình", rows.len());
        unsafe {
            self.gdi.text(
                hdc,
                &count_lbl,
                &rect(s2.right + s(10, dpi), area.top, area.right, area.top + bar_h - s(2, dpi)),
                self.gdi.f_small,
                TEXT_MUTED,
                DT_RIGHT,
            );
        }

        let card_r = rect(area.left, area.top + bar_h + s(8, dpi), area.right, area.bottom);
        unsafe {
            self.gdi.round_box(hdc, &card_r, s(10, dpi), self.gdi.br_card, Some(self.gdi.pen_border));
        }

        let pad = s(12, dpi);
        let hdr_h = s(26, dpi);
        let row_h = s(29, dpi);
        let tbl_top = card_r.top + hdr_h + s(4, dpi);
        let vis_rows = ((card_r.bottom - s(6, dpi) - tbl_top) / row_h).max(1) as usize;

        let max_scroll = rows.len().saturating_sub(vis_rows) as i32;
        self.max_scroll_cache = max_scroll;
        self.proc_scroll = self.proc_scroll.clamp(0, max_scroll);
        let start = self.proc_scroll as usize;

        // Column X anchors
        let c_name = card_r.left + pad;
        let c_actions = card_r.right - pad - s(252, dpi);
        let c_cpu = c_actions - s(62, dpi);
        let c_ram = c_cpu - s(88, dpi);
        let c_cnt = c_ram - s(46, dpi);

        unsafe {
            let hy = card_r.top + s(4, dpi);
            self.gdi.text(hdc, "Ứng dụng", &rect(c_name, hy, c_cnt, hy + hdr_h), self.gdi.f_small_bold, TEXT_SECONDARY, DT_LEFT);
            self.gdi.text(hdc, "Proc", &rect(c_cnt, hy, c_ram, hy + hdr_h), self.gdi.f_small_bold, TEXT_SECONDARY, DT_CENTER);
            self.gdi.text(hdc, "RAM", &rect(c_ram, hy, c_cpu, hy + hdr_h), self.gdi.f_small_bold, TEXT_SECONDARY, DT_RIGHT);
            self.gdi.text(hdc, "CPU", &rect(c_cpu, hy, c_actions - s(10, dpi), hy + hdr_h), self.gdi.f_small_bold, TEXT_SECONDARY, DT_RIGHT);
            self.gdi.text(hdc, "Hành động", &rect(c_actions, hy, card_r.right - pad, hy + hdr_h), self.gdi.f_small_bold, TEXT_SECONDARY, DT_LEFT);
            self.gdi.hline(hdc, card_r.left + pad, card_r.right - pad, tbl_top - s(2, dpi), self.gdi.pen_border);
        }

        for (offset, (orig_idx, name, cnt, mb, cpu, is_frozen, forbidden)) in rows.iter().skip(start).take(vis_rows).enumerate() {
            let y = tbl_top + (offset as i32) * row_h;
            let row_r = rect(card_r.left + s(6, dpi), y, card_r.right - s(6, dpi), y + row_h);
            if offset % 2 == 1 {
                unsafe { self.gdi.round_box(hdc, &row_r, s(4, dpi), self.gdi.br_stripe, None) };
            }
            let ram_col = if *mb >= 450.0 {
                ROSE_SOFT
            } else if *mb >= 140.0 {
                AMBER_SOFT
            } else {
                TEXT_PRIMARY
            };
            unsafe {
                self.gdi.text(hdc, name, &rect(c_name, y, c_cnt - s(4, dpi), y + row_h), self.gdi.f_body_bold, TEXT_PRIMARY, DT_LEFT);
                let cnt_s = format!("{cnt}");
                self.gdi.text(hdc, &cnt_s, &rect(c_cnt, y, c_ram, y + row_h), self.gdi.f_mono, TEXT_SECONDARY, DT_CENTER);
                let ram_s = format!("{mb:.1} MB");
                self.gdi.text(hdc, &ram_s, &rect(c_ram, y, c_cpu, y + row_h), self.gdi.f_mono, ram_col, DT_RIGHT);
                let cpu_s = format!("{cpu:.1}%");
                self.gdi.text(
                    hdc,
                    &cpu_s,
                    &rect(c_cpu, y, c_actions - s(10, dpi), y + row_h),
                    self.gdi.f_mono,
                    if *cpu >= 10.0 { AMBER_SOFT } else { TEXT_SECONDARY },
                    DT_RIGHT,
                );
            }

            let by = y + s(4, dpi);
            let bh = row_h - s(8, dpi);
            let b_trim = rect(c_actions, by, c_actions + s(46, dpi), by + bh);
            let b_eco = rect(b_trim.right + s(4, dpi), by, b_trim.right + s(58, dpi), by + bh);
            let b_frz = rect(b_eco.right + s(4, dpi), by, b_eco.right + s(74, dpi), by + bh);
            let b_kill = rect(b_frz.right + s(4, dpi), by, b_frz.right + s(42, dpi), by + bh);

            unsafe {
                self.draw_row_btn(hdc, b_trim, "Trim", false, false, HitAction::ProcTrim(*orig_idx));
                self.draw_row_btn(hdc, b_eco, "EcoQoS", false, false, HitAction::ProcEco(*orig_idx));
                if !*forbidden {
                    self.draw_row_btn(
                        hdc,
                        b_frz,
                        if *is_frozen { "Rã đông" } else { "Đóng băng" },
                        false,
                        *is_frozen,
                        HitAction::ProcFreezeToggle(*orig_idx),
                    );
                }
                self.draw_row_btn(hdc, b_kill, "Kill", true, false, HitAction::ProcKill(*orig_idx));
            }
        }
    }

    unsafe fn paint_gpu_tab(&mut self, hdc: HDC, area: RECT, nv: &NvidiaStats) {
        let dpi = self.gdi.dpi;
        let col_gap = s(12, dpi);
        let col_w = (area.right - area.left - col_gap) / 2;
        let top_h = s(92, dpi);

        // GPU 0 Card
        let g0 = rect(area.left, area.top, area.left + col_w, area.top + top_h);
        unsafe {
            self.draw_card(hdc, g0, "GPU 0 · Intel UHD 620", "Tiết kiệm · QuickSync");
            self.gdi.text(
                hdc,
                "Dùng chung RAM hệ thống & nguồn 15W với CPU.",
                &rect(g0.left + s(12, dpi), g0.top + s(38, dpi), g0.right - s(12, dpi), g0.top + s(58, dpi)),
                self.gdi.f_small,
                TEXT_SECONDARY,
                DT_LEFT,
            );
            self.gdi.text(
                hdc,
                "Hợp cho: App nền (Zalo, PowerToys, Rust Cleaner), trình duyệt.",
                &rect(g0.left + s(12, dpi), g0.top + s(60, dpi), g0.right - s(12, dpi), g0.top + s(80, dpi)),
                self.gdi.f_small,
                TEXT_MUTED,
                DT_LEFT,
            );
        }

        // GPU 1 Card
        let g1 = rect(g0.right + col_gap, area.top, area.right, area.top + top_h);
        let g1_title = if nv.available && !nv.name.is_empty() {
            format!("GPU 1 · {}", nv.name)
        } else {
            "GPU 1 · NVIDIA GeForce MX130".into()
        };
        let g1_meta = if nv.available {
            if nv.temp_c == 0 && nv.vram_used_mb == 0 {
                "Đang ngủ (0W)".into()
            } else {
                format!("Tải {}% · {}°C", nv.gpu_util_pct, nv.temp_c)
            }
        } else {
            "Chưa quét NVML".into()
        };
        unsafe {
            self.draw_card(hdc, g1, &g1_title, &g1_meta);
            let total_vram = nv.vram_total_mb.max(2048);
            let ratio = (nv.vram_used_mb as f32 / total_vram as f32).clamp(0.0, 1.0);
            let vr_txt = format!("VRAM: {} / {} MB", nv.vram_used_mb, total_vram);
            self.gdi.text(
                hdc,
                &vr_txt,
                &rect(g1.left + s(12, dpi), g1.top + s(38, dpi), g1.right - s(12, dpi), g1.top + s(56, dpi)),
                self.gdi.f_mono,
                ACCENT_BRIGHT,
                DT_LEFT,
            );
            let mr = rect(g1.left + s(12, dpi), g1.top + s(61, dpi), g1.right - s(12, dpi), g1.top + s(69, dpi));
            self.gdi.meter(hdc, &mr, ratio, None);
        }

        // Action Bar
        let ab_y = g0.bottom + s(10, dpi);
        let ab_h = s(28, dpi);
        let b1 = rect(area.left, ab_y, area.left + s(232, dpi), ab_y + ab_h);
        let b2 = rect(b1.right + s(8, dpi), ab_y, b1.right + s(188, dpi), ab_y + ab_h);
        let b_ref = rect(area.right - s(66, dpi), ab_y, area.right, ab_y + ab_h);
        let b_clean = rect(b_ref.left - s(134, dpi), ab_y, b_ref.left - s(8, dpi), ab_y + ab_h);
        unsafe {
            self.draw_pill(hdc, b1, "Phân tải 2 GPU thông minh (Split-Load)", true, HitAction::GpuSplitLoad);
            self.draw_pill(hdc, b2, "+ Thêm .exe (gán MX130)", false, HitAction::GpuAddExe);
            self.draw_pill(hdc, b_clean, "Dọn rác entry cũ", false, HitAction::GpuCleanupDead);
            self.draw_pill(hdc, b_ref, "Đo lại", false, HitAction::GpuRefresh);
        }

        // Routing table
        let tbl_r = rect(area.left, ab_y + ab_h + s(10, dpi), area.right, area.bottom);
        unsafe {
            self.draw_card(hdc, tbl_r, "Định tuyến GPU theo từng ứng dụng", "Mở lại app sau khi đổi để áp dụng");
        }
        let apps = self
            .shared
            .lock()
            .map(|s| s.gpu_apps.clone())
            .unwrap_or_default();

        let row_h = s(31, dpi);
        let start_y = tbl_r.top + s(38, dpi);
        let vis_rows = ((tbl_r.bottom - s(8, dpi) - start_y) / row_h).max(1) as usize;
        self.max_scroll_cache = apps.len().saturating_sub(vis_rows) as i32;
        self.gpu_scroll = self.gpu_scroll.clamp(0, self.max_scroll_cache);

        for (offset, app) in apps.iter().skip(self.gpu_scroll as usize).take(vis_rows).enumerate() {
            let orig_idx = (self.gpu_scroll as usize) + offset;
            let y = start_y + (offset as i32) * row_h;
            let rr = rect(tbl_r.left + s(6, dpi), y, tbl_r.right - s(6, dpi), y + row_h);
            if offset % 2 == 1 {
                unsafe { self.gdi.round_box(hdc, &rr, s(4, dpi), self.gdi.br_stripe, None) };
            }
            let c_btns = tbl_r.right - s(12, dpi) - s(248, dpi);
            let c_cat = c_btns - s(160, dpi);
            unsafe {
                self.gdi.text(hdc, &app.display_name, &rect(tbl_r.left + s(14, dpi), y, c_cat - s(6, dpi), y + row_h), self.gdi.f_body_bold, TEXT_PRIMARY, DT_LEFT);
                self.gdi.text(hdc, app.category, &rect(c_cat, y, c_btns - s(6, dpi), y + row_h), self.gdi.f_small, TEXT_MUTED, DT_LEFT);
            }
            let bw = s(78, dpi);
            let by = y + s(4, dpi);
            let bh = row_h - s(8, dpi);
            for (k, (pref, lbl)) in [
                (GpuPref::Auto, "Tự động"),
                (GpuPref::IntelPowerSaving, "Intel iGPU"),
                (GpuPref::NvidiaHighPerf, "MX130 2GB"),
            ]
            .iter()
            .enumerate()
            {
                let bx = c_btns + (k as i32) * (bw + s(5, dpi));
                let br = rect(bx, by, bx + bw, by + bh);
                let active = app.pref == *pref;
                let (bg, col) = if active {
                    match pref {
                        GpuPref::NvidiaHighPerf => (self.gdi.br_accent_tint, ACCENT_BRIGHT),
                        GpuPref::IntelPowerSaving => (self.gdi.br_ice_bg, ICE_TEXT),
                        GpuPref::Auto => (self.gdi.br_subtle, TEXT_PRIMARY),
                    }
                } else {
                    (self.gdi.br_canvas, TEXT_MUTED)
                };
                unsafe {
                    self.gdi.round_box(
                        hdc,
                        &br,
                        s(5, dpi),
                        bg,
                        if active { Some(self.gdi.pen_border) } else { None },
                    );
                    self.gdi.text(hdc, lbl, &br, self.gdi.f_small_bold, col, DT_CENTER);
                }
                self.hits.push(HitItem { rect: br, action: HitAction::GpuSet(orig_idx, *pref) });
            }
        }
    }

    unsafe fn paint_guard_tab(&mut self, hdc: HDC, area: RECT, cfg: &AppConfig, startup_installed: bool) {
        let dpi = self.gdi.dpi;
        let card1_h = s(172, dpi);
        let c1 = rect(area.left, area.top, area.right, area.top + card1_h);
        unsafe {
            self.draw_card(hdc, c1, "Auto-Guard & Smart Auto-Freeze", "Quét nền siêu nhẹ · Kéo thanh để chỉnh");
        }
        let pad = s(12, dpi);
        let sl_h = s(22, dpi);
        let mut y = c1.top + s(38, dpi);

        // Toggle Auto-Guard + EcoQoS
        let tg_w = (area.right - area.left - pad * 3) / 2;
        unsafe {
            self.draw_toggle_row(
                hdc,
                rect(c1.left + s(6, dpi), y, c1.left + tg_w, y + s(26, dpi)),
                cfg.flag(BIT_GUARD_ENABLED),
                "Bật tự động xả RAM",
                "An toàn",
                false,
                HitAction::ToggleFlag(BIT_GUARD_ENABLED),
            );
            self.draw_toggle_row(
                hdc,
                rect(c1.left + tg_w + pad, y, c1.right - s(6, dpi), y + s(26, dpi)),
                cfg.flag(BIT_GUARD_ECO_QOS),
                "Kèm bật EcoQoS khi tự xả",
                "Khuyên bật",
                false,
                HitAction::ToggleFlag(BIT_GUARD_ECO_QOS),
            );
        }
        y += s(34, dpi);

        // Sliders (2x2 clean grid!)
        let max_gb = (self.total_ram_gb - 1.0).max(8.0);
        let s_col_w = (c1.right - c1.left - pad * 3) / 2;
        let sliders = [
            (
                SliderKind::ThresholdGb,
                format!("Ngưỡng xả: {:.1} GB", cfg.guard_threshold_gb()),
                ((cfg.guard_threshold_gb() - 6.0) / (max_gb - 6.0)) as f32,
                0,
                0,
            ),
            (
                SliderKind::IntervalSec,
                format!("Chu kỳ quét: {} giây", cfg.guard_interval_sec),
                ((cfg.guard_interval_sec as f32 - 3.0) / 57.0),
                1,
                0,
            ),
            (
                SliderKind::CooldownSec,
                format!("Cooldown: {} giây", cfg.guard_cooldown_sec),
                ((cfg.guard_cooldown_sec as f32 - 30.0) / 570.0),
                0,
                1,
            ),
            (
                SliderKind::FreezeIdleMin,
                format!("Auto-Freeze rảnh: {} phút", cfg.auto_freeze_idle_min),
                ((cfg.auto_freeze_idle_min as f32 - 2.0) / 28.0),
                1,
                1,
            ),
        ];

        for (kind, lbl, ratio, col, row) in sliders {
            let sx = c1.left + pad + col * (s_col_w + pad);
            let sy = y + row * s(46, dpi);
            unsafe {
                self.gdi.text(hdc, &lbl, &rect(sx, sy, sx + s_col_w, sy + s(18, dpi)), self.gdi.f_small_bold, TEXT_SECONDARY, DT_LEFT);
                let sr = rect(sx, sy + s(20, dpi), sx + s_col_w, sy + s(20, dpi) + sl_h);
                self.gdi.slider(hdc, &sr, ratio);
                self.hits.push(HitItem { rect: sr, action: HitAction::Slider(kind) });
            }
        }

        // Card 2: Task Scheduler startup
        let c2_y = c1.bottom + s(10, dpi);
        let c2 = rect(area.left, c2_y, area.right, c2_y + s(64, dpi));
        unsafe {
            self.gdi.round_box(hdc, &c2, s(10, dpi), self.gdi.br_card, Some(self.gdi.pen_border));
            self.gdi.text(
                hdc,
                "Tự khởi động cùng Windows (Task Scheduler Admin)",
                &rect(c2.left + pad, c2.top + s(10, dpi), c2.right - s(165, dpi), c2.top + s(32, dpi)),
                self.gdi.f_heading,
                TEXT_PRIMARY,
                DT_LEFT,
            );
            self.gdi.text(
                hdc,
                if startup_installed {
                    "● Đang bật: RustCleanerGuard (tự mở ẩn dưới khay, có sẵn quyền Admin)"
                } else {
                    "○ Chưa bật: Cài 1 lần để tự bảo vệ mỗi khi mở máy mà không hiện UAC"
                },
                &rect(c2.left + pad, c2.top + s(34, dpi), c2.right - s(165, dpi), c2.bottom - s(10, dpi)),
                self.gdi.f_small,
                if startup_installed { ACCENT_BRIGHT } else { AMBER_SOFT },
                DT_LEFT,
            );
            let tb = rect(c2.right - pad - s(148, dpi), c2.top + s(18, dpi), c2.right - pad, c2.bottom - s(18, dpi));
            self.draw_pill(
                hdc,
                tb,
                if startup_installed { "Gỡ tự chạy" } else { "Cài tự chạy Admin" },
                !startup_installed,
                HitAction::ToggleStartupTask,
            );
        }

        // Card 3: Log shard viewer
        let c3 = rect(area.left, c2.bottom + s(10, dpi), area.right, area.bottom);
        unsafe {
            self.draw_card(hdc, c3, "Nhật ký hoạt động (history.log)", "Async writer · 0ms chặn UI");
            let rb = rect(c3.right - s(76, dpi), c3.top + s(8, dpi), c3.right - s(12, dpi), c3.top + s(30, dpi));
            self.draw_row_btn(hdc, rb, "Làm mới", false, false, HitAction::RefreshLogs);
        }
        let inner = rect(c3.left + pad, c3.top + s(38, dpi), c3.right - pad, c3.bottom - pad);
        unsafe {
            self.gdi.round_box(hdc, &inner, s(6, dpi), self.gdi.br_canvas, None);
        }
        let logs = self
            .shared
            .lock()
            .map(|st| st.logs.clone())
            .unwrap_or_default();
        if logs.is_empty() {
            unsafe {
                self.gdi.text(
                    hdc,
                    "Chưa có lịch sử — bấm 'Giựt RAM & Hãm CPU' để ghi lần đầu.",
                    &rect(inner.left + s(10, dpi), inner.top + s(8, dpi), inner.right - s(10, dpi), inner.top + s(32, dpi)),
                    self.gdi.f_small,
                    TEXT_MUTED,
                    DT_LEFT,
                );
            }
        } else {
            let line_h = s(18, dpi);
            let vis = ((inner.bottom - inner.top - s(10, dpi)) / line_h).max(1) as usize;
            self.max_scroll_cache = logs.len().saturating_sub(vis) as i32;
            self.log_scroll = self.log_scroll.clamp(0, self.max_scroll_cache);
            for (i, line) in logs.iter().rev().skip(self.log_scroll as usize).take(vis).enumerate() {
                let ly = inner.top + s(6, dpi) + (i as i32) * line_h;
                unsafe {
                    self.gdi.text(
                        hdc,
                        line,
                        &rect(inner.left + s(10, dpi), ly, inner.right - s(10, dpi), ly + line_h),
                        self.gdi.f_mono,
                        TEXT_SECONDARY,
                        DT_LEFT,
                    );
                }
            }
        }
    }

    unsafe fn draw_card(&mut self, hdc: HDC, r: RECT, title: &str, meta: &str) {
        let dpi = self.gdi.dpi;
        let meta_w = s(168, dpi);
        let split_x = (r.right - s(12, dpi) - meta_w).max(r.left + s(120, dpi));
        unsafe {
            self.gdi.round_box(hdc, &r, s(10, dpi), self.gdi.br_card, Some(self.gdi.pen_border));
            self.gdi.text(
                hdc,
                title,
                &rect(r.left + s(12, dpi), r.top + s(8, dpi), split_x - s(6, dpi), r.top + s(30, dpi)),
                self.gdi.f_heading,
                TEXT_PRIMARY,
                DT_LEFT,
            );
            self.gdi.text(
                hdc,
                meta,
                &rect(split_x, r.top + s(8, dpi), r.right - s(12, dpi), r.top + s(30, dpi)),
                self.gdi.f_small,
                TEXT_MUTED,
                DT_RIGHT,
            );
        }
    }

    unsafe fn draw_toggle_row(
        &mut self,
        hdc: HDC,
        r: RECT,
        on: bool,
        label: &str,
        hint: &str,
        accent_hint: bool,
        action: HitAction,
    ) {
        let dpi = self.gdi.dpi;
        let hov = self.is_hovered(action);
        unsafe {
            if hov {
                self.gdi.round_box(hdc, &r, s(6, dpi), self.gdi.br_subtle, None);
            }
            let cy = (r.top + r.bottom) / 2;
            self.gdi.switch_pill(hdc, r.left + s(6, dpi), cy, on);
            let txt_x = r.left + s(46, dpi);
            let hint_w = s(134, dpi);
            self.gdi.text(
                hdc,
                label,
                &rect(txt_x, r.top, r.right - hint_w - s(4, dpi), r.bottom),
                self.gdi.f_body,
                if on { TEXT_PRIMARY } else { TEXT_SECONDARY },
                DT_LEFT,
            );
            if !hint.is_empty() {
                self.gdi.text(
                    hdc,
                    hint,
                    &rect(r.right - hint_w, r.top, r.right - s(8, dpi), r.bottom),
                    self.gdi.f_mono,
                    if accent_hint { AMBER_SOFT } else { TEXT_MUTED },
                    DT_RIGHT,
                );
            }
        }
        self.hits.push(HitItem { rect: r, action });
    }

    unsafe fn draw_pill(&mut self, hdc: HDC, r: RECT, label: &str, active: bool, action: HitAction) {
        let dpi = self.gdi.dpi;
        let hov = self.is_hovered(action);
        let (br, pen, col) = if active {
            (self.gdi.br_accent_tint, self.gdi.pen_accent, ACCENT_BRIGHT)
        } else {
            (if hov { self.gdi.br_hover } else { self.gdi.br_card }, self.gdi.pen_border, TEXT_PRIMARY)
        };
        unsafe {
            self.gdi.round_box(hdc, &r, s(6, dpi), br, Some(pen));
            self.gdi.text(hdc, label, &r, self.gdi.f_small_bold, col, DT_CENTER);
        }
        self.hits.push(HitItem { rect: r, action });
    }

    unsafe fn draw_row_btn(
        &mut self,
        hdc: HDC,
        r: RECT,
        label: &str,
        danger: bool,
        ice: bool,
        action: HitAction,
    ) {
        let dpi = self.gdi.dpi;
        let hov = self.is_hovered(action);
        let (br, pen, col) = if ice {
            (self.gdi.br_ice_bg, Some(self.gdi.pen_ice), ICE_TEXT)
        } else if danger {
            (
                self.gdi.br_rose_tint,
                if hov { Some(self.gdi.pen_rose) } else { None },
                ROSE_SOFT,
            )
        } else {
            (
                if hov { self.gdi.br_hover } else { self.gdi.br_subtle },
                None,
                TEXT_PRIMARY,
            )
        };
        unsafe {
            self.gdi.round_box(hdc, &r, s(5, dpi), br, pen);
            self.gdi.text(hdc, label, &r, self.gdi.f_small_bold, col, DT_CENTER);
        }
        self.hits.push(HitItem { rect: r, action });
    }

    #[inline]
    fn is_hovered(&self, action: HitAction) -> bool {
        action != HitAction::None && self.hover_action == action
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<(HitAction, RECT)> {
        for h in self.hits.iter().rev() {
            if pt_in(&h.rect, x, y) {
                return Some((h.action, h.rect));
            }
        }
        None
    }
}

#[inline]
fn lparam_xy(lp: LPARAM) -> (i32, i32) {
    let x = (lp & 0xFFFF) as i16 as i32;
    let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_GETMINMAXINFO => {
            let mmi = lp as *mut MINMAXINFO;
            if !mmi.is_null() {
                let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
                unsafe {
                    (*mmi).ptMinTrackSize.x = s(920, dpi);
                    (*mmi).ptMinTrackSize.y = s(680, dpi);
                }
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if let Some(app) = unsafe { get_state(hwnd) } {
                unsafe { app.paint(hdc) };
            }
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_SIZE => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                app.invalidate();
            }
            0
        }
        WM_DPICHANGED => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                let new_dpi = (wp & 0xFFFF) as u32;
                unsafe {
                    app.gdi.rebuild_for_dpi(new_dpi.max(96));
                    if !app.search_hwnd.is_null() {
                        SendMessageW(app.search_hwnd, WM_SETFONT, app.gdi.f_body as usize, 1);
                    }
                }
                let suggested = lp as *const RECT;
                if !suggested.is_null() {
                    let r = unsafe { *suggested };
                    unsafe {
                        MoveWindow(hwnd, r.left, r.top, r.right - r.left, r.bottom - r.top, 1);
                    }
                }
                app.invalidate();
            }
            0
        }
        WM_CTLCOLOREDIT => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                let hdc = wp as HDC;
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::SetTextColor(hdc, TEXT_PRIMARY);
                    windows_sys::Win32::Graphics::Gdi::SetBkColor(hdc, BG_CANVAS as COLORREF);
                }
                return app.gdi.br_canvas as LRESULT;
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as usize;
            let code = ((wp >> 16) & 0xFFFF) as u32;
            if let Some(app) = unsafe { get_state(hwnd) } {
                if id == IDC_SEARCH_EDIT && code == EN_CHANGE {
                    app.read_search_text();
                    app.invalidate();
                    return 0;
                }
                match id {
                    TRAY_CMD_SHOW => unsafe { app.show_window_fast() },
                    TRAY_CMD_CLEAN => app.trigger_full_clean("Tray"),
                    TRAY_CMD_ECO => app.trigger_eco_only(true),
                    TRAY_CMD_TOGGLE_GUARD => {
                        if let Ok(mut st) = app.shared.lock() {
                            st.config.toggle_flag(BIT_GUARD_ENABLED);
                            config::save_config_async(&st.config);
                            let msg = if st.config.flag(BIT_GUARD_ENABLED) {
                                format!("Đã bật Auto-Guard ({:.1} GB)", st.config.guard_threshold_gb())
                            } else {
                                "Đã tắt Auto-Guard".into()
                            };
                            st.status_toast = Some((msg, false, Instant::now()));
                        }
                        app.invalidate();
                    }
                    TRAY_CMD_QUIT => {
                        app.quit_flag.store(true, Ordering::Release);
                        unsafe { DestroyWindow(hwnd) };
                    }
                    _ => {}
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                let (x, y) = lparam_xy(lp);
                if let Some((kind, r)) = app.dragging_slider {
                    app.apply_slider_drag(kind, &r, x);
                    return 0;
                }
                if !app.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe { TrackMouseEvent(&mut tme) };
                    app.tracking_mouse = true;
                }
                let next_hover = app.hit_test(x, y).map(|(a, _)| a).unwrap_or(HitAction::None);
                if next_hover != app.hover_action {
                    app.hover_action = next_hover;
                    app.invalidate();
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                app.tracking_mouse = false;
                if app.hover_action != HitAction::None {
                    app.hover_action = HitAction::None;
                    app.invalidate();
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                let (x, y) = lparam_xy(lp);
                if let Some((action, r)) = app.hit_test(x, y) {
                    unsafe { app.handle_click(action, x, r) };
                }
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                if app.dragging_slider.take().is_some() {
                    unsafe { ReleaseCapture() };
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                let delta = ((wp >> 16) & 0xFFFF) as i16 as i32;
                let step = if delta > 0 { -2 } else { 2 };
                match app.active_tab {
                    ActiveTab::Processes => {
                        app.proc_scroll = (app.proc_scroll + step).clamp(0, app.max_scroll_cache);
                        app.invalidate();
                    }
                    ActiveTab::GpuRouter => {
                        app.gpu_scroll = (app.gpu_scroll + step).clamp(0, app.max_scroll_cache);
                        app.invalidate();
                    }
                    ActiveTab::GuardAndLog => {
                        app.log_scroll = (app.log_scroll + step).clamp(0, app.max_scroll_cache);
                        app.invalidate();
                    }
                    ActiveTab::Optimize => {}
                }
            }
            0
        }
        WM_APP_TRAY => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                let event = (lp & 0xFFFF) as u32;
                match event {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => unsafe { app.show_window_fast() },
                    WM_RBUTTONUP => {
                        let guard_on = app
                            .shared
                            .lock()
                            .map(|s| s.config.flag(BIT_GUARD_ENABLED))
                            .unwrap_or(false);
                        unsafe { NativeTray::show_context_menu(hwnd, guard_on) };
                    }
                    _ => {}
                }
            }
            0
        }
        WM_HOTKEY => {
            if wp as i32 == HOTKEY_TOGGLE_ID
                && let Some(app) = unsafe { get_state(hwnd) }
            {
                unsafe { app.toggle_window_hotkey() };
            }
            0
        }
        WM_APP_WAKE => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                unsafe { app.show_window_fast() };
            }
            0
        }
        WM_APP_POST_INIT => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                unsafe { app.finish_deferred_init(wp as u64) };
            }
            0
        }
        WM_APP_INIT_DONE | WM_APP_TELEMETRY | WM_APP_WORKER_DONE | WM_APP_GPU_DONE => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                unsafe { app.update_tray_tooltip_if_due() };
                app.invalidate();
            }
            0
        }
        WM_TIMER => {
            if wp == TIMER_IDLE_TRIM
                && let Some(app) = unsafe { get_state(hwnd) }
            {
                unsafe { KillTimer(hwnd, TIMER_IDLE_TRIM) };
                if !app.visible_flag.load(Ordering::Relaxed) {
                    win_sys::trim_self_working_set();
                }
            }
            0
        }
        WM_CLOSE => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                if !app.quit_flag.load(Ordering::Acquire) {
                    unsafe { app.hide_to_tray() };
                    return 0;
                }
            }
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_ENDSESSION => {
            if wp != 0 {
                if let Some(app) = unsafe { get_state(hwnd) } {
                    app.quit_flag.store(true, Ordering::Release);
                    if let Ok(mut st) = app.shared.lock() {
                        let _ = st.freezer.resume_all("Windows shutdown");
                    }
                    config::shutdown_async_writer();
                }
            }
            0
        }
        WM_DESTROY => {
            if let Some(app) = unsafe { get_state(hwnd) } {
                app.quit_flag.store(true, Ordering::Release);
                unsafe {
                    let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ID);
                    app.tray.remove();
                    app.back.destroy();
                    app.gdi.destroy();
                }
            }
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
