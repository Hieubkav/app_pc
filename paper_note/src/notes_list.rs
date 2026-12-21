use crate::models::{format_relative_time, Note};
use crate::startup::to_wide;
use crate::theme::{theme_by_id, PaperTheme, THEMES};
use crate::ui_draw::{
    align_center, align_left, apply_win11_rounded_chrome, draw_icon_close, draw_icon_trash,
    draw_line, draw_round_box, draw_text_single, draw_text_wrap, pt_in_rect, scale_dpi,
    ThemeBrushes, UiFonts,
};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EndPaint, FillRect, IntersectClipRect, InvalidateRect, ScreenToClient, SelectObject,
    SetBkColor, SetTextColor, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetWindowLongPtrW, KillTimer, LoadCursorW,
    MoveWindow, PostMessageW, RegisterClassExW, SendMessageW, SetCursor, SetForegroundWindow,
    SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, EN_CHANGE, ES_AUTOHSCROLL,
    GWLP_USERDATA, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT,
    HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, IDC_HAND, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_SHOW, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_ERASEBKGND, WM_GETTEXT,
    WM_GETTEXTLENGTH, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_SETFONT, WM_SIZE,
    WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
    WS_VISIBLE,
};

pub const WM_APP_HUB_OPEN_NOTE: u32 = WM_APP + 60; // lParam = *mut String (note id)
pub const WM_APP_HUB_NEW_NOTE: u32 = WM_APP + 61;
pub const WM_APP_HUB_DELETE_NOTE: u32 = WM_APP + 62; // lParam = *mut String (note id)
pub const WM_APP_HUB_UNDO_DELETE: u32 = WM_APP + 63;

const LIST_CLASS: &str = "PaperNoteSavedHubClass";
const SEARCH_CTRL_ID: isize = 301;
const UNDO_TIMER_ID: usize = 901;

struct CardLayout {
    note_id: String,
    card_rect: RECT,
    del_rect: RECT,
}

struct NotesHubState {
    host_hwnd: HWND,
    search_hwnd: HWND,
    theme: &'static PaperTheme,
    brushes: ThemeBrushes,
    fonts: UiFonts,
    dpi: u32,
    notes: Vec<Note>,
    query: String,
    scroll_y: i32,
    max_scroll: i32,
    new_btn_rect: RECT,
    close_btn_rect: RECT,
    search_box_rect: RECT,
    list_area: RECT,
    undo_bar_rect: RECT,
    undo_btn_rect: RECT,
    undo_visible: bool,
    cards: Vec<CardLayout>,
    hover_new: bool,
    hover_close: bool,
    hover_card: Option<usize>,
    hover_del: Option<usize>,
    hover_undo: bool,
    tracking_mouse: bool,
}

pub unsafe fn register_notes_hub_class(hinstance: HINSTANCE) {
    let cls = to_wide(LIST_CLASS);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(hub_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: cls.as_ptr(),
        hIconSm: std::ptr::null_mut(),
    };
    RegisterClassExW(&wc);
}

pub unsafe fn create_notes_hub_window(
    hinstance: HINSTANCE,
    host_hwnd: HWND,
    notes: Vec<Note>,
) -> HWND {
    let cls = to_wide(LIST_CLASS);
    let title = to_wide("PaperNote — Bảng lưu");
    let dpi_init = windows_sys::Win32::UI::HiDpi::GetDpiForSystem().max(96);
    let hub_w = scale_dpi(380, dpi_init);
    let hub_h = scale_dpi(540, dpi_init);
    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        title.as_ptr(),
        WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_SYSMENU,
        120,
        120,
        hub_w,
        hub_h,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null(),
    );

    let dpi = GetDpiForWindow(hwnd).max(96);
    let theme = &THEMES[0];
    let fonts = UiFonts::new(dpi);
    let brushes = ThemeBrushes::new(theme);

    let edit_cls = to_wide("EDIT");
    let search_hwnd = CreateWindowExW(
        0,
        edit_cls.as_ptr(),
        std::ptr::null(),
        WS_CHILD | WS_VISIBLE | (ES_AUTOHSCROLL as u32),
        0,
        0,
        100,
        24,
        hwnd,
        SEARCH_CTRL_ID as _,
        hinstance,
        std::ptr::null(),
    );
    SendMessageW(search_hwnd, WM_SETFONT, fonts.ui as WPARAM, 1);

    // Subtle placeholder cue banner
    const EM_SETCUEBANNER: u32 = 0x1501;
    let cue = to_wide("Tìm nhanh ghi chú...");
    SendMessageW(search_hwnd, EM_SETCUEBANNER, 1, cue.as_ptr() as LPARAM);

    let mut st = Box::new(NotesHubState {
        host_hwnd,
        search_hwnd,
        theme,
        brushes,
        fonts,
        dpi,
        notes,
        query: String::new(),
        scroll_y: 0,
        max_scroll: 0,
        new_btn_rect: std::mem::zeroed(),
        close_btn_rect: std::mem::zeroed(),
        search_box_rect: std::mem::zeroed(),
        list_area: std::mem::zeroed(),
        undo_bar_rect: std::mem::zeroed(),
        undo_btn_rect: std::mem::zeroed(),
        undo_visible: false,
        cards: Vec::new(),
        hover_new: false,
        hover_close: false,
        hover_card: None,
        hover_del: None,
        hover_undo: false,
        tracking_mouse: false,
    });

    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    st.layout(rc.right - rc.left, rc.bottom - rc.top);

    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
    apply_win11_rounded_chrome(hwnd, theme.border);
    hwnd
}

