use std::collections::HashMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicIsize, Ordering},
};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::config::{AppConfig, append_log, load_config, log_path, read_recent_logs, save_config};
use crate::engine::{self, RunReport};
use crate::freezer::FreezeManager;
use crate::gpu::{self, GpuAppEntry, GpuPref, NvidiaStats};
use crate::tray::{TrayAction, TrayController, poll_tray_actions};
use crate::win_sys::{self, CpuTracker, MemoryStats, PowerMode, ProcessCpuTracker, ProcessGroup};

// === Refactoring UI Design Tokens (Dark Obsidian + Cool Slate + Single Emerald Brand) ===
const BG_CANVAS: Color32 = Color32::from_rgb(11, 15, 23);       // #0B0F17
const BG_SHELL: Color32 = Color32::from_rgb(15, 20, 31);        // #0F141F
const BG_CARD: Color32 = Color32::from_rgb(21, 28, 42);         // #151C2A
const BG_SUBTLE: Color32 = Color32::from_rgb(28, 37, 56);       // #1C2538
const BG_TRACK: Color32 = Color32::from_rgb(33, 44, 66);        // #212C42
const BORDER_SUBTLE: Color32 = Color32::from_rgb(34, 46, 68);   // #222E44

const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 249); // #F1F5F9 (14.5:1)
const TEXT_SECONDARY: Color32 = Color32::from_rgb(156, 173, 198); // #9CADC6 (6.8:1 WCAG AA+)
const TEXT_MUTED: Color32 = Color32::from_rgb(108, 125, 151);   // #6C7D97

const ACCENT: Color32 = Color32::from_rgb(16, 185, 129);        // #10B981
const ACCENT_BRIGHT: Color32 = Color32::from_rgb(52, 211, 153); // #34D399
const ACCENT_DARK_TEXT: Color32 = Color32::from_rgb(6, 22, 18); // #061612
const AMBER: Color32 = Color32::from_rgb(245, 158, 11);         // #F59E0B
const AMBER_SOFT: Color32 = Color32::from_rgb(252, 211, 77);    // #FCD34D
const ROSE: Color32 = Color32::from_rgb(244, 63, 94);           // #F43F5E
const ROSE_SOFT: Color32 = Color32::from_rgb(253, 164, 175);    // #FDA4AF
const ICE_BG: Color32 = Color32::from_rgb(20, 48, 76);          // Cool blue for frozen badge
const ICE_TEXT: Color32 = Color32::from_rgb(125, 211, 252);     // #7DD3FC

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
}

pub struct CleanerApp {
    shared: Arc<Mutex<SharedState>>,
    busy: Arc<AtomicBool>,
    tray: Option<TrayController>,
    main_hwnd: Arc<AtomicIsize>,
    window_visible: Arc<AtomicBool>,
    should_quit: Arc<AtomicBool>,
    active_tab: ActiveTab,
    proc_filter: String,
    proc_sort: SortBy,
    gpu_apps: Vec<GpuAppEntry>,
    nvidia_stats: NvidiaStats,
    last_gpu_poll: Instant,
    is_admin: bool,
    start_minimized_pending: bool,
    last_tooltip_update: Instant,
}

impl CleanerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start_minimized: bool) -> Self {
        setup_vietnamese_fonts(&cc.egui_ctx);
        apply_visual_theme(&cc.egui_ctx);

        win_sys::enable_memory_privileges();
        let is_admin = win_sys::is_elevated();
        let cfg = load_config();
        let mem = win_sys::get_memory_stats();
        let logs = read_recent_logs(80);
        let startup_installed = win_sys::is_startup_task_installed();
        let power_mode = win_sys::get_active_power_mode();

        let shared = Arc::new(Mutex::new(SharedState {
            config: cfg,
            mem,
            cpu_pct: 0.0,
            processes: Vec::new(),
            freezer: FreezeManager::default(),
            last_report: None,
            status_toast: None,
            logs,
            guard_last_trigger: None,
            probalance_last_tame: None,
            startup_installed,
            power_mode,
        }));
        let busy = Arc::new(AtomicBool::new(false));
        let tray = TrayController::new().ok();
        let main_hwnd = Arc::new(AtomicIsize::new(win_sys::find_main_hwnd()));
        let window_visible = Arc::new(AtomicBool::new(!start_minimized));
        let should_quit = Arc::new(AtomicBool::new(false));

        // Dedicated background Tray Event Listener (runs EVEN while eframe window is hidden!)
        if let Some(ref tray_ctrl) = tray {
            let ids = tray_ctrl.ids.clone();
            let hwnd_ref = Arc::clone(&main_hwnd);
            let vis_ref = Arc::clone(&window_visible);
            let quit_ref = Arc::clone(&should_quit);
            let shared_ref = Arc::clone(&shared);
            let busy_ref = Arc::clone(&busy);
            let ctx_ref = cc.egui_ctx.clone();

            thread::spawn(move || loop {
                thread::sleep(Duration::from_millis(45));
                for act in poll_tray_actions(&ids) {
                    match act {
                        TrayAction::ShowWindow => {
                            vis_ref.store(true, Ordering::SeqCst);
                            let h = hwnd_ref.load(Ordering::SeqCst);
                            win_sys::force_show_window(h);
                            ctx_ref.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                            ctx_ref.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                            ctx_ref.send_viewport_cmd(egui::ViewportCommand::Focus);
                            ctx_ref.request_repaint();
                        }
                        TrayAction::CleanNow => {
                            if busy_ref
                                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                                .is_ok()
                            {
                                let cfg = shared_ref
                                    .lock()
                                    .map(|s| s.config.clone())
                                    .unwrap_or_default();
                                let sh_c = Arc::clone(&shared_ref);
                                let b_c = Arc::clone(&busy_ref);
                                let cx_c = ctx_ref.clone();
                                thread::spawn(move || {
                                    let report = engine::execute_tick_clean(&cfg, "Tray");
                                    if let Ok(mut st) = sh_c.lock() {
                                        let msg = format!(
                                            "Tray xả xong ({}ms): {:.2} → {:.2} GB (-{:.2} GB)",
                                            report.elapsed_ms,
                                            report.before_used_gb,
                                            report.after_used_gb,
                                            report.freed_gb()
                                        );
                                        st.last_report = Some(report);
                                        st.status_toast = Some((msg, false, Instant::now()));
                                        st.logs = read_recent_logs(80);
                                        st.mem = win_sys::get_memory_stats();
                                    }
                                    b_c.store(false, Ordering::SeqCst);
                                    cx_c.request_repaint();
                                });
                            }
                        }
                        TrayAction::EcoNow => {
                            if busy_ref
                                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                                .is_ok()
                            {
                                let cfg = shared_ref
                                    .lock()
                                    .map(|s| s.config.clone())
                                    .unwrap_or_default();
                                let sh_c = Arc::clone(&shared_ref);
                                let b_c = Arc::clone(&busy_ref);
                                let cx_c = ctx_ref.clone();
                                thread::spawn(move || {
                                    let res = engine::execute_eco_only(&cfg, true);
                                    if let Ok(mut st) = sh_c.lock() {
                                        st.status_toast = Some((
                                            format!("Đã bật EcoQoS cho {} tiến trình nền", res.affected),
                                            false,
                                            Instant::now(),
                                        ));
                                        st.logs = read_recent_logs(80);
                                    }
                                    b_c.store(false, Ordering::SeqCst);
                                    cx_c.request_repaint();
                                });
                            }
                        }
                        TrayAction::ToggleGuard => {
                            if let Ok(mut st) = shared_ref.lock() {
                                st.config.guard_enabled = !st.config.guard_enabled;
                                save_config(&st.config);
                                let msg = if st.config.guard_enabled {
                                    format!("Đã bật Auto-Guard ({:.1} GB)", st.config.guard_threshold_gb)
                                } else {
                                    "Đã tắt Auto-Guard".into()
                                };
                                st.status_toast = Some((msg, false, Instant::now()));
                            }
                            ctx_ref.request_repaint();
                        }
                        TrayAction::Quit => {
                            quit_ref.store(true, Ordering::SeqCst);
                            // ALWAYS resume all frozen apps before exiting!
                            if let Ok(mut st) = shared_ref.lock() {
                                let _ = st.freezer.resume_all("Thoat app");
                            }
                            std::process::exit(0);
                        }
                    }
                }
            });
        }

