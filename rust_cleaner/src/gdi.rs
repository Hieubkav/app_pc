//! Cached Win32 GDI Theme, Double-Buffered BackBuffer, and Zero-Alloc Paint Primitives.
//! All brushes, pens, and ClearType fonts are created ONCE per DPI and reused across frames.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DT_END_ELLIPSIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, Ellipse,
    FF_DONTCARE, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, FillRect, GetStockObject, HBITMAP, HBRUSH, HDC,
    HFONT, HPEN, LineTo, MoveToEx, NULL_PEN, OUT_DEFAULT_PRECIS, PS_SOLID, RoundRect, SRCCOPY,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};

use crate::dyn_win::{to_wide, to_wide_buf};

#[inline(always)]
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

// === Refactoring-UI Dark Obsidian + Single Emerald Brand Palette ===
pub const BG_CANVAS: u32 = rgb(11, 15, 23);
pub const BG_SHELL: u32 = rgb(15, 20, 31);
pub const BG_CARD: u32 = rgb(21, 28, 42);
pub const BG_SUBTLE: u32 = rgb(28, 37, 56);
pub const BG_HOVER: u32 = rgb(36, 48, 72);
pub const BG_TRACK: u32 = rgb(33, 44, 66);
pub const BORDER_SUBTLE: u32 = rgb(34, 46, 68);
pub const BG_STRIPE: u32 = rgb(17, 23, 35);

pub const TEXT_PRIMARY: u32 = rgb(241, 245, 249);
pub const TEXT_SECONDARY: u32 = rgb(156, 173, 198);
pub const TEXT_MUTED: u32 = rgb(108, 125, 151);

pub const ACCENT: u32 = rgb(16, 185, 129);
pub const ACCENT_BRIGHT: u32 = rgb(52, 211, 153);
pub const ACCENT_DARK: u32 = rgb(6, 22, 18);
pub const ACCENT_TINT: u32 = rgb(16, 58, 47);

pub const AMBER: u32 = rgb(245, 158, 11);
pub const AMBER_SOFT: u32 = rgb(252, 211, 77);
pub const AMBER_TINT: u32 = rgb(66, 38, 12);

pub const ROSE: u32 = rgb(244, 63, 94);
pub const ROSE_SOFT: u32 = rgb(253, 164, 175);
pub const ROSE_TINT: u32 = rgb(63, 23, 33);

pub const ICE_BG: u32 = rgb(20, 48, 76);
pub const ICE_TEXT: u32 = rgb(125, 211, 252);

pub const SWITCH_OFF: u32 = rgb(45, 58, 84);
pub const KNOB_ON: u32 = rgb(255, 255, 255);
pub const KNOB_OFF: u32 = rgb(203, 213, 225);

#[inline(always)]
pub fn s(px: i32, dpi: u32) -> i32 {
    ((px as i64 * dpi as i64) + 48) as i32 / 96
}

#[inline(always)]
pub fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