pub unsafe fn update_hub_notes(hub_hwnd: HWND, notes: Vec<Note>) {
    let ptr = GetWindowLongPtrW(hub_hwnd, GWLP_USERDATA) as *mut NotesHubState;
    if ptr.is_null() {
        return;
    }
    let st = &mut *ptr;
    st.notes = notes;
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hub_hwnd, &mut rc);
    st.layout(rc.right - rc.left, rc.bottom - rc.top);
    InvalidateRect(hub_hwnd, std::ptr::null(), 0);
}

pub unsafe fn show_hub_undo_banner(hub_hwnd: HWND) {
    let ptr = GetWindowLongPtrW(hub_hwnd, GWLP_USERDATA) as *mut NotesHubState;
    if ptr.is_null() {
        return;
    }
    let st = &mut *ptr;
    st.undo_visible = true;
    SetTimer(hub_hwnd, UNDO_TIMER_ID, 5500, None);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hub_hwnd, &mut rc);
    st.layout(rc.right - rc.left, rc.bottom - rc.top);
    InvalidateRect(hub_hwnd, std::ptr::null(), 0);
}

pub unsafe fn show_notes_hub(hub_hwnd: HWND, anchor_rect: Option<RECT>) {
    if let Some(ar) = anchor_rect {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hub_hwnd, &mut rc);
        let w = (rc.right - rc.left).max(360);
        let x = if ar.left - w - 12 > 20 {
            ar.left - w - 12
        } else {
            ar.right + 12
        };
        let y = ar.top.max(20);
        SetWindowPos(hub_hwnd, std::ptr::null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
    }
    ShowWindow(hub_hwnd, SW_SHOW);
    SetForegroundWindow(hub_hwnd);
    let ptr = GetWindowLongPtrW(hub_hwnd, GWLP_USERDATA) as *mut NotesHubState;
    if !ptr.is_null() {
        SetFocus((*ptr).search_hwnd);
    }
}

impl NotesHubState {
    fn filtered_notes(&self) -> Vec<&Note> {
        let q = self.query.trim().to_lowercase();
        self.notes
            .iter()
            .filter(|n| {
                if q.is_empty() {
                    true
                } else {
                    n.title.to_lowercase().contains(&q) || n.plain_text.to_lowercase().contains(&q)
                }
            })
            .collect()
    }

