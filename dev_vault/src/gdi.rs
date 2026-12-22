//! Cached Win32 GDI Theme (Obsidian + Indigo Brand) & Double-Buffered BackBuffer.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateFontW, CreatePen, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DT_END_ELLIPSIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FF_DONTCARE,
    FW_BOLD, FW_NORMAL, FW_SEMIBOLD, FillRect, GetStockObject, HBITMAP, HBRUSH, HDC, HFONT, HPEN,
    LineTo, MoveToEx, NULL_PEN, OUT_DEFAULT_PRECIS, PS_SOLID, RoundRect, SRCCOPY, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};

use crate::win_clip::{to_wide, to_wide_buf};

#[inline(always)]
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

pub const BG_CANVAS: u32 = rgb(11, 15, 23);
pub const BG_SHELL: u32 = rgb(15, 20, 31);
pub const BG_CARD: u32 = rgb(21, 28, 42);
pub const BG_SUBTLE: u32 = rgb(28, 37, 56);
pub const BG_HOVER: u32 = rgb(36, 48, 72);
pub const BG_SELECTED: u32 = rgb(30, 42, 78);
pub const BORDER: u32 = rgb(34, 46, 68);

pub const TEXT_PRIMARY: u32 = rgb(241, 245, 249);
pub const TEXT_SECONDARY: u32 = rgb(156, 173, 198);
pub const TEXT_MUTED: u32 = rgb(108, 125, 151);

pub const ACCENT: u32 = rgb(99, 102, 241); // Indigo-500
pub const ACCENT_SOFT: u32 = rgb(165, 180, 252);
pub const ACCENT_TINT: u32 = rgb(30, 36, 78);
pub const EMERALD_SOFT: u32 = rgb(52, 211, 153);
pub const AMBER_SOFT: u32 = rgb(252, 211, 77);
pub const ROSE_SOFT: u32 = rgb(253, 164, 175);
pub const ROSE_TINT: u32 = rgb(63, 23, 33);
pub const ROSE: u32 = rgb(244, 63, 94);

#[inline(always)]
pub fn s(px: i32, dpi: u32) -> i32 {
    ((px as i64 * dpi as i64) + 48) as i32 / 96
}

#[inline(always)]
pub fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

#[inline(always)]
pub fn pt_in(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub struct BackBuffer {
    dc: HDC,
    bmp: HBITMAP,
    old_bmp: HBITMAP,
    w: i32,
    h: i32,
}

impl BackBuffer {
    pub fn new() -> Self {
        Self { dc: null_mut(), bmp: null_mut(), old_bmp: null_mut(), w: 0, h: 0 }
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
            unsafe { BitBlt(screen_dc, 0, 0, self.w, self.h, self.dc, 0, 0, SRCCOPY) };
        }
    }
    pub unsafe fn destroy(&mut self) {
        if !self.dc.is_null() {
            unsafe {
                if !self.old_bmp.is_null() { SelectObject(self.dc, self.old_bmp as _); }
                if !self.bmp.is_null() { DeleteObject(self.bmp as _); }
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

pub struct ThemeGdi {
    pub dpi: u32,
    pub f_brand: HFONT,
    pub f_heading: HFONT,
    pub f_body: HFONT,
    pub f_body_bold: HFONT,
    pub f_small: HFONT,
    pub f_small_bold: HFONT,
    pub f_mono: HFONT,

    pub br_canvas: HBRUSH,
    pub br_shell: HBRUSH,
    pub br_card: HBRUSH,
    pub br_subtle: HBRUSH,
    pub br_hover: HBRUSH,
    pub br_selected: HBRUSH,
    pub br_accent: HBRUSH,
    pub br_accent_tint: HBRUSH,
    pub br_rose_tint: HBRUSH,

    pub pen_border: HPEN,
    pub pen_accent: HPEN,
    pub pen_rose: HPEN,

    wide_buf: Vec<u16>,
}

unsafe fn make_font(face: &str, px: i32, weight: i32) -> HFONT {
    let w = to_wide(face);
    unsafe {
        CreateFontW(
            -px, 0, 0, 0, weight, 0, 0, 0,
            DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32, (DEFAULT_PITCH | FF_DONTCARE) as u32, w.as_ptr(),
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

                br_canvas: CreateSolidBrush(BG_CANVAS),
                br_shell: CreateSolidBrush(BG_SHELL),
                br_card: CreateSolidBrush(BG_CARD),
                br_subtle: CreateSolidBrush(BG_SUBTLE),
                br_hover: CreateSolidBrush(BG_HOVER),
                br_selected: CreateSolidBrush(BG_SELECTED),
                br_accent: CreateSolidBrush(ACCENT),
                br_accent_tint: CreateSolidBrush(ACCENT_TINT),
                br_rose_tint: CreateSolidBrush(ROSE_TINT),

                pen_border: CreatePen(PS_SOLID as i32, 1, BORDER),
                pen_accent: CreatePen(PS_SOLID as i32, 1, ACCENT),
                pen_rose: CreatePen(PS_SOLID as i32, 1, ROSE),
                wide_buf: Vec::with_capacity(256),
            }
        }
    }
    pub unsafe fn rebuild_for_dpi(&mut self, dpi: u32) {
        if self.dpi == dpi { return; }
        unsafe {
            self.destroy();
            *self = Self::new(dpi);
        }
    }
    pub unsafe fn destroy(&mut self) {
        unsafe {
            for f in [self.f_brand, self.f_heading, self.f_body, self.f_body_bold, self.f_small, self.f_small_bold, self.f_mono] {
                if !f.is_null() { DeleteObject(f as _); }
            }
            for b in [self.br_canvas, self.br_shell, self.br_card, self.br_subtle, self.br_hover, self.br_selected, self.br_accent, self.br_accent_tint, self.br_rose_tint] {
                if !b.is_null() { DeleteObject(b as _); }
            }
            for p in [self.pen_border, self.pen_accent, self.pen_rose] {
                if !p.is_null() { DeleteObject(p as _); }
            }
        }
    }
    pub unsafe fn fill_rect(&self, hdc: HDC, r: &RECT, br: HBRUSH) {
        unsafe { FillRect(hdc, r, br) };
    }
    pub unsafe fn round_box(&self, hdc: HDC, r: &RECT, rad: i32, br: HBRUSH, pen: Option<HPEN>) {
        unsafe {
            let ob = SelectObject(hdc, br as _);
            let p = pen.map(|x| x as _).unwrap_or_else(|| GetStockObject(NULL_PEN as i32));
            let op = SelectObject(hdc, p);
            RoundRect(hdc, r.left, r.top, r.right, r.bottom, rad, rad);
            SelectObject(hdc, op);
            SelectObject(hdc, ob);
        }
    }
    pub unsafe fn hline(&self, hdc: HDC, x1: i32, x2: i32, y: i32, pen: HPEN) {
        unsafe {
            let op = SelectObject(hdc, pen as _);
            MoveToEx(hdc, x1, y, null_mut());
            LineTo(hdc, x2, y);
            SelectObject(hdc, op);
        }
    }
    pub unsafe fn text(&mut self, hdc: HDC, text: &str, r: &RECT, font: HFONT, color: u32, align: u32) {
        to_wide_buf(text, &mut self.wide_buf);
        let len = self.wide_buf.len().saturating_sub(1) as i32;
        unsafe {
            let of = SelectObject(hdc, font as _);
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, color);
            let mut rc = *r;
            DrawTextW(hdc, self.wide_buf.as_ptr(), len, &mut rc, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(hdc, of);
        }
    }
}