        // Fast Foreground Auto-Resume & Foreground Boost Watcher (<150ms wakeup, ~0% CPU)
        {
            let shared_fg = Arc::clone(&shared);
            let ctx_fg = cc.egui_ctx.clone();
            thread::spawn(move || loop {
                let sleep_ms = shared_fg
                    .lock()
                    .map(|s| if s.freezer.frozen_count() > 0 { 120 } else { 550 })
                    .unwrap_or(500);
                thread::sleep(Duration::from_millis(sleep_ms));

                if let Ok(mut st) = shared_fg.lock() {
                    let boost = st.config.auto_foreground_boost;
                    if let Some(msg) = st.freezer.check_foreground_resume(boost) {
                        st.status_toast = Some((msg, false, Instant::now()));
                        st.logs = read_recent_logs(80);
                        ctx_fg.request_repaint();
                    }
                }
            });
        }

        // Background Telemetry + Auto-Guard (RAM >= threshold) + ProBalance + Smart Auto-Freeze
        {
            let shared_bg = Arc::clone(&shared);
            let busy_bg = Arc::clone(&busy);
            let ctx_bg = cc.egui_ctx.clone();
            thread::spawn(move || {
                let mut cpu_tracker = CpuTracker::new();
                let mut proc_tracker = ProcessCpuTracker::new();
                let mut last_proc_scan = Instant::now() - Duration::from_secs(10);
                let mut last_guard_check = Instant::now() - Duration::from_secs(60);

                let initial_groups = proc_tracker.snapshot_groups();
                if let Ok(mut st) = shared_bg.lock() {
                    st.processes = initial_groups;
                }

                loop {
                    thread::sleep(Duration::from_millis(1200));

                    let mem_now = win_sys::get_memory_stats();
                    let cpu_now = cpu_tracker.sample();

                    let should_scan_procs = last_proc_scan.elapsed() >= Duration::from_secs(3);
                    let groups_opt = if should_scan_procs {
                        last_proc_scan = Instant::now();
                        Some(proc_tracker.snapshot_groups())
                    } else {
                        None
                    };

                    let mut trigger_guard_cfg: Option<AppConfig> = None;
                    let mut probalance_groups: Option<Vec<ProcessGroup>> = None;

                    if let Ok(mut st) = shared_bg.lock() {
                        st.mem = mem_now.clone();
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
                                st.logs = read_recent_logs(80);
                            }
                            st.processes = g;
                        }

                        // ProBalance Mini: tame background CPU hogs when total CPU > 78%
                        if st.config.probalance_enabled && cpu_now >= 78.0 {
                            let pb_ok = st
                                .probalance_last_tame
                                .map(|t| t.elapsed() >= Duration::from_secs(15))
                                .unwrap_or(true);
                            if pb_ok {
                                st.probalance_last_tame = Some(Instant::now());
                                probalance_groups = Some(st.processes.clone());
                            }
                        }

                        // Auto-Guard RAM Watchdog
                        let interval = Duration::from_secs(st.config.guard_interval_sec.max(3));
                        if st.config.guard_enabled && last_guard_check.elapsed() >= interval {
                            last_guard_check = Instant::now();
                            let cooldown = Duration::from_secs(st.config.guard_cooldown_sec.max(30));
                            let cooldown_ok = st
                                .guard_last_trigger
                                .map(|t| t.elapsed() >= cooldown)
                                .unwrap_or(true);

                            if cooldown_ok
                                && mem_now.used_gb() >= st.config.guard_threshold_gb
                                && !busy_bg.load(Ordering::SeqCst)
                            {
                                trigger_guard_cfg = Some(st.config.clone());
                            }
                        }
                    }

                    if let Some(groups) = probalance_groups {
                        let tamed = win_sys::tame_cpu_spike_hogs(&groups);
                        if !tamed.is_empty() {
                            let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
                            let line = format!(
                                "[{ts}] ProBalance (CPU {cpu_now:.0}%) | Ham EcoQoS: {}",
                                tamed.join(", ")
                            );
                            append_log(&line);
                            if let Ok(mut st) = shared_bg.lock() {
                                st.status_toast = Some((
                                    format!("ProBalance đã hãm CPU nền: {}", tamed.join(", ")),
                                    false,
                                    Instant::now(),
                                ));
                                st.logs = read_recent_logs(80);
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
                            st.logs = read_recent_logs(80);
                            st.mem = win_sys::get_memory_stats();
                        }
                        busy_bg.store(false, Ordering::SeqCst);
                    }

                    ctx_bg.request_repaint();
                }
            });
        }

        Self {
            shared,
            busy,
            tray,
            main_hwnd,
            window_visible,
            should_quit,
            active_tab: ActiveTab::Optimize,
            proc_filter: String::new(),
            proc_sort: SortBy::Ram,
            gpu_apps: gpu::discover_gpu_apps(),
            nvidia_stats: NvidiaStats::default(),
            last_gpu_poll: Instant::now() - Duration::from_secs(30),
            is_admin,
            start_minimized_pending: start_minimized,
            last_tooltip_update: Instant::now() - Duration::from_secs(10),
        }
    }

    fn trigger_full_clean(&self, ctx: &egui::Context, source: &'static str) {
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
        let ctx_c = ctx.clone();

        thread::spawn(move || {
            let report = engine::execute_tick_clean(&cfg, source);
            if let Ok(mut st) = shared.lock() {
                let msg = format!(
                    "Xong trong {}ms: {:.2} → {:.2} GB  (Giải phóng {:.2} GB)",
                    report.elapsed_ms,
                    report.before_used_gb,
                    report.after_used_gb,
                    report.freed_gb()
                );
                st.last_report = Some(report);
                st.status_toast = Some((msg, false, Instant::now()));
                st.logs = read_recent_logs(80);
                st.mem = win_sys::get_memory_stats();
            }
            busy.store(false, Ordering::SeqCst);
            ctx_c.request_repaint();
        });
    }

    fn trigger_eco_only(&self, ctx: &egui::Context, enable: bool) {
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
        let ctx_c = ctx.clone();

        thread::spawn(move || {
            let res = engine::execute_eco_only(&cfg, enable);
            if let Ok(mut st) = shared.lock() {
                let label = if enable {
                    format!("Đã bật EcoQoS cho {} tiến trình nền", res.affected)
                } else {
                    format!("Đã hoàn tác Priority cho {} tiến trình", res.affected)
                };
                st.status_toast = Some((label, false, Instant::now()));
                st.logs = read_recent_logs(80);
            }
            busy.store(false, Ordering::SeqCst);
            ctx_c.request_repaint();
        });
    }

    fn set_toast(&self, msg: String, is_err: bool) {
        if let Ok(mut st) = self.shared.lock() {
            st.status_toast = Some((msg, is_err, Instant::now()));
        }
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        let h = self.main_hwnd.load(Ordering::SeqCst);
        if h == 0 {
            let found = win_sys::find_main_hwnd();
            if found != 0 {
                self.main_hwnd.store(found, Ordering::SeqCst);
            }
        }
        self.window_visible.store(false, Ordering::SeqCst);
        win_sys::force_hide_window(self.main_hwnd.load(Ordering::SeqCst));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        win_sys::trim_self_working_set();
    }

    fn update_tray_tooltip(&mut self) {
        if self.last_tooltip_update.elapsed() >= Duration::from_secs(4) {
            self.last_tooltip_update = Instant::now();
            if let (Some(t), Ok(st)) = (&self.tray, self.shared.lock()) {
                let guard = if st.config.guard_enabled {
                    format!("Auto {:.1}GB", st.config.guard_threshold_gb)
                } else {
                    "Auto TẮT".into()
                };
                t.set_tooltip(&format!(
                    "Rust Cleaner | RAM {:.1}/{:.1} GB ({}%) | CPU {:.0}% | {}",
                    st.mem.used_gb(),
                    st.mem.total_gb(),
                    st.mem.load_pct,
                    st.cpu_pct,
                    guard
                ));
            }
        }
    }
}