    unsafe fn layout(&mut self, w: i32, h: i32) {
        let d = self.dpi;
        let hdr_h = scale_dpi(46, d);
        let pad = scale_dpi(14, d);

        let close_w = scale_dpi(30, d);
        self.close_btn_rect = RECT {
            left: w - scale_dpi(10, d) - close_w,
            top: (hdr_h - close_w) / 2,
            right: w - scale_dpi(10, d),
            bottom: (hdr_h + close_w) / 2,
        };

        let new_w = scale_dpi(62, d);
        let new_h = scale_dpi(28, d);
        self.new_btn_rect = RECT {
            left: self.close_btn_rect.left - scale_dpi(8, d) - new_w,
            top: (hdr_h - new_h) / 2,
            right: self.close_btn_rect.left - scale_dpi(8, d),
            bottom: (hdr_h + new_h) / 2,
        };

        let search_top = hdr_h + scale_dpi(10, d);
        let search_h = scale_dpi(34, d);
        self.search_box_rect = RECT {
            left: pad,
            top: search_top,
            right: w - pad,
            bottom: search_top + search_h,
        };

        let inner_pad = scale_dpi(10, d);
        let edit_h = scale_dpi(20, d);
        MoveWindow(
            self.search_hwnd,
            self.search_box_rect.left + inner_pad,
            self.search_box_rect.top + (search_h - edit_h) / 2,
            (self.search_box_rect.right - self.search_box_rect.left - inner_pad * 2).max(60),
            edit_h,
            1,
        );

        let undo_h = if self.undo_visible { scale_dpi(42, d) } else { 0 };
        self.list_area = RECT {
            left: 0,
            top: self.search_box_rect.bottom + scale_dpi(10, d),
            right: w,
            bottom: (h - undo_h - scale_dpi(8, d)).max(self.search_box_rect.bottom + 20),
        };

        if self.undo_visible {
            self.undo_bar_rect = RECT {
                left: pad,
                top: h - undo_h - scale_dpi(4, d),
                right: w - pad,
                bottom: h - scale_dpi(8, d),
            };
            let ub_w = scale_dpi(78, d);
            self.undo_btn_rect = RECT {
                left: self.undo_bar_rect.right - ub_w - scale_dpi(8, d),
                top: self.undo_bar_rect.top + scale_dpi(6, d),
                right: self.undo_bar_rect.right - scale_dpi(8, d),
                bottom: self.undo_bar_rect.bottom - scale_dpi(6, d),
            };
        }

        // Compute scrollable cards
        self.cards.clear();
        let card_h = scale_dpi(84, d);
        let gap = scale_dpi(8, d);
        let filtered_ids: Vec<String> = self.filtered_notes().into_iter().map(|n| n.id.clone()).collect();
        let total_content_h = (filtered_ids.len() as i32) * (card_h + gap);
        let view_h = (self.list_area.bottom - self.list_area.top).max(1);
        self.max_scroll = (total_content_h - view_h + scale_dpi(10, d)).max(0);
        self.scroll_y = self.scroll_y.clamp(0, self.max_scroll);

        let mut cy = self.list_area.top - self.scroll_y;
        let del_sz = scale_dpi(26, d);
        for note_id in filtered_ids {
            let cr = RECT {
                left: pad,
                top: cy,
                right: w - pad,
                bottom: cy + card_h,
            };
            let dr = RECT {
                left: cr.right - del_sz - scale_dpi(8, d),
                top: cr.top + scale_dpi(8, d),
                right: cr.right - scale_dpi(8, d),
                bottom: cr.top + scale_dpi(8, d) + del_sz,
            };
            self.cards.push(CardLayout {
                note_id,
                card_rect: cr,
                del_rect: dr,
            });
            cy += card_h + gap;
        }
    }

