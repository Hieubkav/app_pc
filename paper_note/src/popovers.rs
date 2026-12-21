use crate::startup::{is_autostart_enabled, to_wide};
use crate::theme::{PaperTheme, FONT_SIZES, HIGHLIGHT_COLORS, INK_COLORS, THEMES};
use crate::ui_draw::{
    align_center, align_left, align_right, apply_win11_rounded_chrome, draw_circle,
    draw_icon_check, draw_line, draw_round_box, draw_text_single, fill_solid_rect, make_font,
    pt_in_rect, scale_dpi, UiFonts,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, SelectObject, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, LoadCursorW,
    PostMessageW, RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    CS_DROPSHADOW, GWLP_USERDATA, IDC_HAND, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SETCURSOR,
    WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_POPOVER_RESULT: u32 = WM_APP + 50;

// Encoded action codes in wParam; extra value in lParam
pub const POP_ACT_INK: usize = 1;
pub const POP_ACT_HIGHLIGHT: usize = 2;
pub const POP_ACT_FONT_SIZE: usize = 3;
pub const POP_ACT_THEME: usize = 4;
pub const POP_ACT_FONT_MODE: usize = 5; // lParam: 0=sans, 1=serif
pub const POP_ACT_OPEN_LIST: usize = 6;
pub const POP_ACT_DUPLICATE: usize = 7;
pub const POP_ACT_OPEN_FOLDER: usize = 8;
pub const POP_ACT_TOGGLE_AUTOSTART: usize = 9;
pub const POP_ACT_DELETE: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PopoverKind {
    Color,
    Size,
    Options,
}

#[derive(Clone)]
struct HitZone {
    rect: RECT,
    action: usize,
    payload: isize,
}

struct PopoverState {
    kind: PopoverKind,
    owner: HWND,
    theme: &'static PaperTheme,
    font_mode: String,
    active_size_px: i32,
    autostart_on: bool,
    dpi: u32,
    fonts: UiFonts,
    zones: Vec<HitZone>,
    hovered: Option<usize>,
    tracking_mouse: bool,
}

const POPOVER_CLASS: &str = "PaperNotePopoverClass";

pub unsafe fn register_popover_class(hinstance: windows_sys::Win32::Foundation::HINSTANCE) {
    let cls = to_wide(POPOVER_CLASS);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_DROPSHADOW,
        lpfnWndProc: Some(popover_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: LoadCursorW(std::ptr::null_mut(), windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: cls.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&wc);
}

pub unsafe fn show_popover(
    hinstance: windows_sys::Win32::Foundation::HINSTANCE,
    owner: HWND,
    kind: PopoverKind,
    anchor_screen: POINT,
    above: bool,
    theme: &'static PaperTheme,
    font_mode: &str,
    active_size_px: i32,
    dpi: u32,
) -> HWND {
    let (w, h) = match kind {
        PopoverKind::Color => (scale_dpi(244, dpi), scale_dpi(198, dpi)),
        PopoverKind::Size => (scale_dpi(188, dpi), scale_dpi(214, dpi)),
        PopoverKind::Options => (scale_dpi(236, dpi), scale_dpi(318, dpi)),
    };

    // Clamp cleanly inside current monitor work area
    let mut x = anchor_screen.x;
    let mut y = if above { anchor_screen.y - h - scale_dpi(6, dpi) } else { anchor_screen.y + scale_dpi(4, dpi) };
    let hmon = MonitorFromPoint(anchor_screen, MONITOR_DEFAULTTONEAREST);
    if !hmon.is_null() {
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            let wa = mi.rcWork;
            if x + w > wa.right - 8 {
                x = wa.right - w - 8;
            }
            if x < wa.left + 8 {
                x = wa.left + 8;
            }
            if y + h > wa.bottom - 8 {
                y = wa.bottom - h - 8;
            }
            if y < wa.top + 8 {
                y = wa.top + 8;
            }
        }
    }

    let cls = to_wide(POPOVER_CLASS);
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        cls.as_ptr(),
        std::ptr::null(),
        WS_POPUP,
        x,
        y,
        w,
        h,
        owner,
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null(),
    );

    let mut st = Box::new(PopoverState {
        kind,
        owner,
        theme,
        font_mode: font_mode.to_string(),
        active_size_px,
        autostart_on: is_autostart_enabled(),
        dpi,
        fonts: UiFonts::new(dpi),
        zones: Vec::new(),
        hovered: None,
        tracking_mouse: false,
    });
    st.build_layout(w, h);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);

    apply_win11_rounded_chrome(hwnd, theme.border);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    hwnd
}