impl Drop for CleanerApp {
    fn drop(&mut self) {
        if let Ok(mut st) = self.shared.lock() {
            let _ = st.freezer.resume_all("App Drop");
        }
    }
}

impl eframe::App for CleanerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.main_hwnd.load(Ordering::SeqCst) == 0 {
            let h = win_sys::find_main_hwnd();
            if h != 0 {
                self.main_hwnd.store(h, Ordering::SeqCst);
            }
        }

        if self.start_minimized_pending {
            self.start_minimized_pending = false;
            self.hide_to_tray(ctx);
            return;
        }

        self.update_tray_tooltip();

        let visible = self.window_visible.load(Ordering::SeqCst);
        ctx.request_repaint_after(Duration::from_millis(if visible { 250 } else { 1000 }));

        if ctx.input(|i| i.viewport().close_requested()) && !self.should_quit.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_to_tray(ctx);
            return;
        }

        if !visible {
            return;
        }

        let is_busy = self.busy.load(Ordering::SeqCst);

        let (mem, cpu_pct, processes, last_report, toast, logs, startup_installed, power_mode, g_on, g_gb, g_sec, pb_on, frozen_count) = {
            let st = self.shared.lock().unwrap();
            (
                st.mem.clone(),
                st.cpu_pct,
                st.processes.clone(),
                st.last_report.clone(),
                st.status_toast.clone(),
                st.logs.clone(),
                st.startup_installed,
                st.power_mode,
                st.config.guard_enabled,
                st.config.guard_threshold_gb,
                st.config.guard_interval_sec,
                st.config.probalance_enabled,
                st.freezer.frozen_count(),
            )
        };

        // ================= TOP HEADER & TELEMETRY =================
        egui::TopBottomPanel::top("header_panel")
            .frame(
                egui::Frame::new()
                    .fill(BG_SHELL)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| {
                // Row 1: Brand + Subtle Admin Status + Minimize to Tray (RUI-031: NO neon badge competing with CTA!)
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Rust Cleaner")
                            .size(18.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(6.0);
                    if self.is_admin {
                        ui.label(
                            RichText::new("● Admin")
                                .size(12.0)
                                .color(ACCENT_BRIGHT),
                        );
                    } else if ui
                        .add(
                            egui::Button::new(
                                RichText::new("▲ Cấp quyền Admin")
                                    .size(12.0)
                                    .strong()
                                    .color(AMBER_SOFT),
                            )
                            .fill(Color32::from_rgb(66, 38, 12))
                            .stroke(Stroke::new(1.0_f32, AMBER))
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .on_hover_text("Mở lại với quyền Admin để xả Standby & System File Cache tối đa")
                        .clicked()
                    {
                        if win_sys::relaunch_as_admin("") {
                            if let Ok(mut st) = self.shared.lock() {
                                let _ = st.freezer.resume_all("UAC relaunch");
                            }
                            self.should_quit.store(true, Ordering::SeqCst);
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            self.set_toast("Bạn đã hủy hộp thoại UAC.".into(), true);
                        }
                    }

                    if frozen_count > 0 {
                        ui.add_space(10.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("Đang đóng băng: {frozen_count} · Rã đông hết"))
                                        .size(11.5)
                                        .strong()
                                        .color(ICE_TEXT),
                                )
                                .fill(ICE_BG)
                                .stroke(Stroke::new(1.0_f32, ICE_TEXT))
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .clicked()
                        {
                            let resumed = self
                                .shared
                                .lock()
                                .map(|mut s| s.freezer.resume_all("Manual"))
                                .unwrap_or(0);
                            self.set_toast(format!("Đã rã đông tất cả ({resumed} tiến trình)."), false);
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Ẩn xuống khay").size(12.0).color(TEXT_SECONDARY),
                                )
                                .fill(BG_CARD)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(6)),
                            )
                            .on_hover_text("Thu gọn xuống khay hệ thống, Auto-Guard tiếp tục bảo vệ ngầm")
                            .clicked()
                        {
                            self.hide_to_tray(ctx);
                        }

                        ui.add_space(10.0);

                        // Segmented Navigation Tabs right inside top bar (saves vertical height!)
                        egui::Frame::new()
                            .fill(BG_CANVAS)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::same(3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    seg_tab(ui, &mut self.active_tab, ActiveTab::GuardAndLog, "Auto-Guard");
                                    seg_tab(ui, &mut self.active_tab, ActiveTab::GpuRouter, "2 GPU");
                                    seg_tab(ui, &mut self.active_tab, ActiveTab::Processes, "Tiến trình");
                                    seg_tab(ui, &mut self.active_tab, ActiveTab::Optimize, "Tối ưu");
                                });
                            });
                    });
                });

                ui.add_space(14.0);

                // Row 2: Live Telemetry Cards (Custom Dark Meters, Tabular Numbers, Threshold Marker!)
                ui.columns(2, |cols| {
                    // RAM Gauge Card
                    let ram_ratio = (mem.used_gb() / mem.total_gb().max(1.0)).clamp(0.0, 1.0) as f32;
                    let threshold_ratio = (g_gb / mem.total_gb().max(1.0)).clamp(0.05, 0.98) as f32;
                    let ram_col = metric_color(ram_ratio);

                    surface_card().show(&mut cols[0], |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Bộ nhớ RAM").size(12.5).color(TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{}%", mem.load_pct))
                                        .monospace()
                                        .size(12.5)
                                        .strong()
                                        .color(ram_col),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{:.1} / {:.1} GB",
                                        mem.used_gb(),
                                        mem.total_gb()
                                    ))
                                    .monospace()
                                    .size(16.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                                );
                            });
                        });
                        ui.add_space(8.0);
                        draw_custom_meter(ui, ram_ratio, ram_col, if g_on { Some(threshold_ratio) } else { None });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Trống {:.1} GB  ·  File Cache {:.1} GB",
                                    mem.avail_gb(),
                                    mem.cache_gb()
                                ))
                                .size(11.5)
                                .color(TEXT_SECONDARY),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let guard_txt = if g_on {
                                    format!("Mốc tự xả {:.0}GB ({}s)", g_gb, g_sec)
                                } else {
                                    "Auto-Guard tắt".into()
                                };
                                ui.label(
                                    RichText::new(guard_txt)
                                        .size(11.5)
                                        .color(if g_on { ACCENT_BRIGHT } else { TEXT_MUTED }),
                                );
                            });
                        });
                    });

                    // CPU & Power Card
                    let cpu_ratio = (cpu_pct / 100.0).clamp(0.0, 1.0);
                    let cpu_col = metric_color(cpu_ratio);

                    surface_card().show(&mut cols[1], |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("CPU & Điều tiết").size(12.5).color(TEXT_SECONDARY));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("{:.1}%", cpu_pct))
                                        .monospace()
                                        .size(16.0)
                                        .strong()
                                        .color(cpu_col),
                                );
                            });
                        });
                        ui.add_space(8.0);
                        draw_custom_meter(ui, cpu_ratio, cpu_col, if pb_on { Some(0.78) } else { None });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let pb_txt = if pb_on {
                                "ProBalance: Bật (>78% tự hãm)"
                            } else {
                                "ProBalance: Tắt"
                            };
                            ui.label(
                                RichText::new(pb_txt)
                                    .size(11.5)
                                    .color(if pb_on { ACCENT_BRIGHT } else { TEXT_MUTED }),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!("Nguồn: {}", power_mode.label()))
                                        .size(11.5)
                                        .color(if power_mode == PowerMode::HighPerformance {
                                            AMBER_SOFT
                                        } else {
                                            TEXT_SECONDARY
                                        }),
                                );
                            });
                        });
                    });
                });
            });

        // ================= BOTTOM STICKY ACTION BAR (1 Solid Primary CTA — RUI-031) =================
        egui::TopBottomPanel::bottom("footer_panel")
            .frame(
                egui::Frame::new()
                    .fill(BG_SHELL)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(20, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Single Primary Solid CTA
                    let btn_label = if is_busy {
                        "Đang tối ưu..."
                    } else {
                        "Giựt RAM & Hãm CPU"
                    };
                    let primary = egui::Button::new(
                        RichText::new(btn_label)
                            .size(14.5)
                            .strong()
                            .color(ACCENT_DARK_TEXT),
                    )
                    .fill(if is_busy { TEXT_MUTED } else { ACCENT })
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(205.0, 38.0));

                    if ui.add_enabled(!is_busy, primary).clicked() {
                        self.trigger_full_clean(ctx, "Manual");
                    }

                    ui.add_space(6.0);

                    // Secondary Outline Button
                    if ui
                        .add_enabled(
                            !is_busy,
                            egui::Button::new(
                                RichText::new("Hãm CPU nền").size(13.0).color(TEXT_PRIMARY),
                            )
                            .fill(BG_CARD)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(112.0, 38.0)),
                        )
                        .clicked()
                    {
                        self.trigger_eco_only(ctx, true);
                    }

                    // Tertiary Ghost Button
                    if ui
                        .add_enabled(
                            !is_busy,
                            egui::Button::new(
                                RichText::new("Hoàn tác CPU").size(12.5).color(TEXT_SECONDARY),
                            )
                            .fill(Color32::TRANSPARENT)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(98.0, 38.0)),
                        )
                        .clicked()
                    {
                        self.trigger_eco_only(ctx, false);
                    }

                    // Right side: crisp live status / last result (no bulky stacked toast banner!)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some((msg, is_err, ts)) = &toast
                            && ts.elapsed() < Duration::from_secs(18)
                        {
                            let col = if *is_err { ROSE_SOFT } else { ACCENT_BRIGHT };
                            ui.label(RichText::new(msg).size(12.0).strong().color(col));
                        } else if let Some(rep) = &last_report {
                            ui.label(
                                RichText::new(format!(
                                    "Lần gần nhất: -{:.2} GB ({}ms · {})",
                                    rep.freed_gb(),
                                    rep.elapsed_ms,
                                    &rep.timestamp[11..]
                                ))
                                .monospace()
                                .size(12.0)
                                .color(TEXT_SECONDARY),
                            );
                        } else {
                            ui.label(
                                RichText::new("Sẵn sàng · An toàn không đóng app")
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                        }
                    });
                });
            });

        // ================= MAIN CONTENT =================
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG_CANVAS)
                    .inner_margin(egui::Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.active_tab {
                        ActiveTab::Optimize => self.render_optimize_tab(ui, &processes, power_mode),
                        ActiveTab::Processes => self.render_processes_tab(ui, &processes),
                        ActiveTab::GpuRouter => self.render_gpu_tab(ui),
                        ActiveTab::GuardAndLog => {
                            self.render_guard_tab(ui, &logs, startup_installed, ctx)
                        }
                    });
            });
    }
}

