use crate::startup::to_wide;
use crate::theme::{create_paper_grain_brush, PaperTheme};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, Ellipse, FillRect, LineTo,
    MoveToEx, Rectangle, RoundRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_DONTCARE, FW_BOLD,
    FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, NULL_PEN, OUT_DEFAULT_PRECIS, PS_SOLID,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWCP_ROUND: u32 = 2;

pub fn scale_dpi(px: i32, dpi: u32) -> i32 {
    ((px as i64 * dpi as i64) + 48) as i32 / 96
}

/// Dynamically calls DwmSetWindowAttribute so dwmapi.dll is never statically loaded before main().
pub unsafe fn apply_win11_rounded_chrome(hwnd: HWND, border_color: u32) {
    type FnDwmSetAttr = unsafe extern "system" fn(HWND, u32, *const std::ffi::c_void, u32) -> i32;
    let dll = to_wide("dwmapi.dll");
    let hmod = LoadLibraryW(dll.as_ptr());
    if hmod.is_null() {
        return;
    }
    if let Some(p) = GetProcAddress(hmod, b"DwmSetWindowAttribute\0".as_ptr()) {
        let f: FnDwmSetAttr = std::mem::transmute(p);
        let pref: u32 = DWMWCP_ROUND;
        let _ = f(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let _ = f(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_color as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

#[allow(dead_code)]
pub struct UiFonts {
    pub dpi: u32,
    pub ui: HFONT,
    pub ui_semi: HFONT,
    pub ui_bold: HFONT,
    pub ui_small: HFONT,
    pub ui_small_bold: HFONT,
    pub title: HFONT,
    pub glyph_bold: HFONT,
    pub glyph_italic: HFONT,
    pub glyph_under: HFONT,
    pub glyph_strike: HFONT,
    pub serif_preview: HFONT,
}

impl UiFonts {
    pub unsafe fn new(dpi: u32) -> Self {
        Self {
            dpi,
            ui: make_font("Segoe UI", scale_dpi(14, dpi), FW_NORMAL as i32, false, false, false),
            ui_semi: make_font("Segoe UI", scale_dpi(14, dpi), FW_SEMIBOLD as i32, false, false, false),
            ui_bold: make_font("Segoe UI", scale_dpi(14, dpi), FW_BOLD as i32, false, false, false),
            ui_small: make_font("Segoe UI", scale_dpi(12, dpi), FW_NORMAL as i32, false, false, false),
            ui_small_bold: make_font("Segoe UI", scale_dpi(12, dpi), FW_SEMIBOLD as i32, false, false, false),
            title: make_font("Segoe UI", scale_dpi(16, dpi), FW_SEMIBOLD as i32, false, false, false),
            glyph_bold: make_font("Segoe UI", scale_dpi(15, dpi), FW_BOLD as i32, false, false, false),
            glyph_italic: make_font("Georgia", scale_dpi(16, dpi), FW_NORMAL as i32, true, false, false),
            glyph_under: make_font("Segoe UI", scale_dpi(15, dpi), FW_NORMAL as i32, false, true, false),
            glyph_strike: make_font("Segoe UI", scale_dpi(15, dpi), FW_NORMAL as i32, false, false, true),
            serif_preview: make_font("Georgia", scale_dpi(14, dpi), FW_NORMAL as i32, false, false, false),
        }
    }

    pub unsafe fn destroy(&mut self) {
        for f in [
            self.ui,
            self.ui_semi,
            self.ui_bold,
            self.ui_small,
            self.ui_small_bold,
            self.title,
            self.glyph_bold,
            self.glyph_italic,
            self.glyph_under,
            self.glyph_strike,
            self.serif_preview,
        ] {
            if !f.is_null() {
                DeleteObject(f as _);
            }
        }
    }
}

pub unsafe fn make_font(
    face: &str,
    height_px: i32,
    weight: i32,
    italic: bool,
    underline: bool,
    strike: bool,
) -> HFONT {
    let wide = to_wide(face);
    CreateFontW(
        -height_px,
        0,
        0,
        0,
        weight,
        if italic { 1 } else { 0 },
        if underline { 1 } else { 0 },
        if strike { 1 } else { 0 },
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_DONTCARE) as u32,
        wide.as_ptr(),
    )
}

pub struct ThemeBrushes {
    pub theme_id: &'static str,
    pub bg_grain: HBRUSH,
    pub header_grain: HBRUSH,
    pub elevated: HBRUSH,
}

impl ThemeBrushes {
    pub unsafe fn new(theme: &'static PaperTheme) -> Self {
        Self {
            theme_id: theme.id,
            bg_grain: create_paper_grain_brush(theme.bg, 4),
            header_grain: create_paper_grain_brush(theme.header, 4),
            elevated: CreateSolidBrush(theme.elevated),
        }
    }

    pub unsafe fn rebuild_if_needed(&mut self, theme: &'static PaperTheme) {
        if self.theme_id != theme.id {
            self.destroy();
            *self = Self::new(theme);
        }
    }

    pub unsafe fn destroy(&mut self) {
        if !self.bg_grain.is_null() {
            DeleteObject(self.bg_grain as _);
            self.bg_grain = std::ptr::null_mut();
        }
        if !self.header_grain.is_null() {
            DeleteObject(self.header_grain as _);
            self.header_grain = std::ptr::null_mut();
        }
        if !self.elevated.is_null() {
            DeleteObject(self.elevated as _);
            self.elevated = std::ptr::null_mut();
        }
    }
}

pub fn pt_in_rect(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub unsafe fn fill_solid_rect(hdc: HDC, r: &RECT, color: u32) {
    let br = CreateSolidBrush(color);
    FillRect(hdc, r, br);
    DeleteObject(br as _);
}

pub unsafe fn draw_round_box(
    hdc: HDC,
    r: &RECT,
    radius: i32,
    fill_color: u32,
    border_color: Option<u32>,
) {
    let br = CreateSolidBrush(fill_color);
    let old_br = SelectObject(hdc, br as _);
    let pen = match border_color {
        Some(c) => CreatePen(PS_SOLID as i32, 1, c),
        None => windows_sys::Win32::Graphics::Gdi::GetStockObject(NULL_PEN as i32) as _,
    };
    let old_pen = SelectObject(hdc, pen as _);
    RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_br);
    DeleteObject(br as _);
    if border_color.is_some() {
        DeleteObject(pen as _);
    }
}

pub unsafe fn draw_circle(hdc: HDC, cx: i32, cy: i32, r: i32, fill: u32, border: Option<u32>) {
    let br = CreateSolidBrush(fill);
    let old_br = SelectObject(hdc, br as _);
    let pen = match border {
        Some(c) => CreatePen(PS_SOLID as i32, 1, c),
        None => windows_sys::Win32::Graphics::Gdi::GetStockObject(NULL_PEN as i32) as _,
    };
    let old_pen = SelectObject(hdc, pen as _);
    Ellipse(hdc, cx - r, cy - r, cx + r, cy + r);
    SelectObject(hdc, old_pen);
    SelectObject(hdc, old_br);
    DeleteObject(br as _);
    if border.is_some() {
        DeleteObject(pen as _);
    }
}

pub unsafe fn draw_line(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, color: u32, width: i32) {
    let pen = CreatePen(PS_SOLID as i32, width.max(1), color);
    let old = SelectObject(hdc, pen as _);
    MoveToEx(hdc, x1, y1, std::ptr::null_mut());
    LineTo(hdc, x2, y2);
    SelectObject(hdc, old);
    DeleteObject(pen as _);
}

pub unsafe fn draw_text_single(
    hdc: HDC,
    text: &str,
    r: &RECT,
    font: HFONT,
    color: u32,
    align: u32,
) {
    let wide = to_wide(text);
    let old = SelectObject(hdc, font as _);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, color);
    let mut rc = *r;
    DrawTextW(
        hdc,
        wide.as_ptr(),
        (wide.len().saturating_sub(1)) as i32,
        &mut rc,
        align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(hdc, old);
}

pub unsafe fn draw_text_wrap(hdc: HDC, text: &str, r: &RECT, font: HFONT, color: u32) {
    let wide = to_wide(text);
    let old = SelectObject(hdc, font as _);
    SetBkMode(hdc, TRANSPARENT as i32);
    SetTextColor(hdc, color);
    let mut rc = *r;
    DrawTextW(
        hdc,
        wide.as_ptr(),
        (wide.len().saturating_sub(1)) as i32,
        &mut rc,
        DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(hdc, old);
}

// =========================================================================
// Crisp Vector Icons (DPI-aware, 0 blurry bitmaps)
// =========================================================================

pub unsafe fn draw_icon_plus(hdc: HDC, r: &RECT, color: u32, dpi: u32) {
    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    let s = scale_dpi(5, dpi);
    let w = scale_dpi(2, dpi).max(1);
    draw_line(hdc, cx - s, cy, cx + s + 1, cy, color, w);
    draw_line(hdc, cx, cy - s, cx, cy + s + 1, color, w);
}

pub unsafe fn draw_icon_close(hdc: HDC, r: &RECT, color: u32, dpi: u32) {
    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    let s = scale_dpi(4, dpi);
    let w = scale_dpi(2, dpi).max(1);
    draw_line(hdc, cx - s, cy - s, cx + s + 1, cy + s + 1, color, w);
    draw_line(hdc, cx + s, cy - s, cx - s - 1, cy + s + 1, color, w);
}

pub unsafe fn draw_icon_more(hdc: HDC, r: &RECT, color: u32, dpi: u32) {
    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    let d = scale_dpi(5, dpi);
    let rad = scale_dpi(2, dpi).max(1);
    draw_circle(hdc, cx - d, cy, rad, color, None);
    draw_circle(hdc, cx, cy, rad, color, None);
    draw_circle(hdc, cx + d, cy, rad, color, None);
}

pub unsafe fn draw_icon_list_mini(hdc: HDC, x: i32, cy: i32, color: u32, dpi: u32) {
    let w = scale_dpi(12, dpi);
    let h = scale_dpi(10, dpi);
    let top = cy - h / 2;
    let pen = CreatePen(PS_SOLID as i32, 1, color);
    let old_pen = SelectObject(hdc, pen as _);
    let old_br = SelectObject(
        hdc,
        windows_sys::Win32::Graphics::Gdi::GetStockObject(
            windows_sys::Win32::Graphics::Gdi::NULL_BRUSH as i32,
        ),
    );
    RoundRect(hdc, x, top, x + w, top + h, scale_dpi(3, dpi), scale_dpi(3, dpi));
    SelectObject(hdc, old_br);
    SelectObject(hdc, old_pen);
    DeleteObject(pen as _);

    let pad = scale_dpi(3, dpi);
    draw_line(hdc, x + pad, top + scale_dpi(3, dpi), x + w - pad, top + scale_dpi(3, dpi), color, 1);
    draw_line(hdc, x + pad, top + scale_dpi(6, dpi), x + w - pad - scale_dpi(2, dpi), top + scale_dpi(6, dpi), color, 1);
}

pub unsafe fn draw_icon_pin(hdc: HDC, r: &RECT, color: u32, dpi: u32) {
    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    let w = scale_dpi(2, dpi).max(1);
    // Clean geometric pushpin silhouette
    let top_y = cy - scale_dpi(5, dpi);
    let mid_y = cy + scale_dpi(1, dpi);
    let bot_y = cy + scale_dpi(6, dpi);
    let hw = scale_dpi(4, dpi);
    draw_line(hdc, cx - scale_dpi(3, dpi), top_y, cx + scale_dpi(3, dpi), top_y, color, w);
    draw_line(hdc, cx - scale_dpi(2, dpi), top_y, cx - scale_dpi(2, dpi), mid_y, color, 1);
    draw_line(hdc, cx + scale_dpi(2, dpi), top_y, cx + scale_dpi(2, dpi), mid_y, color, 1);
    draw_line(hdc, cx - hw, mid_y, cx + hw + 1, mid_y, color, w);
    draw_line(hdc, cx, mid_y, cx, bot_y, color, w);
}

pub unsafe fn draw_icon_bullets(hdc: HDC, r: &RECT, color: u32, dpi: u32) {
    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    let dx = scale_dpi(5, dpi);
    let dy = scale_dpi(4, dpi);
    let dot_r = scale_dpi(1, dpi).max(1);
    for off in [-dy, 0, dy] {
        draw_circle(hdc, cx - dx, cy + off, dot_r, color, None);
        draw_line(hdc, cx - scale_dpi(2, dpi), cy + off, cx + dx + scale_dpi(1, dpi), cy + off, color, 1);
    }
}

pub unsafe fn draw_icon_trash(hdc: HDC, r: &RECT, color: u32, dpi: u32) {
    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    let hw = scale_dpi(4, dpi);
    let top = cy - scale_dpi(3, dpi);
    let bot = cy + scale_dpi(5, dpi);
    draw_line(hdc, cx - hw - 1, top, cx + hw + 2, top, color, 1);
    draw_line(hdc, cx - scale_dpi(2, dpi), top - scale_dpi(2, dpi), cx + scale_dpi(2, dpi), top - scale_dpi(2, dpi), color, 1);
    let pen = CreatePen(PS_SOLID as i32, 1, color);
    let old_pen = SelectObject(hdc, pen as _);
    let old_br = SelectObject(
        hdc,
        windows_sys::Win32::Graphics::Gdi::GetStockObject(
            windows_sys::Win32::Graphics::Gdi::NULL_BRUSH as i32,
        ),
    );
    Rectangle(hdc, cx - hw, top, cx + hw + 1, bot);
    SelectObject(hdc, old_br);
    SelectObject(hdc, old_pen);
    DeleteObject(pen as _);
}

pub unsafe fn draw_icon_eraser(hdc: HDC, r: &RECT, color: u32, dpi: u32) {
    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    let s = scale_dpi(5, dpi);
    // Clean tilted eraser silhouette + baseline stroke
    draw_line(hdc, cx - s, cy + scale_dpi(1, dpi), cx, cy - s, color, 1);
    draw_line(hdc, cx, cy - s, cx + s, cy - scale_dpi(1, dpi), color, 1);
    draw_line(hdc, cx + s, cy - scale_dpi(1, dpi), cx, cy + s - scale_dpi(1, dpi), color, 1);
    draw_line(hdc, cx - s, cy + scale_dpi(1, dpi), cx - scale_dpi(2, dpi), cy + s - scale_dpi(1, dpi), color, 1);
    draw_line(hdc, cx - scale_dpi(3, dpi), cy - scale_dpi(2, dpi), cx + scale_dpi(2, dpi), cy + scale_dpi(2, dpi), color, 1);
    draw_line(hdc, cx - s, cy + s, cx + s + scale_dpi(1, dpi), cy + s, color, 1);
}

pub unsafe fn draw_icon_check(hdc: HDC, cx: i32, cy: i32, color: u32, dpi: u32) {
    let w = scale_dpi(2, dpi).max(1);
    draw_line(hdc, cx - scale_dpi(4, dpi), cy, cx - scale_dpi(1, dpi), cy + scale_dpi(3, dpi), color, w);
    draw_line(hdc, cx - scale_dpi(1, dpi), cy + scale_dpi(3, dpi), cx + scale_dpi(4, dpi), cy - scale_dpi(3, dpi), color, w);
}

pub fn align_center() -> u32 { DT_CENTER }
pub fn align_left() -> u32 { DT_LEFT }
pub fn align_right() -> u32 { DT_RIGHT }