impl PopoverState {
    fn build_layout(&mut self, w: i32, _h: i32) {
        self.zones.clear();
        let d = self.dpi;
        let pad = scale_dpi(10, d);

        match self.kind {
            PopoverKind::Color => {
                // 6 ink chips (2 columns x 3 rows)
                let col_w = (w - pad * 2 - scale_dpi(6, d)) / 2;
                let row_h = scale_dpi(30, d);
                let top_y = scale_dpi(30, d);
                for (i, ink) in INK_COLORS.iter().enumerate() {
                    let col = (i % 2) as i32;
                    let row = (i / 2) as i32;
                    let x = pad + col * (col_w + scale_dpi(6, d));
                    let y = top_y + row * (row_h + scale_dpi(4, d));
                    self.zones.push(HitZone {
                        rect: RECT { left: x, top: y, right: x + col_w, bottom: y + row_h },
                        action: POP_ACT_INK,
                        payload: ink.color as isize,
                    });
                }
                // 5 highlight buttons in 1 row
                let hl_y = top_y + 3 * (row_h + scale_dpi(4, d)) + scale_dpi(28, d);
                let bw = scale_dpi(36, d);
                let bh = scale_dpi(26, d);
                let gap = scale_dpi(9, d);
                for (i, _hl) in HIGHLIGHT_COLORS.iter().enumerate() {
                    let x = pad + (i as i32) * (bw + gap);
                    self.zones.push(HitZone {
                        rect: RECT { left: x, top: hl_y, right: x + bw, bottom: hl_y + bh },
                        action: POP_ACT_HIGHLIGHT,
                        payload: i as isize,
                    });
                }
            }
            PopoverKind::Size => {
                let top_y = scale_dpi(28, d);
                let row_h = scale_dpi(34, d);
                for (i, preset) in FONT_SIZES.iter().enumerate() {
                    let y = top_y + (i as i32) * (row_h + scale_dpi(2, d));
                    self.zones.push(HitZone {
                        rect: RECT { left: pad, top: y, right: w - pad, bottom: y + row_h },
                        action: POP_ACT_FONT_SIZE,
                        payload: preset.twips as isize,
                    });
                }
            }
            PopoverKind::Options => {
                // 5 paper color swatches
                let sw_y = scale_dpi(28, d);
                let sw_w = scale_dpi(38, d);
                let sw_h = scale_dpi(28, d);
                let gap = scale_dpi(6, d);
                for (i, _t) in THEMES.iter().enumerate() {
                    let x = pad + (i as i32) * (sw_w + gap);
                    self.zones.push(HitZone {
                        rect: RECT { left: x, top: sw_y, right: x + sw_w, bottom: sw_y + sw_h },
                        action: POP_ACT_THEME,
                        payload: i as isize,
                    });
                }
                // 2 font mode segmented buttons
                let fm_y = sw_y + sw_h + scale_dpi(32, d);
                let half_w = (w - pad * 2 - scale_dpi(6, d)) / 2;
                let fm_h = scale_dpi(28, d);
                self.zones.push(HitZone {
                    rect: RECT { left: pad, top: fm_y, right: pad + half_w, bottom: fm_y + fm_h },
                    action: POP_ACT_FONT_MODE,
                    payload: 0,
                });
                self.zones.push(HitZone {
                    rect: RECT {
                        left: pad + half_w + scale_dpi(6, d),
                        top: fm_y,
                        right: w - pad,
                        bottom: fm_y + fm_h,
                    },
                    action: POP_ACT_FONT_MODE,
                    payload: 1,
                });
                // Menu items
                let mut my = fm_y + fm_h + scale_dpi(16, d);
                let item_h = scale_dpi(32, d);
                let items = [
                    POP_ACT_OPEN_LIST,
                    POP_ACT_DUPLICATE,
                    POP_ACT_OPEN_FOLDER,
                    POP_ACT_TOGGLE_AUTOSTART,
                ];
                for act in items {
                    self.zones.push(HitZone {
                        rect: RECT { left: pad, top: my, right: w - pad, bottom: my + item_h },
                        action: act,
                        payload: 0,
                    });
                    my += item_h + scale_dpi(2, d);
                }
                my += scale_dpi(10, d);
                self.zones.push(HitZone {
                    rect: RECT { left: pad, top: my, right: w - pad, bottom: my + item_h },
                    action: POP_ACT_DELETE,
                    payload: 0,
                });
            }
        }
    }