impl CleanerApp {
    fn render_optimize_tab(
        &mut self,
        ui: &mut egui::Ui,
        processes: &[ProcessGroup],
        power_mode: PowerMode,
    ) {
        let mut proc_map: HashMap<String, (usize, f64)> = HashMap::new();
        for g in processes {
            proc_map.insert(
                g.name.to_lowercase(),
                (g.pids.len(), g.ram_bytes as f64 / 1_048_576.0),
            );
        }

        let mut changed = false;
        let mut switch_power: Option<PowerMode> = None;

        // Compact Preset + Power Mode Strip
        ui.horizontal(|ui| {
            ui.label(RichText::new("Chế độ nhanh:").size(12.5).color(TEXT_SECONDARY));
            if pill_action_button(ui, "Nhanh & Êm (~0.25s)", false) {
                if let Ok(mut st) = self.shared.lock() {
                    st.config.apply_fast_preset();
                    save_config(&st.config);
                }
                self.set_toast("Đã chọn gói Nhanh & Êm (0 khựng, bỏ Combine nặng CPU).".into(), false);
            }
            if pill_action_button(ui, "Xả Sâu (Tối đa GB)", false) {
                if let Ok(mut st) = self.shared.lock() {
                    st.config.apply_deep_preset();
                    save_config(&st.config);
                }
                self.set_toast("Đã chọn gói Xả Sâu (thêm Combine Memory + Dọn Temp).".into(), false);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if power_mode == PowerMode::HighPerformance {
                    if pill_action_button(ui, "Chuyển nguồn Cân bằng (hạ nhiệt i5-8265U)", true) {
                        switch_power = Some(PowerMode::Balanced);
                    }
                } else if pill_action_button(ui, "Bật Hiệu năng cao", false) {
                    switch_power = Some(PowerMode::HighPerformance);
                }
            });
        });

