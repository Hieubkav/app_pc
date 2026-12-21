use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    CleanNow,
    EcoNow,
    ToggleGuard,
    Quit,
}

#[derive(Clone)]
pub struct TrayMenuIds {
    pub show: MenuId,
    pub clean: MenuId,
    pub eco: MenuId,
    pub toggle_guard: MenuId,
    pub quit: MenuId,
}

pub struct TrayController {
    pub tray: TrayIcon,
    pub ids: TrayMenuIds,
}

impl TrayController {
    pub fn new() -> Result<Self, String> {
        let menu = Menu::new();
        let item_show = MenuItem::new("Mở Rust Cleaner", true, None);
        let item_clean = MenuItem::new("Giựt RAM && Hãm CPU ngay", true, None);
        let item_eco = MenuItem::new("Bật EcoQoS cho app nền", true, None);
        let item_toggle_guard = MenuItem::new("Bật / Tắt Auto-Guard", true, None);
        let item_quit = MenuItem::new("Thoát hẳn", true, None);

        let ids = TrayMenuIds {
            show: item_show.id().clone(),
            clean: item_clean.id().clone(),
            eco: item_eco.id().clone(),
            toggle_guard: item_toggle_guard.id().clone(),
            quit: item_quit.id().clone(),
        };

        let _ = menu.append(&item_show);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item_clean);
        let _ = menu.append(&item_eco);
        let _ = menu.append(&item_toggle_guard);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item_quit);

        let rgba = generate_icon_rgba(32);
        let icon = Icon::from_rgba(rgba, 32, 32).map_err(|e| format!("Icon error: {e}"))?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Rust Cleaner — Auto-Guard đang chạy")
            .with_icon(icon)
            .build()
            .map_err(|e| format!("Tray build error: {e}"))?;

        Ok(Self { tray, ids })
    }

    pub fn set_tooltip(&self, tip: &str) {
        let _ = self.tray.set_tooltip(Some(tip));
    }
}

pub fn poll_tray_actions(ids: &TrayMenuIds) -> Vec<TrayAction> {
    let mut actions = Vec::new();

    while let Ok(ev) = MenuEvent::receiver().try_recv() {
        if ev.id == ids.show {
            actions.push(TrayAction::ShowWindow);
        } else if ev.id == ids.clean {
            actions.push(TrayAction::CleanNow);
        } else if ev.id == ids.eco {
            actions.push(TrayAction::EcoNow);
        } else if ev.id == ids.toggle_guard {
            actions.push(TrayAction::ToggleGuard);
        } else if ev.id == ids.quit {
            actions.push(TrayAction::Quit);
        }
    }

    while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = ev
        {
            actions.push(TrayAction::ShowWindow);
        } else if let TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } = ev
        {
            actions.push(TrayAction::ShowWindow);
        }
    }

    actions
}

/// 4x4 supersampled squircle emblem matching build.rs .exe icon 1:1.
pub fn generate_icon_rgba(size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let sub = 4u32;
    let inv_sub = 1.0 / (sub as f32);
    let samples = (sub * sub) as f32;

    for py in 0..size {
        for px in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..sub {
                for sx in 0..sub {
                    let u = ((px as f32 + (sx as f32 + 0.5) * inv_sub) / s) * 2.0 - 1.0;
                    let v = ((py as f32 + (sy as f32 + 0.5) * inv_sub) / s) * 2.0 - 1.0;
                    let (r, g, b, a) = sample_icon_pixel(u, v);
                    acc_r += r * a;
                    acc_g += g * a;
                    acc_b += b * a;
                    acc_a += a;
                }
            }

            let idx = ((py * size + px) * 4) as usize;
            let a = (acc_a / samples).clamp(0.0, 1.0);
            if a > 0.001 {
                let r = (acc_r / acc_a).clamp(0.0, 1.0);
                let g = (acc_g / acc_a).clamp(0.0, 1.0);
                let b = (acc_b / acc_a).clamp(0.0, 1.0);
                out[idx] = (r * 255.0).round() as u8;
                out[idx + 1] = (g * 255.0).round() as u8;
                out[idx + 2] = (b * 255.0).round() as u8;
                out[idx + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    out
}

fn sdf_rounded_box(x: f32, y: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = x.abs() - bx + r;
    let qy = y.abs() - by + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn point_in_poly(x: f32, y: f32, pts: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = pts.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        let intersect = ((yi > y) != (yj > y))
            && (x < (xj - xi) * (y - yi) / ((yj - yi) + 1e-6) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn sample_icon_pixel(x: f32, y: f32) -> (f32, f32, f32, f32) {
    let d = sdf_rounded_box(x, y, 0.88, 0.88, 0.34);
    if d > 0.0 {
        return (0.0, 0.0, 0.0, 0.0);
    }

    let t = ((x * 0.45 + y * 0.55) + 1.0) * 0.5;
    let mut r = 0.05 + 0.02 * (1.0 - t);
    let mut g = 0.09 + 0.06 * (1.0 - t);
    let mut b = 0.14 + 0.07 * (1.0 - t);

    let dist_center = ((x + 0.05).powi(2) + (y + 0.08).powi(2)).sqrt();
    let glow = (1.0 - dist_center / 0.85).clamp(0.0, 1.0).powf(2.0);
    r += glow * 0.04;
    g += glow * 0.32;
    b += glow * 0.24;

    if d > -0.065 {
        let top_light = ((1.0 - y) * 0.5).clamp(0.0, 1.0);
        let rim = 0.35 + 0.55 * top_light;
        r = r * 0.35 + 0.08 * rim;
        g = g * 0.35 + 0.78 * rim;
        b = b * 0.35 + 0.62 * rim;
    }

    let r_ring = (x * x + y * y).sqrt();
    if (r_ring - 0.62).abs() < 0.042 && y < 0.35 {
        let arc_t = ((x + 0.62) / 1.24).clamp(0.0, 1.0);
        r = 0.07 * (1.0 - arc_t) + 0.16 * arc_t;
        g = 0.72 * (1.0 - arc_t) + 0.88 * arc_t;
        b = 0.60 * (1.0 - arc_t) + 0.72 * arc_t;
    }

    let bolt: &[(f32, f32)] = &[
        (0.10, -0.54),
        (-0.34, 0.05),
        (-0.02, 0.05),
        (-0.14, 0.54),
        (0.36, -0.07),
        (0.04, -0.07),
    ];

    if point_in_poly(x, y, bolt) {
        let bt = ((y + 0.54) / 1.08).clamp(0.0, 1.0);
        r = 0.96 - 0.30 * bt;
        g = 1.00 - 0.04 * bt;
        b = 0.98 - 0.14 * bt;
    }

    (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), 1.0)
}