    unsafe fn paint(&self, hdc: windows_sys::Win32::Graphics::Gdi::HDC, w: i32, h: i32) {
        let t = self.theme;
        let d = self.dpi;
        let pad = scale_dpi(10, d);

        let full = RECT { left: 0, top: 0, right: w, bottom: h };
        fill_solid_rect(hdc, &full, t.elevated);

        // Subtle outer hairline border
        draw_line(hdc, 0, 0, w, 0, t.border, 1);
        draw_line(hdc, 0, h - 1, w, h - 1, t.border, 1);
        draw_line(hdc, 0, 0, 0, h, t.border, 1);
        draw_line(hdc, w - 1, 0, w - 1, h, t.border, 1);

        match self.kind {
            PopoverKind::Color => {
                draw_text_single(
                    hdc,
                    "MÀU CHỮ (MỰC ĐỌC SÁCH)",
                    &RECT { left: pad, top: scale_dpi(8, d), right: w - pad, bottom: scale_dpi(26, d) },
                    self.fonts.ui_small_bold,
                    t.ink_subtle,
                    align_left(),
                );
                for (idx, z) in self.zones.iter().enumerate() {
                    let is_hov = self.hovered == Some(idx);
                    if z.action == POP_ACT_INK {
                        let ink = &INK_COLORS[idx];
                        if is_hov {
                            draw_round_box(hdc, &z.rect, scale_dpi(6, d), t.hover, None);
                        }
                        let cx = z.rect.left + scale_dpi(14, d);
                        let cy = (z.rect.top + z.rect.bottom) / 2;
                        draw_circle(hdc, cx, cy, scale_dpi(7, d), ink.color, Some(t.border));
                        let tr = RECT {
                            left: z.rect.left + scale_dpi(28, d),
                            top: z.rect.top,
                            right: z.rect.right - scale_dpi(4, d),
                            bottom: z.rect.bottom,
                        };
                        draw_text_single(hdc, ink.name, &tr, self.fonts.ui, t.ink, align_left());
                    } else if z.action == POP_ACT_HIGHLIGHT {
                        let hl_idx = z.payload as usize;
                        if hl_idx == 0 {
                            // Draw section label & divider right above highlight row
                            let div_y = z.rect.top - scale_dpi(24, d);
                            draw_line(hdc, pad, div_y, w - pad, div_y, t.divider, 1);
                            draw_text_single(
                                hdc,
                                "TÔ NỀN (BÚT NHỚ)",
                                &RECT {
                                    left: pad,
                                    top: div_y + scale_dpi(5, d),
                                    right: w - pad,
                                    bottom: z.rect.top - scale_dpi(2, d),
                                },
                                self.fonts.ui_small_bold,
                                t.ink_subtle,
                                align_left(),
                            );
                        }
                        let hl = &HIGHLIGHT_COLORS[hl_idx];
                        let fill = hl.color.unwrap_or(if is_hov { t.hover } else { t.elevated });
                        let border = if is_hov { t.ink } else { t.border };
                        draw_round_box(hdc, &z.rect, scale_dpi(6, d), fill, Some(border));
                        if hl.color.is_none() {
                            draw_text_single(hdc, "×", &z.rect, self.fonts.ui_bold, t.ink_muted, align_center());
                        }
                    }
                }
            }
            PopoverKind::Size => {
                draw_text_single(
                    hdc,
                    "CỠ CHỮ VÙNG CHỌN",
                    &RECT { left: pad, top: scale_dpi(8, d), right: w - pad, bottom: scale_dpi(24, d) },
                    self.fonts.ui_small_bold,
                    t.ink_subtle,
                    align_left(),
                );
                for (idx, z) in self.zones.iter().enumerate() {
                    let preset = &FONT_SIZES[idx];
                    let is_hov = self.hovered == Some(idx);
                    let is_cur = preset.px == self.active_size_px;
                    if is_cur {
                        draw_round_box(hdc, &z.rect, scale_dpi(6, d), t.pill_bg, None);
                    } else if is_hov {
                        draw_round_box(hdc, &z.rect, scale_dpi(6, d), t.hover, None);
                    }
                    let preview_px = scale_dpi((preset.px.min(20)).max(13), d);
                    let weight = if preset.px >= 22 { 600 } else { 400 };
                    let f = make_font("Segoe UI", preview_px, weight, false, false, false);
                    let lr = RECT {
                        left: z.rect.left + scale_dpi(8, d),
                        top: z.rect.top,
                        right: z.rect.right - scale_dpi(42, d),
                        bottom: z.rect.bottom,
                    };
                    draw_text_single(hdc, preset.label, &lr, f, t.ink, align_left());
                    DeleteObject(f as _);

                    let rr = RECT {
                        left: z.rect.right - scale_dpi(42, d),
                        top: z.rect.top,
                        right: z.rect.right - scale_dpi(8, d),
                        bottom: z.rect.bottom,
                    };
                    draw_text_single(
                        hdc,
                        &format!("{}px", preset.px),
                        &rr,
                        self.fonts.ui_small,
                        t.ink_subtle,
                        align_right(),
                    );
                }
            }
            PopoverKind::Options => {
                draw_text_single(
                    hdc,
                    "MÀU GIẤY ĐỌC SÁCH",
                    &RECT { left: pad, top: scale_dpi(8, d), right: w - pad, bottom: scale_dpi(24, d) },
                    self.fonts.ui_small_bold,
                    t.ink_subtle,
                    align_left(),
                );

                for (idx, z) in self.zones.iter().enumerate() {
                    let is_hov = self.hovered == Some(idx);
                    match z.action {
                        POP_ACT_THEME => {
                            let th = &THEMES[z.payload as usize];
                            let selected = th.id == self.theme.id;
                            let border = if selected || is_hov { t.ink } else { t.border };
                            draw_round_box(hdc, &z.rect, scale_dpi(6, d), th.bg, Some(border));
                            if selected {
                                draw_icon_check(
                                    hdc,
                                    (z.rect.left + z.rect.right) / 2,
                                    (z.rect.top + z.rect.bottom) / 2,
                                    th.ink,
                                    d,
                                );
                            }
                        }
                        POP_ACT_FONT_MODE => {
                            if z.payload == 0 {
                                let div_y = z.rect.top - scale_dpi(24, d);
                                draw_line(hdc, pad, div_y, w - pad, div_y, t.divider, 1);
                                draw_text_single(
                                    hdc,
                                    "KIỂU CHỮ ĐỌC",
                                    &RECT {
                                        left: pad,
                                        top: div_y + scale_dpi(5, d),
                                        right: w - pad,
                                        bottom: z.rect.top - scale_dpi(2, d),
                                    },
                                    self.fonts.ui_small_bold,
                                    t.ink_subtle,
                                    align_left(),
                                );
                            }
                            let is_serif = z.payload == 1;
                            let selected = (is_serif && self.font_mode == "serif")
                                || (!is_serif && self.font_mode != "serif");
                            let fill = if selected {
                                t.accent
                            } else if is_hov {
                                t.hover
                            } else {
                                t.pill_bg
                            };
                            let tc = if selected { t.accent_text } else { t.ink };
                            let f = if is_serif { self.fonts.serif_preview } else { self.fonts.ui_semi };
                            draw_round_box(hdc, &z.rect, scale_dpi(6, d), fill, None);
                            draw_text_single(
                                hdc,
                                if is_serif { "Sách in" } else { "Hiện đại" },
                                &z.rect,
                                f,
                                tc,
                                align_center(),
                            );
                        }
                        POP_ACT_OPEN_LIST
                        | POP_ACT_DUPLICATE
                        | POP_ACT_OPEN_FOLDER
                        | POP_ACT_TOGGLE_AUTOSTART
                        | POP_ACT_DELETE => {
                            if z.action == POP_ACT_OPEN_LIST {
                                let div_y = z.rect.top - scale_dpi(8, d);
                                draw_line(hdc, pad, div_y, w - pad, div_y, t.divider, 1);
                            }
                            if z.action == POP_ACT_DELETE {
                                let div_y = z.rect.top - scale_dpi(6, d);
                                draw_line(hdc, pad, div_y, w - pad, div_y, t.divider, 1);
                            }
                            let is_del = z.action == POP_ACT_DELETE;
                            if is_hov {
                                draw_round_box(
                                    hdc,
                                    &z.rect,
                                    scale_dpi(6, d),
                                    if is_del { t.danger_bg } else { t.hover },
                                    None,
                                );
                            }
                            let (label, right_hint) = match z.action {
                                POP_ACT_OPEN_LIST => ("Mở bảng lưu", "Ctrl+L"),
                                POP_ACT_DUPLICATE => ("Nhân bản ghi chú", ""),
                                POP_ACT_OPEN_FOLDER => ("Thư mục dữ liệu", ""),
                                POP_ACT_TOGGLE_AUTOSTART => (
                                    "Chạy cùng Windows",
                                    if self.autostart_on { "Bật" } else { "Tắt" },
                                ),
                                _ => ("Xóa ghi chú này", ""),
                            };
                            let lr = RECT {
                                left: z.rect.left + scale_dpi(8, d),
                                top: z.rect.top,
                                right: z.rect.right - scale_dpi(48, d),
                                bottom: z.rect.bottom,
                            };
                            draw_text_single(
                                hdc,
                                label,
                                &lr,
                                self.fonts.ui,
                                if is_del { t.danger } else { t.ink },
                                align_left(),
                            );
                            if !right_hint.is_empty() {
                                let rr = RECT {
                                    left: z.rect.right - scale_dpi(54, d),
                                    top: z.rect.top,
                                    right: z.rect.right - scale_dpi(8, d),
                                    bottom: z.rect.bottom,
                                };
                                draw_text_single(
                                    hdc,
                                    right_hint,
                                    &rr,
                                    self.fonts.ui_small_bold,
                                    if z.action == POP_ACT_TOGGLE_AUTOSTART && self.autostart_on {
                                        t.save_ok
                                    } else {
                                        t.ink_subtle
                                    },
                                    align_right(),
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

unsafe extern "system" fn popover_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PopoverState;

    match msg {
        WM_ERASEBKGND => return 1,
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) as u32 == WA_INACTIVE {
                DestroyWindow(hwnd);
            }
            return 0;
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                DestroyWindow(hwnd);
                return 0;
            }
        }
        WM_SETCURSOR => {
            if !ptr.is_null() && (*ptr).hovered.is_some() {
                windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(LoadCursorW(
                    std::ptr::null_mut(),
                    IDC_HAND,
                ));
                return 1;
            }
        }
        WM_MOUSEMOVE => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                if !st.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tme);
                    st.tracking_mouse = true;
                }
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let next_hov = st.zones.iter().position(|z| pt_in_rect(&z.rect, x, y));
                if next_hov != st.hovered {
                    st.hovered = next_hov;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            return 0;
        }
        WM_MOUSELEAVE => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.tracking_mouse = false;
                if st.hovered.is_some() {
                    st.hovered = None;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            return 0;
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                let st = &*ptr;
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                if let Some(z) = st.zones.iter().find(|z| pt_in_rect(&z.rect, x, y)) {
                    let owner = st.owner;
                    let act = z.action;
                    let payload = z.payload;
                    DestroyWindow(hwnd);
                    PostMessageW(owner, WM_APP_POPOVER_RESULT, act, payload);
                    return 0;
                }
            }
            return 0;
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !ptr.is_null() {
                let st = &*ptr;
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                let w = rc.right - rc.left;
                let h = rc.bottom - rc.top;
                let mem_dc = CreateCompatibleDC(hdc);
                let bmp = CreateCompatibleBitmap(hdc, w.max(1), h.max(1));
                let old_bmp = SelectObject(mem_dc, bmp as _);
                st.paint(mem_dc, w, h);
                BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
                SelectObject(mem_dc, old_bmp);
                DeleteObject(bmp as _);
                DeleteDC(mem_dc);
            }
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_NCDESTROY => {
            if !ptr.is_null() {
                let mut st = Box::from_raw(ptr);
                st.fonts.destroy();
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
        }
        _ => {}
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}