        if let Some(target_mode) = switch_power {
            if win_sys::set_power_mode(target_mode) {
                if let Ok(mut st) = self.shared.lock() {
                    st.power_mode = win_sys::get_active_power_mode();
                }
                self.set_toast(format!("Đã chuyển nguồn Windows sang: {}", target_mode.label()), false);
            } else {
                self.set_toast("Không đổi được Power Plan trên máy này.".into(), true);
            }
        }

        ui.add_space(12.0);

        let mut st = self.shared.lock().unwrap();
        let cfg = &mut st.config;

        // 2-Column Clean Deck (everything visible at a glance, zero cramped vertical scroll!)
        ui.columns(2, |cols| {
            // === LEFT COLUMN: RAM KERNEL + OPTIONAL KILL/DISK ===
            surface_card().show(&mut cols[0], |ui| {
                card_title(ui, "Giựt RAM Kernel", "An toàn · Không đóng app");
                ui.add_space(6.0);

                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_trim_working_sets,
                    "Cắt RAM nhàn rỗi mọi app",
                    "Song song 8 luồng",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_skip_foreground,
                    "Giữ mượt app đang mở",
                    "Bỏ qua cửa sổ hiện tại",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_flush_file_cache,
                    "Xả System File Cache",
                    "Giựt thêm 0.5–1.5 GB",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_purge_standby,
                    "Xả Standby & Modified List",
                    "Thay RAMMap",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_flush_registry,
                    "Dọn Registry & DNS Cache",
                    "Nhẹ & tức thì",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_combine_memory,
                    "Gộp trang nhớ trùng (Sâu)",
                    "Tốn thêm ~1.5s",
                );
                // Keep flush_modified synced with purge_standby for best reclamation
                cfg.tick_flush_modified = cfg.tick_purge_standby;
                cfg.tick_flush_dns = cfg.tick_flush_registry;
            });

            cols[0].add_space(12.0);

            surface_card().show(&mut cols[0], |ui| {
                card_title(ui, "Kill nhanh & Dọn rác", "Mặc định tắt");
                ui.add_space(6.0);

                let zalo_mb = proc_map.get("zalo.exe").map(|v| v.1).unwrap_or(0.0);
                let edge_mb = proc_map.get("msedge.exe").map(|v| v.1).unwrap_or(0.0);

                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_kill_zalo,
                    "Tắt hẳn Zalo Desktop",
                    &format!("{:.0} MB", zalo_mb),
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_kill_edge,
                    "Tắt Microsoft Edge (đóng tab)",
                    &format!("{:.0} MB", edge_mb),
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_wsl_shutdown,
                    "Tắt WSL / Docker (vmmem)",
                    "wsl --shutdown",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_restart_explorer,
                    "Khởi động lại Explorer",
                    "~200 MB",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_clean_temp,
                    "Dọn file tạm %TEMP%",
                    "An toàn",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_clean_dev_cache,
                    "Dọn Cache web & npm/bun",
                    "Giữ đăng nhập",
                );
            });

            // === RIGHT COLUMN: CPU ECOQOS + PROBALANCE ===
            surface_card().show(&mut cols[1], |ui| {
                card_title(ui, "Hãm CPU nền (EcoQoS)", "Chống quạt hú i5-8265U");
                ui.add_space(6.0);

                changed |= toggle_row(
                    ui,
                    &mut cfg.tick_eco_qos_enabled,
                    "Bật EcoQoS khi bấm Giựt",
                    "Efficiency Mode",
                );

                ui.add_space(4.0);
                draw_hairline(ui);
                ui.add_space(4.0);

                for target in &mut cfg.eco_targets {
                    let mut count = 0usize;
                    let mut ram_mb = 0.0f64;
                    for p in &target.processes {
                        if let Some((c, mb)) = proc_map.get(&p.to_lowercase()) {
                            count += c;
                            ram_mb += mb;
                        }
                    }
                    let badge = if count > 0 {
                        format!("{}p · {:.0} MB", count, ram_mb)
                    } else {
                        "nghỉ".into()
                    };
                    let highlight = count > 0 && ram_mb >= 80.0;
                    changed |= toggle_row_colored(ui, &mut target.enabled, &target.label, &badge, highlight);
                }
            });

            cols[1].add_space(12.0);

