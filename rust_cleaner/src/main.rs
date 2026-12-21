#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleaner;
mod config;
mod engine;
mod freezer;
mod gpu;
mod tray;
mod ui;
mod win_sys;

use eframe::egui;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start_minimized = args.iter().any(|a| a == "--minimized" || a == "-m");
    let clean_now = args.iter().any(|a| a == "--clean-now" || a == "--once");

    if clean_now {
        attach_parent_console();
        let cfg = config::load_config();
        let report = engine::execute_tick_clean(&cfg, "CLI");
        println!("{}", report.summary_line());
        return;
    }

    // Ensure single running instance; if already running, bring its window up
    let _mutex_guard = match win_sys::check_single_instance() {
        Some(h) => h,
        None => return,
    };

    let icon_rgba = tray::generate_icon_rgba(64);
    let viewport = egui::ViewportBuilder::default()
        .with_title(win_sys::WINDOW_TITLE)
        .with_inner_size([860.0, 640.0])
        .with_min_inner_size([760.0, 540.0])
        .with_icon(egui::IconData {
            rgba: icon_rgba,
            width: 64,
            height: 64,
        });

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let _ = eframe::run_native(
        win_sys::WINDOW_TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(ui::CleanerApp::new(cc, start_minimized)))),
    );
}

fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