    unsafe fn paint(&self, hdc: windows_sys::Win32::Graphics::Gdi::HDC, w: i32, h: i32) {
        let t = self.theme;
        let d = self.dpi;
        let hdr_h = scale_dpi(46, d);

        // Matte paper background
        let full = RECT { left: 0, top: 0, right: w, bottom: h };
        FillRect(hdc, &full, self.brushes.bg_grain);

        // Header bar
        let hdr_rc = RECT { left: 0, top: 0, right: w, bottom: hdr_h };
        FillRect(hdc, &hdr_rc, self.brushes.header_grain);
        draw_line(hdc, 0, hdr_h - 1, w, hdr_h - 1, t.divider, 1);

        // Title + count pill
        let title_rc = RECT {
            left: scale_dpi(16, d),
            top: 0,
            right: scale_dpi(110, d),
            bottom: hdr_h,
        };
        draw_text_single(hdc, "Bảng lưu", &title_rc, self.fonts.title, t.ink, align_left());

        let badge_w = scale_dpi(28, d);
        let badge_h = scale_dpi(20, d);
        let badge_rc = RECT {
            left: scale_dpi(96, d),
            top: (hdr_h - badge_h) / 2,
            right: scale_dpi(96, d) + badge_w,
            bottom: (hdr_h + badge_h) / 2,
        };
        draw_round_box(hdc, &badge_rc, scale_dpi(10, d), t.pill_bg, None);
        draw_text_single(
            hdc,
            &self.notes.len().to_string(),
            &badge_rc,
            self.fonts.ui_small_bold,
            t.ink,
            align_center(),
        );

        // Single solid primary CTA "+ Mới" (RUI-031)
        let new_fill = if self.hover_new { t.ink } else { t.accent };
        draw_round_box(hdc, &self.new_btn_rect, scale_dpi(6, d), new_fill, None);
        draw_text_single(
            hdc,
            "+ Mới",
            &self.new_btn_rect,
            self.fonts.ui_small_bold,
            t.accent_text,
            align_center(),
        );

        // Close button
        if self.hover_close {
            draw_round_box(hdc, &self.close_btn_rect, scale_dpi(6, d), t.danger_bg, None);
        }
        draw_icon_close(
            hdc,
            &self.close_btn_rect,
            if self.hover_close { t.danger } else { t.ink_muted },
            d,
        );

        // Search box frame
        draw_round_box(
            hdc,
            &self.search_box_rect,
            scale_dpi(7, d),
            t.elevated,
            Some(t.border),
        );

        // Clip scrollable card list area
        windows_sys::Win32::Graphics::Gdi::SaveDC(hdc);
        IntersectClipRect(
            hdc,
            self.list_area.left,
            self.list_area.top,
            self.list_area.right,
            self.list_area.bottom,
        );

        let filtered = self.filtered_notes();
        if filtered.is_empty() {
            let empty_rc = RECT {
                left: scale_dpi(24, d),
                top: self.list_area.top + scale_dpi(40, d),
                right: w - scale_dpi(24, d),
                bottom: self.list_area.top + scale_dpi(110, d),
            };
            draw_text_single(
                hdc,
                "Không tìm thấy ghi chú phù hợp",
                &empty_rc,
                self.fonts.ui_semi,
                t.ink_muted,
                align_center(),
            );
        } else {
            for (idx, card) in self.cards.iter().enumerate() {
                if card.card_rect.bottom < self.list_area.top || card.card_rect.top > self.list_area.bottom {
                    continue;
                }
                let Some(note) = filtered.get(idx) else { continue };
                let note_theme = theme_by_id(&note.theme);
                let is_hov = self.hover_card == Some(idx);

                let border = if is_hov { t.accent } else { t.divider };
                let fill = if is_hov { note_theme.elevated } else { t.elevated };
                draw_round_box(hdc, &card.card_rect, scale_dpi(9, d), fill, Some(border));

                // Left 4px paper-tint accent bar
                let bar = RECT {
                    left: card.card_rect.left + 1,
                    top: card.card_rect.top + scale_dpi(6, d),
                    right: card.card_rect.left + scale_dpi(5, d),
                    bottom: card.card_rect.bottom - scale_dpi(6, d),
                };
                draw_round_box(hdc, &bar, scale_dpi(2, d), note_theme.card_accent, None);

                // Title
                let tr = RECT {
                    left: card.card_rect.left + scale_dpi(14, d),
                    top: card.card_rect.top + scale_dpi(8, d),
                    right: card.del_rect.left - scale_dpi(6, d),
                    bottom: card.card_rect.top + scale_dpi(28, d),
                };
                draw_text_single(hdc, &note.title, &tr, self.fonts.ui_semi, t.ink, align_left());

                // Snippet (2 lines)
                let sr = RECT {
                    left: card.card_rect.left + scale_dpi(14, d),
                    top: card.card_rect.top + scale_dpi(30, d),
                    right: card.card_rect.right - scale_dpi(12, d),
                    bottom: card.card_rect.bottom - scale_dpi(24, d),
                };
                draw_text_wrap(hdc, &note.snippet(), &sr, self.fonts.ui_small, t.ink_muted);

                // Meta row (timestamp + chars + status)
                let mut meta = format!("{} · {} ký tự", format_relative_time(note.updated_at), note.char_count());
                if note.pinned {
                    meta.push_str(" · Ghim");
                }
                if note.is_open {
                    meta.push_str(" · Đang mở");
                }
                let mr = RECT {
                    left: card.card_rect.left + scale_dpi(14, d),
                    top: card.card_rect.bottom - scale_dpi(22, d),
                    right: card.card_rect.right - scale_dpi(12, d),
                    bottom: card.card_rect.bottom - scale_dpi(6, d),
                };
                draw_text_single(hdc, &meta, &mr, self.fonts.ui_small, t.ink_subtle, align_left());

                // Hover delete button
                if is_hov || self.hover_del == Some(idx) {
                    let del_hov = self.hover_del == Some(idx);
                    if del_hov {
                        draw_round_box(hdc, &card.del_rect, scale_dpi(5, d), t.danger_bg, None);
                    }
                    draw_icon_trash(
                        hdc,
                        &card.del_rect,
                        if del_hov { t.danger } else { t.ink_subtle },
                        d,
                    );
                }
            }
        }
        windows_sys::Win32::Graphics::Gdi::RestoreDC(hdc, -1);

        // Undo toast bar (5-second P0 safety)
        if self.undo_visible {
            draw_round_box(hdc, &self.undo_bar_rect, scale_dpi(8, d), t.ink, None);
            let msg_rc = RECT {
                left: self.undo_bar_rect.left + scale_dpi(12, d),
                top: self.undo_bar_rect.top,
                right: self.undo_btn_rect.left - scale_dpi(8, d),
                bottom: self.undo_bar_rect.bottom,
            };
            draw_text_single(
                hdc,
                "Đã xóa ghi chú",
                &msg_rc,
                self.fonts.ui_small,
                t.accent_text,
                align_left(),
            );
            let btn_fill = if self.hover_undo { t.hover } else { t.accent };
            draw_round_box(hdc, &self.undo_btn_rect, scale_dpi(5, d), btn_fill, None);
            draw_text_single(
                hdc,
                "Hoàn tác",
                &self.undo_btn_rect,
                self.fonts.ui_small_bold,
                if self.hover_undo { t.ink } else { crate::theme::rgb(0xF7, 0xD8, 0x7C) },
                align_center(),
            );
        }

        // Subtle outer border
        draw_line(hdc, 0, 0, w, 0, t.border, 1);
        draw_line(hdc, 0, h - 1, w, h - 1, t.border, 1);
        draw_line(hdc, 0, 0, 0, h, t.border, 1);
        draw_line(hdc, w - 1, 0, w - 1, h, t.border, 1);
    }
}