            surface_card().show(&mut cols[1], |ui| {
                card_title(ui, "Bảo vệ tự động (Chạy ngầm)", "0% thủ công");
                ui.add_space(6.0);

                changed |= toggle_row(
                    ui,
                    &mut cfg.guard_enabled,
                    &format!("Tự xả RAM khi >= {:.1} GB", cfg.guard_threshold_gb),
                    &format!("Quét mỗi {}s", cfg.guard_interval_sec),
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.probalance_enabled,
                    "ProBalance chống treo CPU",
                    "CPU >78% tự hãm nền",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.auto_foreground_boost,
                    "Foreground Boost (ưu tiên cửa sổ chính)",
                    "Tự nhả EcoQoS",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.auto_freeze_enabled,
                    &format!("Smart Auto-Freeze (rảnh >={}p)", cfg.auto_freeze_idle_min),
                    "Né nhạc & tải file",
                );
            });
        });

        if changed {
            save_config(cfg);
        }
    }

    fn render_processes_tab(&mut self, ui: &mut egui::Ui, processes: &[ProcessGroup]) {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.proc_filter)
                    .hint_text("Tìm nhanh tiến trình (edge, zalo, powertoys...)")
                    .desired_width(280.0),
            );
            ui.add_space(10.0);
            if pill_action_button(ui, "Sắp xếp: RAM", self.proc_sort == SortBy::Ram) {
                self.proc_sort = SortBy::Ram;
            }
            if pill_action_button(ui, "Sắp xếp: CPU", self.proc_sort == SortBy::Cpu) {
                self.proc_sort = SortBy::Cpu;
            }
        });

        ui.add_space(10.0);

        let filter_l = self.proc_filter.trim().to_lowercase();
        let mut filtered: Vec<ProcessGroup> = processes
            .iter()
            .filter(|g| filter_l.is_empty() || g.name.to_lowercase().contains(&filter_l))
            .cloned()
            .collect();

        match self.proc_sort {
            SortBy::Ram => filtered.sort_by(|a, b| b.ram_bytes.cmp(&a.ram_bytes)),
            SortBy::Cpu => filtered.sort_by(|a, b| {
                b.cpu_pct
                    .partial_cmp(&a.cpu_pct)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }

        surface_card().show(ui, |ui| {
            egui::Grid::new("proc_grid_v2")
                .num_columns(5)
                .spacing([14.0, 8.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Ứng dụng").size(12.0).strong().color(TEXT_SECONDARY));
                    ui.label(RichText::new("Proc").size(12.0).strong().color(TEXT_SECONDARY));
                    ui.label(RichText::new("RAM").size(12.0).strong().color(TEXT_SECONDARY));
                    ui.label(RichText::new("CPU").size(12.0).strong().color(TEXT_SECONDARY));
                    ui.label(RichText::new("Hành động").size(12.0).strong().color(TEXT_SECONDARY));
                    ui.end_row();

                    for g in filtered.iter().take(32) {
                        let mb = g.ram_bytes as f64 / 1_048_576.0;
                        let ram_col = if mb >= 450.0 {
                            ROSE_SOFT
                        } else if mb >= 140.0 {
                            AMBER_SOFT
                        } else {
                            TEXT_PRIMARY
                        };

                        ui.label(RichText::new(&g.name).size(13.0).strong().color(TEXT_PRIMARY));
                        ui.label(RichText::new(format!("{}", g.pids.len())).monospace().size(12.5).color(TEXT_SECONDARY));
                        ui.label(RichText::new(format!("{:>6.1} MB", mb)).monospace().size(12.5).strong().color(ram_col));
                        ui.label(
                            RichText::new(format!("{:>4.1}%", g.cpu_pct))
                                .monospace()
                                .size(12.5)
                                .color(if g.cpu_pct >= 10.0 { AMBER_SOFT } else { TEXT_SECONDARY }),
                        );

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            let is_frozen = self
                                .shared
                                .lock()
                                .map(|s| s.freezer.is_frozen(&g.name))
                                .unwrap_or(false);
                            let forbidden = win_sys::is_freeze_forbidden(&g.name);

                            if compact_row_btn(ui, "Trim", false) {
                                let (ok, _) = win_sys::trim_pids(&g.pids);
                                self.set_toast(format!("Đã Trim {} ({} proc)", g.name, ok), false);
                            }
                            if compact_row_btn(ui, "EcoQoS", false) {
                                let r = win_sys::set_eco_qos_for_pids(&g.pids, true);
                                self.set_toast(
                                    format!("Đã bật EcoQoS + I/O Low cho {} ({} proc)", g.name, r.affected),
                                    false,
                                );
                            }
                            if !forbidden {
                                if is_frozen {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Rã đông").size(11.5).strong().color(ICE_TEXT),
                                            )
                                            .fill(ICE_BG)
                                            .corner_radius(CornerRadius::same(5))
                                            .min_size(Vec2::new(58.0, 22.0)),
                                        )
                                        .clicked()
                                    {
                                        let n = self
                                            .shared
                                            .lock()
                                            .map(|mut s| s.freezer.resume_by_name(&g.name, "Manual"))
                                            .unwrap_or(0);
                                        self.set_toast(format!("Đã rã đông {} ({n} proc)", g.name), false);
                                    }
                                } else if compact_row_btn(ui, "Đóng băng", false) {
                                    let res = self
                                        .shared
                                        .lock()
                                        .map(|mut s| s.freezer.freeze_group(g, "Manual"))
                                        .unwrap_or(Err("Lỗi khóa state".into()));
                                    match res {
                                        Ok(n) => self.set_toast(
                                            format!("Đã đóng băng {} ({n} proc) — click lại app để tự rã đông!", g.name),
                                            false,
                                        ),
                                        Err(e) => self.set_toast(e, true),
                                    }
                                }
                            }
                            if compact_row_btn(ui, "Kill", true) {
                                if is_frozen
                                    && let Ok(mut st) = self.shared.lock()
                                {
                                    let _ = st.freezer.resume_by_name(&g.name, "Before Kill");
                                }
                                let k = win_sys::kill_pids(&g.pids);
                                self.set_toast(format!("Đã tắt {} ({} proc)", g.name, k), false);
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    }

    fn render_gpu_tab(&mut self, ui: &mut egui::Ui) {
        // Poll NVML only while user is viewing this tab (keeps MX130 sleeping 0W otherwise!)
        if self.last_gpu_poll.elapsed() >= Duration::from_secs(4) {
            self.last_gpu_poll = Instant::now();
            self.nvidia_stats = gpu::query_nvidia_nvml();
        }

        // Top 2-GPU Overview Pair
        ui.columns(2, |cols| {
            surface_card().show(&mut cols[0], |ui| {
                card_title(ui, "GPU 0 · Intel UHD 620", "Tiết kiệm · QuickSync");
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Dùng chung RAM hệ thống 20 GB & nguồn 15W với CPU.")
                        .size(12.0)
                        .color(TEXT_SECONDARY),
                );
                ui.label(
                    RichText::new("Tối ưu cho: App nền (Zalo, PowerToys, Rust Cleaner) & xem video YouTube.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
            });

            surface_card().show(&mut cols[1], |ui| {
                let title = if self.nvidia_stats.available && !self.nvidia_stats.name.is_empty() {
                    format!("GPU 1 · {}", self.nvidia_stats.name)
                } else {
                    "GPU 1 · NVIDIA GeForce MX130".into()
                };
                let status_meta = if self.nvidia_stats.available {
                    if self.nvidia_stats.temp_c == 0 && self.nvidia_stats.vram_used_mb == 0 {
                        "Đang ngủ (0W)".into()
                    } else {
                        format!(
                            "Tải {}% · {}°C",
                            self.nvidia_stats.gpu_util_pct, self.nvidia_stats.temp_c
                        )
                    }
                } else {
                    "Không tìm thấy NVML".into()
                };
                card_title(ui, &title, &status_meta);
                ui.add_space(6.0);

                let total_vram = self.nvidia_stats.vram_total_mb.max(2048);
                let used_vram = self.nvidia_stats.vram_used_mb;
                let ratio = (used_vram as f32 / total_vram as f32).clamp(0.0, 1.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("VRAM riêng (GDDR5):").size(12.0).color(TEXT_SECONDARY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{} / {} MB", used_vram, total_vram))
                                .monospace()
                                .size(12.5)
                                .strong()
                                .color(ACCENT_BRIGHT),
                        );
                    });
                });
                ui.add_space(4.0);
                draw_custom_meter(ui, ratio, metric_color(ratio), None);
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Tách hoàn toàn khỏi RAM 20 GB — lý tưởng cho IDE nặng, WebGL, game & app Rust/wgpu.")
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
            });
        });

        ui.add_space(10.0);

        // Action Bar
        ui.horizontal(|ui| {
            if pill_action_button(ui, "Phân tải 2 GPU thông minh (Split-Load)", true) {
                let mut ok_cnt = 0usize;
                for app in &mut self.gpu_apps {
                    if gpu::set_gpu_preference(&app.exe_path, app.recommended) {
                        app.pref = app.recommended;
                        ok_cnt += 1;
                    }
                }
                self.set_toast(
                    format!("Đã áp dụng Split-Load 2 GPU cho {ok_cnt} app (khởi động lại app để hiệu lực)."),
                    false,
                );
            }

            if pill_action_button(ui, "+ Thêm file .exe bất kỳ (gán MX130)", false)
                && let Some(picked) = gpu::pick_exe_file_dialog()
            {
                if gpu::set_gpu_preference(&picked, GpuPref::NvidiaHighPerf) {
                    self.gpu_apps = gpu::discover_gpu_apps();
                    self.set_toast(format!("Đã gán MX130 2GB cho: {picked}"), false);
                } else {
                    self.set_toast("Không ghi được DirectX GPU preference.".into(), true);
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if compact_row_btn(ui, "Đo lại", false) {
                    self.nvidia_stats = gpu::query_nvidia_nvml();
                    self.gpu_apps = gpu::discover_gpu_apps();
                }
                if pill_action_button(ui, "Dọn rác entry cũ", false) {
                    let removed = gpu::cleanup_dead_gpu_entries();
                    self.gpu_apps = gpu::discover_gpu_apps();
                    self.set_toast(format!("Đã dọn {removed} đường dẫn app cũ trong DirectX Registry."), false);
                }
            });
        });

        ui.add_space(10.0);

        // App GPU Routing Table
        surface_card().show(ui, |ui| {
            card_title(
                ui,
                "Định tuyến GPU theo từng ứng dụng",
                "Khởi động lại app sau khi đổi để Windows áp dụng",
            );
            ui.add_space(8.0);

            let mut toast_msg: Option<String> = None;

            egui::Grid::new("gpu_router_grid")
                .num_columns(3)
                .spacing([14.0, 8.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Ứng dụng").size(12.0).strong().color(TEXT_SECONDARY));
                    ui.label(RichText::new("Nhóm").size(12.0).strong().color(TEXT_SECONDARY));
                    ui.label(RichText::new("GPU chỉ định").size(12.0).strong().color(TEXT_SECONDARY));
                    ui.end_row();

                    for app in &mut self.gpu_apps {
                        ui.label(
                            RichText::new(&app.display_name)
                                .size(13.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        )
                        .on_hover_text(&app.exe_path);

                        ui.label(RichText::new(app.category).size(12.0).color(TEXT_MUTED));

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (target, label) in [
                                (GpuPref::Auto, "Tự động"),
                                (GpuPref::IntelPowerSaving, "Intel iGPU"),
                                (GpuPref::NvidiaHighPerf, "MX130 2GB"),
                            ] {
                                let active = app.pref == target;
                                let (fill, col) = if active {
                                    match target {
                                        GpuPref::NvidiaHighPerf => (Color32::from_rgb(16, 61, 46), ACCENT_BRIGHT),
                                        GpuPref::IntelPowerSaving => (Color32::from_rgb(26, 46, 74), Color32::from_rgb(125, 211, 252)),
                                        GpuPref::Auto => (BG_SUBTLE, TEXT_PRIMARY),
                                    }
                                } else {
                                    (BG_CANVAS, TEXT_MUTED)
                                };
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(label).size(11.5).color(col))
                                            .fill(fill)
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                if active { BORDER_SUBTLE } else { Color32::TRANSPARENT },
                                            ))
                                            .corner_radius(CornerRadius::same(5))
                                            .min_size(Vec2::new(72.0, 23.0)),
                                    )
                                    .clicked()
                                    && app.pref != target
                                    && gpu::set_gpu_preference(&app.exe_path, target)
                                {
                                    app.pref = target;
                                    toast_msg = Some(format!(
                                        "Đã gán {} → {} (mở lại app để áp dụng)",
                                        app.display_name, label
                                    ));
                                }
                            }
                        });
                        ui.end_row();
                    }
                });

            if let Some(m) = toast_msg {
                self.set_toast(m, false);
            }
        });
    }

    fn render_guard_tab(
        &mut self,
        ui: &mut egui::Ui,
        logs: &[String],
        startup_installed: bool,
        ctx: &egui::Context,
    ) {
        let mut changed = false;
        let mut action_install: Option<bool> = None;

        {
            let mut st = self.shared.lock().unwrap();
            let total_gb = st.mem.total_gb().max(8.0);
            let max_slider = (total_gb - 1.0).max(8.0);
            let cfg = &mut st.config;

            surface_card().show(ui, |ui| {
                card_title(ui, "Auto-Guard tự xả RAM", "Quét nền siêu nhẹ · Không tốn CPU");
                ui.add_space(8.0);

                changed |= toggle_row(
                    ui,
                    &mut cfg.guard_enabled,
                    "Bật tự động xả RAM khi vượt ngưỡng",
                    "Chỉ xả an toàn",
                );

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Ngưỡng kích hoạt:").size(13.0).color(TEXT_SECONDARY));
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut cfg.guard_threshold_gb, 6.0..=max_slider)
                                .step_by(0.5)
                                .suffix(" GB"),
                        )
                        .changed();
                    let pct = (cfg.guard_threshold_gb / total_gb) * 100.0;
                    ui.label(
                        RichText::new(format!("({:.0}% tổng RAM)", pct))
                            .monospace()
                            .size(12.0)
                            .color(ACCENT_BRIGHT),
                    );
                });

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Chu kỳ kiểm tra:").size(13.0).color(TEXT_SECONDARY));
                    changed |= ui
                        .add(egui::Slider::new(&mut cfg.guard_interval_sec, 3..=60).suffix(" giây"))
                        .changed();
                    ui.add_space(16.0);
                    ui.label(RichText::new("Cooldown:").size(13.0).color(TEXT_SECONDARY));
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut cfg.guard_cooldown_sec, 30..=600)
                                .step_by(15.0)
                                .suffix(" giây"),
                        )
                        .changed();
                });

                ui.add_space(6.0);
                changed |= toggle_row(
                    ui,
                    &mut cfg.guard_also_eco_qos,
                    "Kèm bật EcoQoS cho app nền khi tự xả",
                    "Khuyên bật",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.probalance_enabled,
                    "ProBalance: Tự hãm tiến trình nền khi CPU > 78%",
                    "Né rustc/cargo",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.auto_foreground_boost,
                    "Foreground Boost: Luôn giữ ưu tiên cao cho cửa sổ đang mở",
                    "Tự động 100%",
                );
                changed |= toggle_row(
                    ui,
                    &mut cfg.auto_freeze_enabled,
                    "Smart Auto-Freeze: Đóng băng app nặng khi rảnh (0% CPU)",
                    "4 cảm biến an toàn",
                );
                if cfg.auto_freeze_enabled {
                    ui.horizontal(|ui| {
                        ui.add_space(36.0);
                        ui.label(RichText::new("Thời gian rảnh trước khi đóng băng:").size(12.5).color(TEXT_SECONDARY));
                        changed |= ui
                            .add(egui::Slider::new(&mut cfg.auto_freeze_idle_min, 2..=30).suffix(" phút"))
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(36.0);
                        ui.label(
                            RichText::new("Chỉ đóng băng khi CPU < 2% & I/O mạng+đĩa < 128 KB/10s (không ngắt nhạc YouTube, không ngắt tải video, tự rã đông < 0.15s khi click lại!).")
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                    });
                }
            });

            if changed {
                save_config(cfg);
            }
        }

        ui.add_space(12.0);

        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Tự khởi động cùng Windows (Task Scheduler Admin)")
                            .size(14.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    let sub = if startup_installed {
                        "● Đang bật: RustCleanerGuard (tự mở ẩn dưới khay, có sẵn quyền Admin)"
                    } else {
                        "○ Chưa bật: Cài 1 lần để tự bảo vệ mỗi khi mở laptop mà không hiện UAC"
                    };
                    ui.label(
                        RichText::new(sub)
                            .size(12.0)
                            .color(if startup_installed { ACCENT_BRIGHT } else { AMBER_SOFT }),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if startup_installed {
                        if pill_action_button(ui, "Gỡ tự chạy", false) {
                            action_install = Some(false);
                        }
                    } else if pill_action_button(ui, "Cài tự chạy Admin", true) {
                        action_install = Some(true);
                    }
                });
            });
        });

        if let Some(do_install) = action_install {
            if !self.is_admin {
                self.set_toast(
                    "Hãy bấm 'Cấp quyền Admin' góc trên trước rồi cài tự chạy!".into(),
                    true,
                );
            } else {
                let res = if do_install {
                    win_sys::install_startup_task()
                } else {
                    win_sys::uninstall_startup_task()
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
                ctx.request_repaint();
            }
        }

        ui.add_space(12.0);

        surface_card().show(ui, |ui| {
            ui.horizontal(|ui| {
                card_title(ui, "Nhật ký hoạt động", &format!("{}", log_path().display()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if compact_row_btn(ui, "Làm mới", false)
                        && let Ok(mut st) = self.shared.lock()
                    {
                        st.logs = read_recent_logs(80);
                    }
                });
            });
            ui.add_space(8.0);
            egui::Frame::new()
                .fill(BG_CANVAS)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    if logs.is_empty() {
                        ui.label(
                            RichText::new("Chưa có lịch sử — bấm 'Giựt RAM & Hãm CPU' để chạy lần đầu.")
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                    } else {
                        for line in logs.iter().rev().take(24) {
                            ui.label(
                                RichText::new(line)
                                    .monospace()
                                    .size(11.5)
                                    .color(TEXT_SECONDARY),
                            );
                        }
                    }
                });
        });
    }
}