#[inline(always)]
pub fn pt_in(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

#[inline(always)]
pub fn metric_color(ratio: f32) -> u32 {
    if ratio >= 0.80 {
        ROSE
    } else if ratio >= 0.65 {
        AMBER
    } else {
        ACCENT_BRIGHT
    }
}

/// Reusable double-buffer bitmap; destroyed on hide-to-tray to minimize RAM!
pub struct BackBuffer {
    pub dc: HDC,
    pub bmp: HBITMAP,
    pub old_bmp: HBITMAP,
    pub w: i32,
    pub h: i32,
}

impl BackBuffer {
    pub fn new() -> Self {
        Self {
            dc: null_mut(),
            bmp: null_mut(),
            old_bmp: null_mut(),
            w: 0,
            h: 0,
        }
    }

    pub unsafe fn ensure(&mut self, screen_dc: HDC, w: i32, h: i32) -> HDC {
        let w = w.max(1);
        let h = h.max(1);
        if self.dc.is_null() || self.w != w || self.h != h {
            unsafe { self.destroy() };
            let dc = unsafe { CreateCompatibleDC(screen_dc) };
            let bmp = unsafe { CreateCompatibleBitmap(screen_dc, w, h) };
            let old = unsafe { SelectObject(dc, bmp as _) as HBITMAP };
            self.dc = dc;
            self.bmp = bmp;
            self.old_bmp = old;
            self.w = w;
            self.h = h;
        }
        self.dc
    }

    pub unsafe fn blit_to(&self, screen_dc: HDC) {
        if !self.dc.is_null() {
            unsafe {
                BitBlt(screen_dc, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY);
            }
        }
    }

    pub unsafe fn destroy(&mut self) {
        if !self.dc.is_null() {
            unsafe {
                if !self.old_bmp.is_null() {
                    SelectObject(self.dc, self.old_bmp as _);
                }
                if !self.bmp.is_null() {
                    DeleteObject(self.bmp as _);
                }
                DeleteDC(self.dc);
            }
            self.dc = null_mut();
            self.bmp = null_mut();
            self.old_bmp = null_mut();
            self.w = 0;
            self.h = 0;
        }
    }
}

/// Cached GDI handles — 0 handle allocations per frame.
pub struct ThemeGdi {
    pub dpi: u32,
    pub f_brand: HFONT,
    pub f_heading: HFONT,
    pub f_body: HFONT,
    pub f_body_bold: HFONT,
    pub f_small: HFONT,
    pub f_small_bold: HFONT,
    pub f_mono: HFONT,
    pub f_mono_lg: HFONT,

    pub br_canvas: HBRUSH,
    pub br_shell: HBRUSH,
    pub br_card: HBRUSH,
    pub br_subtle: HBRUSH,
    pub br_hover: HBRUSH,
    pub br_track: HBRUSH,
    pub br_stripe: HBRUSH,
    pub br_accent: HBRUSH,
    pub br_accent_bright: HBRUSH,
    pub br_accent_tint: HBRUSH,
    pub br_amber: HBRUSH,
    pub br_amber_tint: HBRUSH,
    pub br_rose: HBRUSH,
    pub br_rose_tint: HBRUSH,
    pub br_ice_bg: HBRUSH,
    pub br_switch_off: HBRUSH,
    pub br_knob_on: HBRUSH,
    pub br_knob_off: HBRUSH,
    pub br_muted: HBRUSH,

    pub pen_border: HPEN,
    pub pen_accent: HPEN,
    pub pen_amber: HPEN,
    pub pen_rose: HPEN,
    pub pen_ice: HPEN,
    pub pen_tick: HPEN,

    pub wide_scratch: Vec<u16>,
}

unsafe fn make_font(face: &str, px: i32, weight: i32) -> HFONT {
    let w = to_wide(face);
    unsafe {
        CreateFontW(
            -px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            w.as_ptr(),
        )
    }
}

impl ThemeGdi {
    pub unsafe fn new(dpi: u32) -> Self {
        unsafe {
            Self {
                dpi,
                f_brand: make_font("Segoe UI", s(18, dpi), FW_BOLD as i32),
                f_heading: make_font("Segoe UI", s(14, dpi), FW_SEMIBOLD as i32),
                f_body: make_font("Segoe UI", s(13, dpi), FW_NORMAL as i32),
                f_body_bold: make_font("Segoe UI", s(13, dpi), FW_SEMIBOLD as i32),
                f_small: make_font("Segoe UI", s(11, dpi), FW_NORMAL as i32),
                f_small_bold: make_font("Segoe UI", s(11, dpi), FW_SEMIBOLD as i32),
                f_mono: make_font("Consolas", s(12, dpi), FW_NORMAL as i32),
                f_mono_lg: make_font("Consolas", s(16, dpi), FW_BOLD as i32),

                br_canvas: CreateSolidBrush(BG_CANVAS),
                br_shell: CreateSolidBrush(BG_SHELL),
                br_card: CreateSolidBrush(BG_CARD),
                br_subtle: CreateSolidBrush(BG_SUBTLE),
                br_hover: CreateSolidBrush(BG_HOVER),
                br_track: CreateSolidBrush(BG_TRACK),
                br_stripe: CreateSolidBrush(BG_STRIPE),
                br_accent: CreateSolidBrush(ACCENT),
                br_accent_bright: CreateSolidBrush(ACCENT_BRIGHT),
                br_accent_tint: CreateSolidBrush(ACCENT_TINT),
                br_amber: CreateSolidBrush(AMBER),
                br_amber_tint: CreateSolidBrush(AMBER_TINT),
                br_rose: CreateSolidBrush(ROSE),
                br_rose_tint: CreateSolidBrush(ROSE_TINT),
                br_ice_bg: CreateSolidBrush(ICE_BG),
                br_switch_off: CreateSolidBrush(SWITCH_OFF),
                br_knob_on: CreateSolidBrush(KNOB_ON),
                br_knob_off: CreateSolidBrush(KNOB_OFF),
                br_muted: CreateSolidBrush(TEXT_MUTED),

                pen_border: CreatePen(PS_SOLID as i32, 1, BORDER_SUBTLE),
                pen_accent: CreatePen(PS_SOLID as i32, 1, ACCENT),
                pen_amber: CreatePen(PS_SOLID as i32, 1, AMBER),
                pen_rose: CreatePen(PS_SOLID as i32, 1, ROSE),
                pen_ice: CreatePen(PS_SOLID as i32, 1, ICE_TEXT),
                pen_tick: CreatePen(PS_SOLID as i32, s(2, dpi).max(1), TEXT_PRIMARY),

                wide_scratch: Vec::with_capacity(256),
            }
        }
    }

    pub unsafe fn rebuild_for_dpi(&mut self, dpi: u32) {
        if self.dpi == dpi {
            return;
        }
        unsafe {
            self.destroy();
            *self = Self::new(dpi);
        }
    }

    pub unsafe fn destroy(&mut self) {
        unsafe {
            for f in [
                self.f_brand,
                self.f_heading,
                self.f_body,
                self.f_body_bold,
                self.f_small,
                self.f_small_bold,
                self.f_mono,
                self.f_mono_lg,
            ] {
                if !f.is_null() {
                    DeleteObject(f as _);
                }
            }
            for b in [
                self.br_canvas,
                self.br_shell,
                self.br_card,
                self.br_subtle,
                self.br_hover,
                self.br_track,
                self.br_stripe,
                self.br_accent,
                self.br_accent_bright,
                self.br_accent_tint,
                self.br_amber,
                self.br_amber_tint,
                self.br_rose,
                self.br_rose_tint,
                self.br_ice_bg,
                self.br_switch_off,
                self.br_knob_on,
                self.br_knob_off,
                self.br_muted,
            ] {
                if !b.is_null() {
                    DeleteObject(b as _);
                }
            }
            for p in [
                self.pen_border,
                self.pen_accent,
                self.pen_amber,
                self.pen_rose,
                self.pen_ice,
                self.pen_tick,
            ] {
                if !p.is_null() {
                    DeleteObject(p as _);
                }
            }
        }
    }

    #[inline]
    pub unsafe fn brush_for_ratio(&self, ratio: f32) -> HBRUSH {
        if ratio >= 0.80 {
            self.br_rose
        } else if ratio >= 0.65 {
            self.br_amber
        } else {
            self.br_accent_bright
        }
    }

    pub unsafe fn fill_rect(&self, hdc: HDC, r: &RECT, br: HBRUSH) {
        unsafe { FillRect(hdc, r, br) };
    }

    pub unsafe fn round_box(&self, hdc: HDC, r: &RECT, radius: i32, br: HBRUSH, pen: Option<HPEN>) {
        unsafe {
            let old_br = SelectObject(hdc, br as _);
            let p = match pen {
                Some(p) => p as _,
                None => GetStockObject(NULL_PEN as i32),
            };
            let old_pen = SelectObject(hdc, p);
            RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
            SelectObject(hdc, old_pen);
            SelectObject(hdc, old_br);
        }
    }

    pub unsafe fn circle(&self, hdc: HDC, cx: i32, cy: i32, rad: i32, br: HBRUSH) {
        unsafe {
            let old_br = SelectObject(hdc, br as _);
            let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN as i32));
            Ellipse(hdc, cx - rad, cy - rad, cx + rad + 1, cy + rad + 1);
            SelectObject(hdc, old_pen);
            SelectObject(hdc, old_br);
        }
    }

    pub unsafe fn hline(&self, hdc: HDC, x1: i32, x2: i32, y: i32, pen: HPEN) {
        unsafe {
            let old = SelectObject(hdc, pen as _);
            MoveToEx(hdc, x1, y, null_mut());
            LineTo(hdc, x2, y);
            SelectObject(hdc, old);
        }
    }

    pub unsafe fn text(&mut self, hdc: HDC, text: &str, r: &RECT, font: HFONT, color: u32, align: u32) {
        to_wide_buf(text, &mut self.wide_scratch);
        let len = self.wide_scratch.len().saturating_sub(1) as i32;
        unsafe {
            let old = SelectObject(hdc, font as _);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, color);
            let mut rc = *r;
            DrawTextW(
                hdc,
                self.wide_scratch.as_ptr(),
                len,
                &mut rc,
                align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(hdc, old);
        }
    }

    /// Recessed dark rounded meter with optional Auto-Guard/ProBalance threshold tick marker.
    pub unsafe fn meter(&self, hdc: HDC, r: &RECT, ratio: f32, marker: Option<f32>) {
        let rad = (r.bottom - r.top).max(4);
        unsafe {
            self.round_box(hdc, r, rad, self.br_track, None);
            let clamped = ratio.clamp(0.0, 1.0);
            let w = (((r.right - r.left) as f32) * clamped) as i32;
            if w > 0 {
                let fill_r = rect(r.left, r.top, r.left + w.max(rad), r.bottom);
                self.round_box(hdc, &fill_r, rad, self.brush_for_ratio(clamped), None);
            }
            if let Some(m) = marker {
                let mx = r.left + (((r.right - r.left) as f32) * m.clamp(0.02, 0.98)) as i32;
                let old = SelectObject(hdc, self.pen_tick as _);
                MoveToEx(hdc, mx, r.top - s(2, self.dpi), null_mut());
                LineTo(hdc, mx, r.bottom + s(2, self.dpi));
                SelectObject(hdc, old);
            }
        }
    }

    /// iOS/Linear pill switch (32x18 scaled by DPI).
    pub unsafe fn switch_pill(&self, hdc: HDC, left: i32, cy: i32, on: bool) {
        let w = s(32, self.dpi);
        let h = s(18, self.dpi);
        let top = cy - h / 2;
        let sw_r = rect(left, top, left + w, top + h);
        unsafe {
            self.round_box(
                hdc,
                &sw_r,
                h,
                if on { self.br_accent } else { self.br_switch_off },
                None,
            );
            let rad = s(6, self.dpi).max(4);
            let kx = if on {
                sw_r.right - rad - s(3, self.dpi)
            } else {
                sw_r.left + rad + s(3, self.dpi)
            };
            self.circle(hdc, kx, cy, rad, if on { self.br_knob_on } else { self.br_knob_off });
        }
    }

    /// Interactive horizontal slider with emerald track & crisp knob.
    pub unsafe fn slider(&self, hdc: HDC, r: &RECT, ratio: f32) {
        let cy = (r.top + r.bottom) / 2;
        let th = s(6, self.dpi).max(4);
        let track = rect(r.left, cy - th / 2, r.right, cy + th / 2);
        let clamped = ratio.clamp(0.0, 1.0);
        let kx = r.left + (((r.right - r.left) as f32) * clamped) as i32;
        unsafe {
            self.round_box(hdc, &track, th, self.br_track, None);
            if kx > r.left + 2 {
                let active = rect(r.left, track.top, kx, track.bottom);
                self.round_box(hdc, &active, th, self.br_accent, None);
            }
            self.circle(hdc, kx, cy, s(7, self.dpi).max(5), self.br_knob_on);
        }
    }
}
