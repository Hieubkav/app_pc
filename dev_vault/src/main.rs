#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod db;
mod ui;
mod win_clip;

use eframe::egui;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--verify-db") {
        let vault = db::VaultDb::open().expect("Failed to open VaultDb");
        let cmds = vault.list_commands();
        let prms = vault.list_prompts();
        println!(
            "DB OK: {} | commands={} | prompts={}",
            vault.path.display(),
            cmds.len(),
            prms.len()
        );
        return;
    }

    let _mutex_guard = match win_clip::check_single_instance() {
        Some(h) => h,
        None => return,
    };

    let icon_rgba = generate_window_icon_rgba(64);
    let viewport = egui::ViewportBuilder::default()
        .with_title(win_clip::WINDOW_TITLE)
        .with_inner_size([1120.0, 720.0])
        .with_min_inner_size([840.0, 560.0])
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
        win_clip::WINDOW_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(ui::DevVaultApp::new(cc)))),
    );
}

fn generate_window_icon_rgba(size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let sub = 2u32;
    let inv_sub = 1.0 / (sub as f32);
    let samples = (sub * sub) as f32;

    for py in 0..size {
        for px in 0..size {
            let (mut ar, mut ag, mut ab, mut aa) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..sub {
                for sx in 0..sub {
                    let x = ((px as f32 + (sx as f32 + 0.5) * inv_sub) / s) * 2.0 - 1.0;
                    let y = ((py as f32 + (sy as f32 + 0.5) * inv_sub) / s) * 2.0 - 1.0;
                    let qx = x.abs() - 0.54;
                    let qy = y.abs() - 0.54;
                    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - 0.34;
                    if d <= 0.0 {
                        let t = ((x * 0.45 + y * 0.55) + 1.0) * 0.5;
                        let mut r = 0.36 * (1.0 - t) + 0.16 * t;
                        let mut g = 0.31 * (1.0 - t) + 0.39 * t;
                        let mut b = 0.94 * (1.0 - t) + 0.91 * t;
                        if seg(x, y, -0.44, -0.26, -0.08, 0.0)
                            .min(seg(x, y, -0.08, 0.0, -0.44, 0.26))
                            .min(seg(x, y, 0.04, 0.26, 0.46, 0.26))
                            < 0.09
                        {
                            r = 0.99;
                            g = 0.99;
                            b = 1.0;
                        }
                        ar += r;
                        ag += g;
                        ab += b;
                        aa += 1.0;
                    }
                }
            }
            let idx = ((py * size + px) * 4) as usize;
            let a = (aa / samples).clamp(0.0, 1.0);
            if a > 0.001 {
                out[idx] = ((ar / aa).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[idx + 1] = ((ag / aa).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[idx + 2] = ((ab / aa).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[idx + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    out
}

fn seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let h = (((px - ax) * (bx - ax) + (py - ay) * (by - ay))
        / ((bx - ax).powi(2) + (by - ay).powi(2) + 1e-6))
    .clamp(0.0, 1.0);
    ((px - ax - (bx - ax) * h).powi(2) + (py - ay - (by - ay) * h).powi(2)).sqrt()
}