// ================= CUSTOM REFACTORING-UI WIDGETS =================

fn surface_card() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(14))
}

fn card_title(ui: &mut egui::Ui, title: &str, meta: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(14.0).strong().color(TEXT_PRIMARY));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(meta).size(11.5).color(TEXT_MUTED));
        });
    });
}

fn draw_hairline(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BORDER_SUBTLE);
}

/// Custom dark-themed rounded meter with optional Auto-Guard / ProBalance threshold marker.
fn draw_custom_meter(ui: &mut egui::Ui, ratio: f32, fill: Color32, marker: Option<f32>) {
    let desired = Vec2::new(ui.available_width(), 8.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter();

    // Dark recessed track (NEVER blinding white!)
    p.rect_filled(rect, CornerRadius::same(4), BG_TRACK);

    // Active filled bar
    let w = (rect.width() * ratio.clamp(0.0, 1.0)).max(if ratio > 0.0 { 4.0 } else { 0.0 });
    let fill_rect = Rect::from_min_size(rect.min, Vec2::new(w, rect.height()));
    p.rect_filled(fill_rect, CornerRadius::same(4), fill);

    // Optional threshold tick marker (e.g. 15 GB line on RAM meter)
    if let Some(m) = marker {
        let mx = rect.left() + rect.width() * m.clamp(0.02, 0.98);
        p.line_segment(
            [Pos2::new(mx, rect.top() - 2.0), Pos2::new(mx, rect.bottom() + 2.0)],
            Stroke::new(2.0_f32, TEXT_PRIMARY),
        );
    }
}

fn toggle_row(ui: &mut egui::Ui, value: &mut bool, label: &str, right_hint: &str) -> bool {
    toggle_row_colored(ui, value, label, right_hint, false)
}

/// Full-width clickable row with crisp iOS/Linear switch toggle + high-contrast text (WCAG AAA).
fn toggle_row_colored(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: &str,
    right_hint: &str,
    accent_hint: bool,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 28.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    let mut changed = false;

    if response.clicked() {
        *value = !*value;
        changed = true;
    }

    let p = ui.painter();
    if response.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), BG_SUBTLE);
    }

    // Switch pill on the left (32x18)
    let sw_w = 32.0;
    let sw_h = 18.0;
    let sw_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 4.0, rect.center().y - sw_h * 0.5),
        Vec2::new(sw_w, sw_h),
    );
    let track_col = if *value { ACCENT } else { Color32::from_rgb(45, 58, 84) };
    p.rect_filled(sw_rect, CornerRadius::same(9), track_col);

    let knob_r = 6.5;
    let knob_x = if *value {
        sw_rect.right() - knob_r - 2.5
    } else {
        sw_rect.left() + knob_r + 2.5
    };
    let knob_col = if *value { Color32::WHITE } else { Color32::from_rgb(203, 213, 225) };
    p.circle_filled(Pos2::new(knob_x, sw_rect.center().y), knob_r, knob_col);

    // High-contrast label
    let text_col = if *value { TEXT_PRIMARY } else { TEXT_SECONDARY };
    p.text(
        Pos2::new(sw_rect.right() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(13.0),
        text_col,
    );

    // Right-aligned tabular metadata
    if !right_hint.is_empty() {
        let hint_col = if accent_hint { AMBER_SOFT } else { TEXT_MUTED };
        p.text(
            Pos2::new(rect.right() - 6.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            right_hint,
            egui::FontId::monospace(11.5),
            hint_col,
        );
    }

    changed
}

fn seg_tab(ui: &mut egui::Ui, current: &mut ActiveTab, target: ActiveTab, label: &str) {
    let selected = *current == target;
    let fill = if selected { BG_SUBTLE } else { Color32::TRANSPARENT };
    let text_col = if selected { TEXT_PRIMARY } else { TEXT_SECONDARY };
    if ui
        .add(
            egui::Button::new(RichText::new(label).size(12.5).strong().color(text_col))
                .fill(fill)
                .corner_radius(CornerRadius::same(6))
                .min_size(Vec2::new(82.0, 26.0)),
        )
        .clicked()
    {
        *current = target;
    }
}

fn pill_action_button(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    let (fill, border, text_col) = if active {
        (Color32::from_rgb(16, 58, 47), ACCENT, ACCENT_BRIGHT)
    } else {
        (BG_CARD, BORDER_SUBTLE, TEXT_PRIMARY)
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(text_col))
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(CornerRadius::same(6)),
    )
    .clicked()
}