unsafe fn get_edit_text(hwnd: HWND) -> String {
    let len = SendMessageW(hwnd, WM_GETTEXTLENGTH, 0, 0) as usize;
    if len == 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len + 2];
    let n = SendMessageW(hwnd, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as LPARAM) as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

unsafe extern "system" fn hub_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NotesHubState;

    match msg {
        WM_NCCALCSIZE => {
            if wparam != 0 {
                return 0;
            }
        }
        WM_ERASEBKGND => return 1,
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
            return 0;
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                ShowWindow(hwnd, SW_HIDE);
                return 0;
            }
        }
        WM_TIMER => {
            if wparam == UNDO_TIMER_ID && !ptr.is_null() {
                KillTimer(hwnd, UNDO_TIMER_ID);
                let st = &mut *ptr;
                st.undo_visible = false;
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                st.layout(rc.right - rc.left, rc.bottom - rc.top);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                return 0;
            }
        }
        WM_SIZE => {
            if !ptr.is_null() {
                let w = (lparam & 0xFFFF) as i32;
                let h = ((lparam >> 16) & 0xFFFF) as i32;
                (*ptr).layout(w, h);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            return 0;
        }
        WM_CTLCOLOREDIT => {
            if !ptr.is_null() {
                let st = &*ptr;
                let hdc = wparam as windows_sys::Win32::Graphics::Gdi::HDC;
                SetBkColor(hdc, st.theme.elevated);
                SetTextColor(hdc, st.theme.ink);
                return st.brushes.elevated as LRESULT;
            }
        }
        WM_COMMAND => {
            if !ptr.is_null() {
                let id = (wparam & 0xFFFF) as isize;
                let notif = ((wparam >> 16) & 0xFFFF) as u32;
                if id == SEARCH_CTRL_ID && notif == EN_CHANGE {
                    let st = &mut *ptr;
                    st.query = get_edit_text(st.search_hwnd);
                    st.scroll_y = 0;
                    let mut rc: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut rc);
                    st.layout(rc.right - rc.left, rc.bottom - rc.top);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            return 0;
        }
        WM_NCHITTEST => {
            if !ptr.is_null() {
                let st = &*ptr;
                let mut pt = POINT {
                    x: (lparam & 0xFFFF) as i16 as i32,
                    y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                let b = scale_dpi(7, st.dpi);
                let left = pt.x < b;
                let right = pt.x >= rc.right - b;
                let top = pt.y < b;
                let bottom = pt.y >= rc.bottom - b;
                if top && left { return HTTOPLEFT as LRESULT; }
                if top && right { return HTTOPRIGHT as LRESULT; }
                if bottom && left { return HTBOTTOMLEFT as LRESULT; }
                if bottom && right { return HTBOTTOMRIGHT as LRESULT; }
                if left { return HTLEFT as LRESULT; }
                if right { return HTRIGHT as LRESULT; }
                if top { return HTTOP as LRESULT; }
                if bottom { return HTBOTTOM as LRESULT; }

                let hdr_h = scale_dpi(46, st.dpi);
                if pt.y < hdr_h
                    && !pt_in_rect(&st.new_btn_rect, pt.x, pt.y)
                    && !pt_in_rect(&st.close_btn_rect, pt.x, pt.y)
                {
                    return HTCAPTION as LRESULT;
                }
                return HTCLIENT as LRESULT;
            }
        }
        WM_MOUSEWHEEL => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let delta = ((wparam >> 16) as i16) as i32;
                st.scroll_y = (st.scroll_y - delta / 3).clamp(0, st.max_scroll);
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                st.layout(rc.right - rc.left, rc.bottom - rc.top);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            return 0;
        }
        WM_SETCURSOR => {
            if !ptr.is_null() && (lparam & 0xFFFF) as u32 == HTCLIENT {
                let st = &*ptr;
                if st.hover_new
                    || st.hover_close
                    || st.hover_card.is_some()
                    || st.hover_del.is_some()
                    || st.hover_undo
                {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                    return 1;
                }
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

                let hn = pt_in_rect(&st.new_btn_rect, x, y);
                let hc = pt_in_rect(&st.close_btn_rect, x, y);
                let hu = st.undo_visible && pt_in_rect(&st.undo_btn_rect, x, y);
                let mut h_card = None;
                let mut h_del = None;
                if pt_in_rect(&st.list_area, x, y) {
                    for (i, c) in st.cards.iter().enumerate() {
                        if pt_in_rect(&c.del_rect, x, y) {
                            h_card = Some(i);
                            h_del = Some(i);
                            break;
                        }
                        if pt_in_rect(&c.card_rect, x, y) {
                            h_card = Some(i);
                            break;
                        }
                    }
                }
                if hn != st.hover_new
                    || hc != st.hover_close
                    || hu != st.hover_undo
                    || h_card != st.hover_card
                    || h_del != st.hover_del
                {
                    st.hover_new = hn;
                    st.hover_close = hc;
                    st.hover_undo = hu;
                    st.hover_card = h_card;
                    st.hover_del = h_del;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            return 0;
        }
        WM_MOUSELEAVE => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.tracking_mouse = false;
                st.hover_new = false;
                st.hover_close = false;
                st.hover_card = None;
                st.hover_del = None;
                st.hover_undo = false;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

                if pt_in_rect(&st.close_btn_rect, x, y) {
                    ShowWindow(hwnd, SW_HIDE);
                    return 0;
                }
                if pt_in_rect(&st.new_btn_rect, x, y) {
                    PostMessageW(st.host_hwnd, WM_APP_HUB_NEW_NOTE, 0, 0);
                    return 0;
                }
                if st.undo_visible && pt_in_rect(&st.undo_btn_rect, x, y) {
                    st.undo_visible = false;
                    KillTimer(hwnd, UNDO_TIMER_ID);
                    PostMessageW(st.host_hwnd, WM_APP_HUB_UNDO_DELETE, 0, 0);
                    return 0;
                }
                if pt_in_rect(&st.list_area, x, y) {
                    for c in &st.cards {
                        if pt_in_rect(&c.del_rect, x, y) {
                            let boxed = Box::into_raw(Box::new(c.note_id.clone()));
                            PostMessageW(st.host_hwnd, WM_APP_HUB_DELETE_NOTE, 0, boxed as LPARAM);
                            return 0;
                        }
                        if pt_in_rect(&c.card_rect, x, y) {
                            let boxed = Box::into_raw(Box::new(c.note_id.clone()));
                            PostMessageW(st.host_hwnd, WM_APP_HUB_OPEN_NOTE, 0, boxed as LPARAM);
                            return 0;
                        }
                    }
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
                let old = SelectObject(mem_dc, bmp as _);
                st.paint(mem_dc, w, h);
                BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
                SelectObject(mem_dc, old);
                DeleteObject(bmp as _);
                DeleteDC(mem_dc);
            }
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_NCDESTROY => {
            if !ptr.is_null() {
                let mut st = Box::from_raw(ptr);
                st.brushes.destroy();
                st.fonts.destroy();
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
        }
        _ => {}
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}