fn compact_row_btn(ui: &mut egui::Ui, label: &str, danger: bool) -> bool {
    let (fill, text_col) = if danger {
        (Color32::from_rgb(63, 23, 33), ROSE_SOFT)
    } else {
        (BG_SUBTLE, TEXT_PRIMARY)
    };
    let resp = ui.add(
        egui::Button::new(RichText::new(label).size(11.5).color(text_col))
            .fill(fill)
            .corner_radius(CornerRadius::same(5))
            .min_size(Vec2::new(46.0, 22.0)),
    );
    if danger && resp.hovered() {
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, ROSE),
            StrokeKind::Inside,
        );
    }
    resp.clicked()
}

fn metric_color(ratio: f32) -> Color32 {
    if ratio >= 0.80 {
        ROSE
    } else if ratio >= 0.65 {
        AMBER
    } else {
        ACCENT_BRIGHT
    }
}

fn apply_visual_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.window_fill = BG_CANVAS;
    visuals.panel_fill = BG_CANVAS;
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.faint_bg_color = BG_SHELL;

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.inactive.bg_fill = BG_SUBTLE;
    visuals.widgets.inactive.weak_bg_fill = BG_CARD;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(39, 52, 78);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, ACCENT_DARK_TEXT);

    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_DARK_TEXT);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    ctx.set_style(style);
}

fn setup_vietnamese_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    for (name, path) in [
        ("segoe_ui", r"C:\Windows\Fonts\segoeui.ttf"),
        ("arial", r"C:\Windows\Fonts\arial.ttf"),
        ("segoe_sym", r"C:\Windows\Fonts\seguisym.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), FontData::from_owned(bytes).into());
            if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                if name == "segoe_ui" {
                    fam.insert(0, name.to_owned());
                } else {
                    fam.push(name.to_owned());
                }
            }
        }
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consolas".to_owned(), FontData::from_owned(bytes).into());
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.insert(0, "consolas".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}
