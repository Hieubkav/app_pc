use crate::models::Note;
use crate::popovers::{
    show_popover, PopoverKind, POP_ACT_DELETE, POP_ACT_DUPLICATE, POP_ACT_FONT_MODE,
    POP_ACT_FONT_SIZE, POP_ACT_HIGHLIGHT, POP_ACT_INK, POP_ACT_OPEN_FOLDER, POP_ACT_OPEN_LIST,
    POP_ACT_THEME, POP_ACT_TOGGLE_AUTOSTART, WM_APP_POPOVER_RESULT,
};
use crate::richedit::{
    apply_paper_style, clear_selection_formatting, create_richedit, get_plain_text,
    query_selection_format, set_editor_margins, set_plain_text, set_selection_color,
    set_selection_highlight, set_selection_size_twips, stream_in_rtf, stream_out_rtf,
    toggle_bullet_list, toggle_effect, SelectionFormat, CFE_BOLD, CFE_ITALIC, CFE_STRIKEOUT,
    CFE_UNDERLINE, CFM_BOLD, CFM_ITALIC, CFM_STRIKEOUT, CFM_UNDERLINE, EN_SELCHANGE,
    WM_APP_FMT_CHANGED, WM_APP_SHORTCUT_CLOSE_TAB, WM_APP_SHORTCUT_CYCLE_TAB,
    WM_APP_SHORTCUT_LIST, WM_APP_SHORTCUT_NEW, WM_APP_SHORTCUT_PIN, WM_APP_SHORTCUT_SAVE,
};
use crate::startup::to_wide;
use crate::storage::TabInfo;
use crate::theme::{rgb, theme_by_id, PaperTheme, HIGHLIGHT_COLORS, THEMES};
use crate::ui_draw::{
    align_center, align_left, align_right, apply_win11_rounded_chrome, draw_circle,
    draw_icon_bullets, draw_icon_close, draw_icon_eraser, draw_icon_list_mini, draw_icon_more,
    draw_icon_pin, draw_icon_plus, draw_line, draw_round_box, draw_text_single, fill_solid_rect,
    pt_in_rect, scale_dpi, ThemeBrushes, UiFonts,
};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC,
    DeleteObject, EndPaint, FillRect, IntersectClipRect, InvalidateRect, RestoreDC, SaveDC,
    ScreenToClient, SelectObject, SetBkColor, SetTextColor, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::UI::Controls::{NMHDR, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, KillTimer, LoadCursorW, MoveWindow,
    PostMessageW, RegisterClassExW, SendMessageW, SetCursor, SetTimer, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, ShowWindow, CS_DBLCLKS, EN_CHANGE, ES_AUTOHSCROLL,
    GWLP_USERDATA, GWLP_WNDPROC, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT,
    HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
    IDC_HAND, MINMAXINFO, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT,
    WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_GETTEXT, WM_GETTEXTLENGTH, WM_KEYDOWN,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_MOVE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NOTIFY, WM_PAINT, WM_SETCURSOR,
    WM_SETFONT, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME, WS_VISIBLE,
};

// Messages posted from Sticky window -> Main Host Coordinator
pub const WM_APP_STICKY_SAVE: u32 = WM_APP + 70; // lParam = *mut SavePayload
pub const WM_APP_STICKY_NEW_TAB: u32 = WM_APP + 71;
pub const WM_APP_STICKY_OPEN_LIST: u32 = WM_APP + 72; // wParam = sticky_hwnd
pub const WM_APP_STICKY_BOUNDS: u32 = WM_APP + 73; // lParam = *mut BoundsPayload
pub const WM_APP_STICKY_STYLE: u32 = WM_APP + 74; // lParam = *mut StylePayload
pub const WM_APP_STICKY_DUPLICATE: u32 = WM_APP + 75; // lParam = *mut String (note_id)
pub const WM_APP_STICKY_DELETE: u32 = WM_APP + 76; // lParam = *mut String (note_id)
pub const WM_APP_STICKY_CLOSE_BTN: u32 = WM_APP + 77;
pub const WM_APP_STICKY_OS_CLOSE: u32 = WM_APP + 78;
pub const WM_APP_STICKY_OPEN_FOLDER: u32 = WM_APP + 79;
pub const WM_APP_STICKY_TOGGLE_AUTOSTART: u32 = WM_APP + 80;
pub const WM_APP_STICKY_SELECT_TAB: u32 = WM_APP + 81; // lParam = *mut String (note_id)
pub const WM_APP_STICKY_CLOSE_TAB: u32 = WM_APP + 82; // lParam = *mut String (note_id)
pub const WM_APP_STICKY_CYCLE_TAB: u32 = WM_APP + 83; // wParam = 1 next / 0 prev
pub const WM_APP_STICKY_RENAME_TAB: u32 = WM_APP + 84; // lParam = *mut RenamePayload

const WM_APP_RENAME_COMMIT: u32 = WM_APP + 88;
const WM_APP_RENAME_CANCEL: u32 = WM_APP + 89;

pub struct RenamePayload {
    pub note_id: String,
    pub new_title: String,
}

pub struct SavePayload {
    pub note_id: String,
    pub rtf: String,
    pub plain_text: String,
}

pub struct BoundsPayload {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub flush: bool,
}

pub struct StylePayload {
    pub note_id: String,
    pub theme: Option<String>,
    pub font_mode: Option<String>,
    pub pinned: Option<bool>,
}

const STICKY_CLASS: &str = "PaperNoteStickyWinClass";
const EDIT_CTRL_ID: isize = 201;
const AUTOSAVE_TIMER_ID: usize = 501;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnId {
    New,
    List,
    Pin,
    More,
    Close,
    Bold,
    Italic,
    Underline,
    Strike,
    Color,
    Size,
    Bullets,
    ClearFmt,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    Button(BtnId),
    Tab(usize),
    TabClose(usize),
}

struct ButtonRect {
    id: BtnId,
    rect: RECT,
}

struct TabLayout {
    id: String,
    title: String,
    theme: String,
    rect: RECT,
    close_rect: RECT,
}

pub struct StickyState {
    pub note_id: String,
    host_hwnd: HWND,
    hinstance: HINSTANCE,
    edit_hwnd: HWND,
    theme: &'static PaperTheme,
    font_mode: String,
    pinned: bool,
    total_notes_count: usize,
    tabs: Vec<TabInfo>,
    tab_layouts: Vec<TabLayout>,
    tabs_viewport: RECT,
    tab_scroll_x: i32,
    tab_max_scroll: i32,
    brushes: ThemeBrushes,
    fonts: UiFonts,
    dpi: u32,
    buttons: Vec<ButtonRect>,
    hovered: Option<HoverTarget>,
    tracking_mouse: bool,
    fmt: SelectionFormat,
    active_ink_color: u32,
    dirty: bool,
    loading: bool,
    status_rect: RECT,
    rename_hwnd: HWND,
    rename_note_id: Option<String>,
}

pub unsafe fn register_sticky_class(
    hinstance: HINSTANCE,
    app_icon: windows_sys::Win32::UI::WindowsAndMessaging::HICON,
) {
    let cls = to_wide(STICKY_CLASS);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS,
        lpfnWndProc: Some(sticky_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: app_icon,
        hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: cls.as_ptr(),
        hIconSm: app_icon,
    };
    RegisterClassExW(&wc);
}

pub unsafe fn create_sticky_window(
    hinstance: HINSTANCE,
    host_hwnd: HWND,
    note: &Note,
    tabs: Vec<TabInfo>,
    total_notes_count: usize,
    win_x: Option<i32>,
    win_y: Option<i32>,
    win_w: i32,
    win_h: i32,
    pinned: bool,
) -> HWND {
    let cls = to_wide(STICKY_CLASS);
    let title = to_wide(&note.title);

    let dpi_init = GetDpiForSystem().max(96);
    let w = if win_x.is_none() {
        scale_dpi(win_w.max(560), dpi_init)
    } else {
        win_w.max(scale_dpi(400, dpi_init))
    };
    let h = if win_x.is_none() {
        scale_dpi(win_h.max(500), dpi_init)
    } else {
        win_h.max(scale_dpi(320, dpi_init))
    };

    let (x, y) = match (win_x, win_y) {
        (Some(nx), Some(ny)) if nx > -1600 && nx < 7680 && ny > -200 && ny < 4320 => (nx, ny),
        _ => {
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            ((sw - w) / 2, (sh - h) / 2)
        }
    };

    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        title.as_ptr(),
        WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_SYSMENU,
        x,
        y,
        w,
        h,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null(),
    );

    let dpi = GetDpiForWindow(hwnd).max(96);
    let theme = theme_by_id(&note.theme);
    let fonts = UiFonts::new(dpi);
    let brushes = ThemeBrushes::new(theme);

    let edit_hwnd = create_richedit(hwnd, EDIT_CTRL_ID, 0, 44, w, (h - 86).max(100));

    let mut st = Box::new(StickyState {
        note_id: note.id.clone(),
        host_hwnd,
        hinstance,
        edit_hwnd,
        theme,
        font_mode: note.font_mode.clone(),
        pinned,
        total_notes_count,
        tabs,
        tab_layouts: Vec::new(),
        tabs_viewport: std::mem::zeroed(),
        tab_scroll_x: 0,
        tab_max_scroll: 0,
        brushes,
        fonts,
        dpi,
        buttons: Vec::with_capacity(14),
        hovered: None,
        tracking_mouse: false,
        fmt: SelectionFormat {
            size_px: 15,
            color: theme.ink,
            ..Default::default()
        },
        active_ink_color: rgb(0xA6, 0x3A, 0x2B),
        dirty: false,
        loading: true,
        status_rect: std::mem::zeroed(),
        rename_hwnd: std::ptr::null_mut(),
        rename_note_id: None,
    });

    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    st.layout(rc.right - rc.left, rc.bottom - rc.top);
    st.hydrate_note(hwnd, note);

    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);

    apply_win11_rounded_chrome(hwnd, theme.border);
    if pinned {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }

    ShowWindow(hwnd, SW_SHOW);
    SetFocus(edit_hwnd);
    hwnd
}

pub unsafe fn switch_sticky_to_note(
    hwnd: HWND,
    note: &Note,
    tabs: Vec<TabInfo>,
    total_notes_count: usize,
) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
    if ptr.is_null() {
        return;
    }
    let st = &mut *ptr;
    st.tabs = tabs;
    st.total_notes_count = total_notes_count;
    st.hydrate_note(hwnd, note);
    st.ensure_active_tab_visible();
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    st.layout(rc.right - rc.left, rc.bottom - rc.top);
    InvalidateRect(hwnd, std::ptr::null(), 0);
    SetFocus(st.edit_hwnd);
}

pub unsafe fn sync_sticky_tabs(hwnd: HWND, tabs: Vec<TabInfo>, total_notes_count: usize) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
    if ptr.is_null() {
        return;
    }
    let st = &mut *ptr;
    st.tabs = tabs;
    st.total_notes_count = total_notes_count;
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    st.layout(rc.right - rc.left, rc.bottom - rc.top);
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

pub unsafe fn flush_sticky_now(hwnd: HWND) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;
    if !ptr.is_null() {
        (*ptr).flush_save(hwnd);
    }
}

impl StickyState {
    fn header_h(&self) -> i32 {
        scale_dpi(42, self.dpi)
    }

    fn footer_h(&self) -> i32 {
        scale_dpi(42, self.dpi)
    }

    unsafe fn hydrate_note(&mut self, hwnd: HWND, note: &Note) {
        self.loading = true;
        KillTimer(hwnd, AUTOSAVE_TIMER_ID);
        self.dirty = false;

        self.note_id = note.id.clone();
        self.theme = theme_by_id(&note.theme);
        self.font_mode = note.font_mode.clone();
        self.brushes.rebuild_if_needed(self.theme);
        apply_win11_rounded_chrome(hwnd, self.theme.border);

        let wide_t = to_wide(&note.title);
        SetWindowTextW(hwnd, wide_t.as_ptr());

        // Clear & load RichEdit content cleanly
        set_plain_text(self.edit_hwnd, "");
        apply_paper_style(self.edit_hwnd, self.theme, &note.font_mode, false);
        if !note.rtf.trim().is_empty() {
            stream_in_rtf(self.edit_hwnd, &note.rtf);
            apply_paper_style(self.edit_hwnd, self.theme, &note.font_mode, false);
        } else if !note.plain_text.is_empty() {
            set_plain_text(self.edit_hwnd, &note.plain_text);
            apply_paper_style(self.edit_hwnd, self.theme, &note.font_mode, true);
        }
        self.fmt = query_selection_format(self.edit_hwnd, self.theme.ink);
        self.loading = false;
        InvalidateRect(self.edit_hwnd, std::ptr::null(), 1);
    }

    fn ensure_active_tab_visible(&mut self) {
        if let Some(tab) = self.tab_layouts.iter().find(|t| t.id == self.note_id) {
            if tab.rect.left < self.tabs_viewport.left {
                self.tab_scroll_x =
                    (self.tab_scroll_x - (self.tabs_viewport.left - tab.rect.left)).max(0);
            } else if tab.rect.right > self.tabs_viewport.right {
                self.tab_scroll_x = (self.tab_scroll_x + (tab.rect.right - self.tabs_viewport.right))
                    .min(self.tab_max_scroll);
            }
        }
    }

    unsafe fn layout(&mut self, w: i32, h: i32) {
        let d = self.dpi;
        let hdr_h = self.header_h();
        let ftr_h = self.footer_h();
        let btn_sz = scale_dpi(30, d);
        let top_y = (hdr_h - btn_sz) / 2;

        self.buttons.clear();
        self.tab_layouts.clear();

        // Top-Left: [Bảng lưu (N)] pill
        let pill_x = scale_dpi(8, d);
        let pill_w = scale_dpi(114, d);
        let pill_h = scale_dpi(28, d);
        let pill_y = (hdr_h - pill_h) / 2;
        self.buttons.push(ButtonRect {
            id: BtnId::List,
            rect: RECT {
                left: pill_x,
                top: pill_y,
                right: pill_x + pill_w,
                bottom: pill_y + pill_h,
            },
        });

        // Top-Right: [Pin] [⋯] [×]
        let mut rx = w - scale_dpi(8, d);
        let close_rc = RECT { left: rx - btn_sz, top: top_y, right: rx, bottom: top_y + btn_sz };
        rx -= btn_sz + scale_dpi(2, d);
        let more_rc = RECT { left: rx - btn_sz, top: top_y, right: rx, bottom: top_y + btn_sz };
        rx -= btn_sz + scale_dpi(2, d);
        let pin_rc = RECT { left: rx - btn_sz, top: top_y, right: rx, bottom: top_y + btn_sz };

        self.buttons.push(ButtonRect { id: BtnId::Pin, rect: pin_rc });
        self.buttons.push(ButtonRect { id: BtnId::More, rect: more_rc });
        self.buttons.push(ButtonRect { id: BtnId::Close, rect: close_rc });

        // Middle: Adaptive Kindle Tab Strip + [+] button + guaranteed drag grip space
        let strip_left = pill_x + pill_w + scale_dpi(8, d);
        let new_btn_sz = scale_dpi(28, d);
        let drag_reserve = scale_dpi(30, d); // Always keep comfortable drag space right of [+]
        let strip_max_right = (pin_rc.left - new_btn_sz - drag_reserve).max(strip_left + scale_dpi(60, d));
        let available_w = (strip_max_right - strip_left).max(0);

        let tab_count = self.tabs.len().max(1) as i32;
        let tab_gap = scale_dpi(4, d);
        let max_tab_w = scale_dpi(148, d);
        let min_tab_w = scale_dpi(96, d);
        let ideal_w = (available_w - (tab_count - 1) * tab_gap) / tab_count;
        let tab_w = ideal_w.clamp(min_tab_w, max_tab_w);

        let total_tabs_w = tab_count * tab_w + (tab_count - 1) * tab_gap;
        self.tab_max_scroll = (total_tabs_w - available_w).max(0);
        self.tab_scroll_x = self.tab_scroll_x.clamp(0, self.tab_max_scroll);

        self.tabs_viewport = RECT {
            left: strip_left,
            top: scale_dpi(6, d),
            right: strip_max_right,
            bottom: hdr_h,
        };

        let tab_top = scale_dpi(7, d);
        let tab_bottom = hdr_h;
        let close_sz = scale_dpi(18, d);
        let mut tx = strip_left - self.tab_scroll_x;

        for info in &self.tabs {
            let tr = RECT {
                left: tx,
                top: tab_top,
                right: tx + tab_w,
                bottom: tab_bottom,
            };
            let cy = (tr.top + tr.bottom) / 2;
            let cr = RECT {
                left: tr.right - close_sz - scale_dpi(5, d),
                top: cy - close_sz / 2,
                right: tr.right - scale_dpi(5, d),
                bottom: cy + close_sz / 2,
            };
            self.tab_layouts.push(TabLayout {
                id: info.id.clone(),
                title: info.title.clone(),
                theme: info.theme.clone(),
                rect: tr,
                close_rect: cr,
            });
            tx += tab_w + tab_gap;
        }

        // Place [+] right next to the last tab (or pinned at right end of viewport if overflowing)
        let new_x = (strip_left + total_tabs_w + scale_dpi(4, d)).min(strip_max_right + scale_dpi(4, d));
        let new_y = (hdr_h - new_btn_sz) / 2;
        self.buttons.push(ButtonRect {
            id: BtnId::New,
            rect: RECT {
                left: new_x,
                top: new_y,
                right: new_x + new_btn_sz,
                bottom: new_y + new_btn_sz,
            },
        });

        // Bottom Toolbar: [B] [I] [U] [S] | [A] [Aa 15] | [•≡] [Tx]   ● Đã lưu
        let ftr_top = h - ftr_h;
        let tb_y = ftr_top + (ftr_h - btn_sz) / 2;
        let mut bx = scale_dpi(8, d);
        let gap = scale_dpi(2, d);

        for id in [BtnId::Bold, BtnId::Italic, BtnId::Underline, BtnId::Strike] {
            self.buttons.push(ButtonRect {
                id,
                rect: RECT { left: bx, top: tb_y, right: bx + btn_sz, bottom: tb_y + btn_sz },
            });
            bx += btn_sz + gap;
        }
        bx += scale_dpi(6, d);

        let color_w = scale_dpi(32, d);
        self.buttons.push(ButtonRect {
            id: BtnId::Color,
            rect: RECT { left: bx, top: tb_y, right: bx + color_w, bottom: tb_y + btn_sz },
        });
        bx += color_w + gap;

        let size_w = scale_dpi(46, d);
        self.buttons.push(ButtonRect {
            id: BtnId::Size,
            rect: RECT { left: bx, top: tb_y, right: bx + size_w, bottom: tb_y + btn_sz },
        });
        bx += size_w + scale_dpi(8, d);

        self.buttons.push(ButtonRect {
            id: BtnId::Bullets,
            rect: RECT { left: bx, top: tb_y, right: bx + btn_sz, bottom: tb_y + btn_sz },
        });
        bx += btn_sz + gap;

        self.buttons.push(ButtonRect {
            id: BtnId::ClearFmt,
            rect: RECT { left: bx, top: tb_y, right: bx + btn_sz, bottom: tb_y + btn_sz },
        });

        self.status_rect = RECT {
            left: (bx + btn_sz + scale_dpi(6, d)).min(w - scale_dpi(10, d)),
            top: ftr_top,
            right: w - scale_dpi(12, d),
            bottom: h,
        };

        // Center RichEdit with generous matte paper side margins
        let side_margin = scale_dpi(8, d);
        let edit_w = (w - side_margin * 2).max(120);
        let edit_h = (h - hdr_h - ftr_h - scale_dpi(4, d)).max(80);
        MoveWindow(
            self.edit_hwnd,
            side_margin,
            hdr_h + scale_dpi(2, d),
            edit_w,
            edit_h,
            1,
        );
        set_editor_margins(
            self.edit_hwnd,
            edit_w,
            edit_h,
            scale_dpi(12, d),
            scale_dpi(12, d),
        );
    }

    fn hit_target(&self, x: i32, y: i32) -> Option<HoverTarget> {
        if let Some(b) = self.buttons.iter().find(|b| pt_in_rect(&b.rect, x, y)) {
            return Some(HoverTarget::Button(b.id));
        }
        if pt_in_rect(&self.tabs_viewport, x, y) {
            for (i, t) in self.tab_layouts.iter().enumerate() {
                if pt_in_rect(&t.close_rect, x, y) {
                    return Some(HoverTarget::TabClose(i));
                }
                if pt_in_rect(&t.rect, x, y) {
                    return Some(HoverTarget::Tab(i));
                }
            }
        }
        None
    }

    fn button_rect(&self, id: BtnId) -> Option<RECT> {
        self.buttons.iter().find(|b| b.id == id).map(|b| b.rect)
    }

    unsafe fn schedule_save(&mut self, hwnd: HWND) {
        if self.loading {
            return;
        }
        self.dirty = true;
        SetTimer(hwnd, AUTOSAVE_TIMER_ID, 80, None);
        InvalidateRect(hwnd, &self.status_rect, 0);
    }

    unsafe fn flush_save(&mut self, hwnd: HWND) {
        if !self.dirty || self.loading {
            return;
        }
        KillTimer(hwnd, AUTOSAVE_TIMER_ID);
        self.dirty = false;
        let rtf = stream_out_rtf(self.edit_hwnd);
        let plain_text = get_plain_text(self.edit_hwnd);

        let title = plain_text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("Ghi chú mới");
        let wide_t = to_wide(title);
        SetWindowTextW(hwnd, wide_t.as_ptr());

        let payload = Box::into_raw(Box::new(SavePayload {
            note_id: self.note_id.clone(),
            rtf,
            plain_text,
        }));
        PostMessageW(self.host_hwnd, WM_APP_STICKY_SAVE, 0, payload as LPARAM);
        InvalidateRect(hwnd, &self.status_rect, 0);
    }

    unsafe fn refresh_fmt(&mut self, hwnd: HWND) {
        self.fmt = query_selection_format(self.edit_hwnd, self.theme.ink);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let ftr = RECT {
            left: 0,
            top: rc.bottom - self.footer_h(),
            right: rc.right,
            bottom: rc.bottom,
        };
        InvalidateRect(hwnd, &ftr, 0);
    }

    unsafe fn paint(&self, hdc: windows_sys::Win32::Graphics::Gdi::HDC, w: i32, h: i32) {
        let t = self.theme;
        let d = self.dpi;
        let hdr_h = self.header_h();
        let ftr_h = self.footer_h();
        let ftr_top = h - ftr_h;

        // 1. Matte Kindle paper grain background
        let full = RECT { left: 0, top: 0, right: w, bottom: h };
        FillRect(hdc, &full, self.brushes.bg_grain);

        // 2. Top Header with recessed matte surface + bottom divider
        let hdr_rc = RECT { left: 0, top: 0, right: w, bottom: hdr_h };
        FillRect(hdc, &hdr_rc, self.brushes.header_grain);
        draw_line(hdc, 0, hdr_h - 1, w, hdr_h - 1, t.divider, 1);

        // 3. Draw Kindle-Paper Tabs (clipped to tabs_viewport)
        SaveDC(hdc);
        IntersectClipRect(
            hdc,
            self.tabs_viewport.left,
            0,
            self.tabs_viewport.right,
            hdr_h + 1,
        );
        for (idx, tab) in self.tab_layouts.iter().enumerate() {
            if tab.rect.right < self.tabs_viewport.left || tab.rect.left > self.tabs_viewport.right {
                continue;
            }
            let is_active = tab.id == self.note_id;
            let is_hov_tab = self.hovered == Some(HoverTarget::Tab(idx))
                || self.hovered == Some(HoverTarget::TabClose(idx));
            let is_hov_close = self.hovered == Some(HoverTarget::TabClose(idx));
            let tab_theme = theme_by_id(&tab.theme);

            if is_active {
                // Active tab merges seamlessly into the matte paper sheet below!
                let active_box = RECT {
                    left: tab.rect.left,
                    top: tab.rect.top,
                    right: tab.rect.right,
                    bottom: tab.rect.bottom + scale_dpi(6, d),
                };
                draw_round_box(hdc, &active_box, scale_dpi(7, d), t.bg, Some(t.border));
                // Erase bottom border line so paper flows continuously into writing area
                let seam = RECT {
                    left: tab.rect.left + 1,
                    top: hdr_h - 2,
                    right: tab.rect.right - 1,
                    bottom: hdr_h + 1,
                };
                fill_solid_rect(hdc, &seam, t.bg);
            } else {
                let bg = if is_hov_tab { t.hover } else { t.pill_bg };
                let inactive_box = RECT {
                    left: tab.rect.left,
                    top: tab.rect.top + scale_dpi(2, d),
                    right: tab.rect.right,
                    bottom: tab.rect.bottom - scale_dpi(3, d),
                };
                draw_round_box(hdc, &inactive_box, scale_dpi(6, d), bg, None);
            }

            // Paper tint dot on each tab
            let cy = (tab.rect.top + tab.rect.bottom) / 2;
            let dot_x = tab.rect.left + scale_dpi(11, d);
            draw_circle(hdc, dot_x, cy, scale_dpi(4, d), tab_theme.card_accent, None);

            // Tab title
            let tr = RECT {
                left: tab.rect.left + scale_dpi(20, d),
                top: tab.rect.top,
                right: tab.close_rect.left - scale_dpi(3, d),
                bottom: tab.rect.bottom,
            };
            draw_text_single(
                hdc,
                &tab.title,
                &tr,
                if is_active { self.fonts.ui_small_bold } else { self.fonts.ui_small },
                if is_active { t.ink } else { t.ink_muted },
                align_left(),
            );

            // Per-tab [×] close button
            if is_hov_close {
                draw_round_box(hdc, &tab.close_rect, scale_dpi(4, d), t.danger_bg, None);
            }
            let x_col = if is_hov_close {
                t.danger
            } else if is_active {
                t.ink_muted
            } else {
                t.ink_subtle
            };
            let cx = (tab.close_rect.left + tab.close_rect.right) / 2;
            let ccy = (tab.close_rect.top + tab.close_rect.bottom) / 2;
            let s = scale_dpi(3, d);
            draw_line(hdc, cx - s, ccy - s, cx + s + 1, ccy + s + 1, x_col, 1);
            draw_line(hdc, cx + s, ccy - s, cx - s - 1, ccy + s + 1, x_col, 1);
        }
        RestoreDC(hdc, -1);

        // 4. Footer hairline divider
        draw_line(hdc, 0, ftr_top, w, ftr_top, t.divider, 1);

        // 5. Draw all interactive chrome buttons
        for b in &self.buttons {
            let is_hov = self.hovered == Some(HoverTarget::Button(b.id));
            let r = &b.rect;
            let rad = scale_dpi(6, d);

            match b.id {
                BtnId::New => {
                    if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    draw_icon_plus(hdc, r, if is_hov { t.ink } else { t.ink_muted }, d);
                }
                BtnId::List => {
                    let bg = if is_hov { t.hover } else { t.pill_bg };
                    draw_round_box(hdc, r, rad, bg, None);
                    let cy = (r.top + r.bottom) / 2;
                    draw_icon_list_mini(hdc, r.left + scale_dpi(8, d), cy, t.ink_muted, d);
                    let tr = RECT {
                        left: r.left + scale_dpi(24, d),
                        top: r.top,
                        right: r.right - scale_dpi(26, d),
                        bottom: r.bottom,
                    };
                    draw_text_single(hdc, "Bảng lưu", &tr, self.fonts.ui_small_bold, t.ink, align_left());
                    let badge_h = scale_dpi(17, d);
                    let badge_rc = RECT {
                        left: r.right - scale_dpi(24, d),
                        top: cy - badge_h / 2,
                        right: r.right - scale_dpi(5, d),
                        bottom: cy + badge_h / 2,
                    };
                    draw_round_box(hdc, &badge_rc, scale_dpi(8, d), t.bg, None);
                    draw_text_single(
                        hdc,
                        &self.total_notes_count.to_string(),
                        &badge_rc,
                        self.fonts.ui_small_bold,
                        t.ink,
                        align_center(),
                    );
                }
                BtnId::Pin => {
                    if self.pinned {
                        draw_round_box(hdc, r, rad, t.accent, None);
                        draw_icon_pin(hdc, r, t.accent_text, d);
                    } else {
                        if is_hov {
                            draw_round_box(hdc, r, rad, t.hover, None);
                        }
                        draw_icon_pin(hdc, r, if is_hov { t.ink } else { t.ink_muted }, d);
                    }
                }
                BtnId::More => {
                    if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    draw_icon_more(hdc, r, if is_hov { t.ink } else { t.ink_muted }, d);
                }
                BtnId::Close => {
                    if is_hov {
                        draw_round_box(hdc, r, rad, t.danger_bg, None);
                    }
                    draw_icon_close(hdc, r, if is_hov { t.danger } else { t.ink_muted }, d);
                }
                BtnId::Bold => {
                    let active = self.fmt.bold;
                    if active {
                        draw_round_box(hdc, r, rad, t.accent, None);
                    } else if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    draw_text_single(
                        hdc,
                        "B",
                        r,
                        self.fonts.glyph_bold,
                        if active { t.accent_text } else if is_hov { t.ink } else { t.ink_muted },
                        align_center(),
                    );
                }
                BtnId::Italic => {
                    let active = self.fmt.italic;
                    if active {
                        draw_round_box(hdc, r, rad, t.accent, None);
                    } else if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    draw_text_single(
                        hdc,
                        "I",
                        r,
                        self.fonts.glyph_italic,
                        if active { t.accent_text } else if is_hov { t.ink } else { t.ink_muted },
                        align_center(),
                    );
                }
                BtnId::Underline => {
                    let active = self.fmt.underline;
                    if active {
                        draw_round_box(hdc, r, rad, t.accent, None);
                    } else if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    draw_text_single(
                        hdc,
                        "U",
                        r,
                        self.fonts.glyph_under,
                        if active { t.accent_text } else if is_hov { t.ink } else { t.ink_muted },
                        align_center(),
                    );
                }
                BtnId::Strike => {
                    let active = self.fmt.strike;
                    if active {
                        draw_round_box(hdc, r, rad, t.accent, None);
                    } else if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    draw_text_single(
                        hdc,
                        "S",
                        r,
                        self.fonts.glyph_strike,
                        if active { t.accent_text } else if is_hov { t.ink } else { t.ink_muted },
                        align_center(),
                    );
                    let sep_x = r.right + scale_dpi(4, d);
                    draw_line(
                        hdc,
                        sep_x,
                        r.top + scale_dpi(6, d),
                        sep_x,
                        r.bottom - scale_dpi(6, d),
                        t.divider,
                        1,
                    );
                }
                BtnId::Color => {
                    if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    let tr = RECT {
                        left: r.left,
                        top: r.top,
                        right: r.right,
                        bottom: r.bottom - scale_dpi(5, d),
                    };
                    draw_text_single(
                        hdc,
                        "A",
                        &tr,
                        self.fonts.ui_bold,
                        if is_hov { t.ink } else { t.ink_muted },
                        align_center(),
                    );
                    let bar = RECT {
                        left: r.left + scale_dpi(7, d),
                        top: r.bottom - scale_dpi(7, d),
                        right: r.right - scale_dpi(7, d),
                        bottom: r.bottom - scale_dpi(4, d),
                    };
                    fill_solid_rect(hdc, &bar, self.active_ink_color);
                }
                BtnId::Size => {
                    if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    let label = format!("Aa {}", self.fmt.size_px);
                    draw_text_single(
                        hdc,
                        &label,
                        r,
                        self.fonts.ui_small_bold,
                        if is_hov { t.ink } else { t.ink_muted },
                        align_center(),
                    );
                    let sep_x = r.right + scale_dpi(4, d);
                    draw_line(
                        hdc,
                        sep_x,
                        r.top + scale_dpi(6, d),
                        sep_x,
                        r.bottom - scale_dpi(6, d),
                        t.divider,
                        1,
                    );
                }
                BtnId::Bullets => {
                    let active = self.fmt.bullet;
                    if active {
                        draw_round_box(hdc, r, rad, t.accent, None);
                    } else if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    draw_icon_bullets(
                        hdc,
                        r,
                        if active { t.accent_text } else if is_hov { t.ink } else { t.ink_muted },
                        d,
                    );
                }
                BtnId::ClearFmt => {
                    if is_hov {
                        draw_round_box(hdc, r, rad, t.hover, None);
                    }
                    draw_icon_eraser(
                        hdc,
                        r,
                        if is_hov { t.ink } else { t.ink_muted },
                        d,
                    );
                }
            }
        }

        // 6. Right-aligned live hover hint OR quiet Auto-Save status indicator
        if self.status_rect.right - self.status_rect.left >= scale_dpi(54, d) {
            let cy = (self.status_rect.top + self.status_rect.bottom) / 2;
            let hint = self.hover_hint();
            if let Some(h_text) = hint {
                draw_text_single(
                    hdc,
                    h_text,
                    &self.status_rect,
                    self.fonts.ui_small,
                    t.ink_muted,
                    align_right(),
                );
            } else {
                let text = if self.dirty { "Đang lưu" } else { "Đã lưu" };
                let dot_color = if self.dirty { t.save_busy } else { t.save_ok };
                let text_w = scale_dpi(if self.dirty { 54 } else { 42 }, d);
                let dot_x = self.status_rect.right - text_w - scale_dpi(6, d);
                if dot_x > self.status_rect.left {
                    draw_circle(hdc, dot_x, cy, scale_dpi(3, d), dot_color, None);
                }
                draw_text_single(
                    hdc,
                    text,
                    &self.status_rect,
                    self.fonts.ui_small,
                    t.ink_subtle,
                    align_right(),
                );
            }
        }

        // Subtle outer border
        draw_line(hdc, 0, 0, w, 0, t.border, 1);
        draw_line(hdc, 0, h - 1, w, h - 1, t.border, 1);
        draw_line(hdc, 0, 0, 0, h, t.border, 1);
        draw_line(hdc, w - 1, 0, w - 1, h, t.border, 1);
    }

    unsafe fn handle_button_click(&mut self, hwnd: HWND, id: BtnId) {
        match id {
            BtnId::New => {
                self.flush_save(hwnd);
                PostMessageW(self.host_hwnd, WM_APP_STICKY_NEW_TAB, 0, 0);
            }
            BtnId::List => {
                self.flush_save(hwnd);
                PostMessageW(self.host_hwnd, WM_APP_STICKY_OPEN_LIST, hwnd as WPARAM, 0);
            }
            BtnId::Pin => {
                self.pinned = !self.pinned;
                SetWindowPos(
                    hwnd,
                    if self.pinned { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                let payload = Box::into_raw(Box::new(StylePayload {
                    note_id: self.note_id.clone(),
                    theme: None,
                    font_mode: None,
                    pinned: Some(self.pinned),
                }));
                PostMessageW(self.host_hwnd, WM_APP_STICKY_STYLE, 0, payload as LPARAM);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                SetFocus(self.edit_hwnd);
            }
            BtnId::More => {
                if let Some(rc) = self.button_rect(BtnId::More) {
                    let mut pt = POINT { x: rc.right - scale_dpi(236, self.dpi), y: rc.bottom };
                    ClientToScreen(hwnd, &mut pt);
                    show_popover(
                        self.hinstance,
                        hwnd,
                        PopoverKind::Options,
                        pt,
                        false,
                        self.theme,
                        &self.font_mode,
                        self.fmt.size_px,
                        self.dpi,
                    );
                }
            }
            BtnId::Close => {
                self.flush_save(hwnd);
                PostMessageW(self.host_hwnd, WM_APP_STICKY_CLOSE_BTN, 0, 0);
            }
            BtnId::Bold => {
                toggle_effect(self.edit_hwnd, CFM_BOLD, CFE_BOLD);
                SetFocus(self.edit_hwnd);
                self.refresh_fmt(hwnd);
                self.schedule_save(hwnd);
            }
            BtnId::Italic => {
                toggle_effect(self.edit_hwnd, CFM_ITALIC, CFE_ITALIC);
                SetFocus(self.edit_hwnd);
                self.refresh_fmt(hwnd);
                self.schedule_save(hwnd);
            }
            BtnId::Underline => {
                toggle_effect(self.edit_hwnd, CFM_UNDERLINE, CFE_UNDERLINE);
                SetFocus(self.edit_hwnd);
                self.refresh_fmt(hwnd);
                self.schedule_save(hwnd);
            }
            BtnId::Strike => {
                toggle_effect(self.edit_hwnd, CFM_STRIKEOUT, CFE_STRIKEOUT);
                SetFocus(self.edit_hwnd);
                self.refresh_fmt(hwnd);
                self.schedule_save(hwnd);
            }
            BtnId::Color => {
                if let Some(rc) = self.button_rect(BtnId::Color) {
                    let mut pt = POINT { x: rc.left, y: rc.top };
                    ClientToScreen(hwnd, &mut pt);
                    show_popover(
                        self.hinstance,
                        hwnd,
                        PopoverKind::Color,
                        pt,
                        true,
                        self.theme,
                        &self.font_mode,
                        self.fmt.size_px,
                        self.dpi,
                    );
                }
            }
            BtnId::Size => {
                if let Some(rc) = self.button_rect(BtnId::Size) {
                    let mut pt = POINT { x: rc.left, y: rc.top };
                    ClientToScreen(hwnd, &mut pt);
                    show_popover(
                        self.hinstance,
                        hwnd,
                        PopoverKind::Size,
                        pt,
                        true,
                        self.theme,
                        &self.font_mode,
                        self.fmt.size_px,
                        self.dpi,
                    );
                }
            }
            BtnId::Bullets => {
                toggle_bullet_list(self.edit_hwnd);
                SetFocus(self.edit_hwnd);
                self.refresh_fmt(hwnd);
                self.schedule_save(hwnd);
            }
            BtnId::ClearFmt => {
                clear_selection_formatting(self.edit_hwnd, self.theme.ink);
                SetFocus(self.edit_hwnd);
                self.refresh_fmt(hwnd);
                self.schedule_save(hwnd);
            }
        }
    }

    unsafe fn handle_popover_action(&mut self, hwnd: HWND, action: usize, payload: isize) {
        match action {
            POP_ACT_INK => {
                let color = payload as u32;
                self.active_ink_color = color;
                set_selection_color(self.edit_hwnd, color);
                SetFocus(self.edit_hwnd);
                self.refresh_fmt(hwnd);
                self.schedule_save(hwnd);
            }
            POP_ACT_HIGHLIGHT => {
                let idx = payload as usize;
                if let Some(hl) = HIGHLIGHT_COLORS.get(idx) {
                    set_selection_highlight(self.edit_hwnd, hl.color);
                    SetFocus(self.edit_hwnd);
                    self.schedule_save(hwnd);
                }
            }
            POP_ACT_FONT_SIZE => {
                set_selection_size_twips(self.edit_hwnd, payload as i32);
                SetFocus(self.edit_hwnd);
                self.refresh_fmt(hwnd);
                self.schedule_save(hwnd);
            }
            POP_ACT_THEME => {
                if let Some(t) = THEMES.get(payload as usize) {
                    self.theme = t;
                    self.brushes.rebuild_if_needed(t);
                    apply_win11_rounded_chrome(hwnd, t.border);
                    apply_paper_style(self.edit_hwnd, t, &self.font_mode, false);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    InvalidateRect(self.edit_hwnd, std::ptr::null(), 1);
                    let p = Box::into_raw(Box::new(StylePayload {
                        note_id: self.note_id.clone(),
                        theme: Some(t.id.to_string()),
                        font_mode: None,
                        pinned: None,
                    }));
                    PostMessageW(self.host_hwnd, WM_APP_STICKY_STYLE, 0, p as LPARAM);
                    SetFocus(self.edit_hwnd);
                }
            }
            POP_ACT_FONT_MODE => {
                let mode = if payload == 1 { "serif" } else { "sans" };
                self.font_mode = mode.to_string();
                apply_paper_style(self.edit_hwnd, self.theme, mode, true);
                let p = Box::into_raw(Box::new(StylePayload {
                    note_id: self.note_id.clone(),
                    theme: None,
                    font_mode: Some(mode.to_string()),
                    pinned: None,
                }));
                PostMessageW(self.host_hwnd, WM_APP_STICKY_STYLE, 0, p as LPARAM);
                self.schedule_save(hwnd);
                SetFocus(self.edit_hwnd);
            }
            POP_ACT_OPEN_LIST => {
                self.flush_save(hwnd);
                PostMessageW(self.host_hwnd, WM_APP_STICKY_OPEN_LIST, hwnd as WPARAM, 0);
            }
            POP_ACT_DUPLICATE => {
                self.flush_save(hwnd);
                let boxed = Box::into_raw(Box::new(self.note_id.clone()));
                PostMessageW(self.host_hwnd, WM_APP_STICKY_DUPLICATE, 0, boxed as LPARAM);
            }
            POP_ACT_OPEN_FOLDER => {
                PostMessageW(self.host_hwnd, WM_APP_STICKY_OPEN_FOLDER, 0, 0);
            }
            POP_ACT_TOGGLE_AUTOSTART => {
                PostMessageW(self.host_hwnd, WM_APP_STICKY_TOGGLE_AUTOSTART, 0, 0);
            }
            POP_ACT_DELETE => {
                KillTimer(hwnd, AUTOSAVE_TIMER_ID);
                self.dirty = false;
                let boxed = Box::into_raw(Box::new(self.note_id.clone()));
                PostMessageW(self.host_hwnd, WM_APP_STICKY_DELETE, 0, boxed as LPARAM);
            }
            _ => {}
        }
    }

    fn hover_hint(&self) -> Option<&'static str> {
        match self.hovered? {
            HoverTarget::Button(BtnId::New) => Some("Tab mới (Ctrl+T)"),
            HoverTarget::Button(BtnId::List) => Some("Bảng lưu (Ctrl+L)"),
            HoverTarget::Button(BtnId::Pin) => {
                if self.pinned {
                    Some("Bỏ ghim (Ctrl+P)")
                } else {
                    Some("Ghim nổi (Ctrl+P)")
                }
            }
            HoverTarget::Button(BtnId::More) => Some("Màu giấy & Tùy chọn"),
            HoverTarget::Button(BtnId::Close) => Some("Ẩn xuống khay"),
            HoverTarget::Button(BtnId::Bold) => Some("Tô đậm (Ctrl+B)"),
            HoverTarget::Button(BtnId::Italic) => Some("In nghiêng (Ctrl+I)"),
            HoverTarget::Button(BtnId::Underline) => Some("Gạch chân (Ctrl+U)"),
            HoverTarget::Button(BtnId::Strike) => Some("Gạch ngang"),
            HoverTarget::Button(BtnId::Color) => Some("Màu chữ & Bút nhớ"),
            HoverTarget::Button(BtnId::Size) => Some("Đổi cỡ chữ"),
            HoverTarget::Button(BtnId::Bullets) => Some("Gạch đầu dòng"),
            HoverTarget::Button(BtnId::ClearFmt) => Some("Xóa định dạng chữ"),
            HoverTarget::Tab(_) => Some("Nháy đúp đổi tên tab"),
            HoverTarget::TabClose(_) => Some("Đóng tab (vẫn lưu)"),
        }
    }

    unsafe fn begin_tab_rename(&mut self, hwnd: HWND, tab_idx: usize) {
        self.finish_tab_rename(hwnd, false);
        let Some(tab) = self.tab_layouts.get(tab_idx) else { return };
        let note_id = tab.id.clone();
        let initial_title = tab.title.clone();
        let d = self.dpi;
        let rx = tab.rect.left + scale_dpi(18, d);
        let rw = (tab.close_rect.left - rx - scale_dpi(2, d)).max(scale_dpi(54, d));
        let rh = scale_dpi(20, d);
        let ry = (tab.rect.top + tab.rect.bottom - rh) / 2;

        let edit_cls = to_wide("EDIT");
        let init_w = to_wide(&initial_title);
        let edit = CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            init_w.as_ptr(),
            WS_CHILD | WS_VISIBLE | (ES_AUTOHSCROLL as u32),
            rx,
            ry,
            rw,
            rh,
            hwnd,
            299 as _,
            self.hinstance,
            std::ptr::null(),
        );
        SendMessageW(edit, WM_SETFONT, self.fonts.ui_small_bold as WPARAM, 1);

        // Select all text for instant typing
        const EM_SETSEL: u32 = 0x00B1;
        SendMessageW(edit, EM_SETSEL, 0, -1isize);

        let orig = GetWindowLongPtrW(edit, GWLP_WNDPROC);
        let sub = Box::new(RenameSubclass {
            orig_proc: orig,
            parent: hwnd,
        });
        SetWindowLongPtrW(edit, GWLP_USERDATA, Box::into_raw(sub) as isize);
        SetWindowLongPtrW(edit, GWLP_WNDPROC, rename_edit_proc as *const () as isize);

        self.rename_hwnd = edit;
        self.rename_note_id = Some(note_id);
        SetFocus(edit);
    }

    unsafe fn finish_tab_rename(&mut self, hwnd: HWND, commit: bool) {
        if self.rename_hwnd.is_null() {
            return;
        }
        let edit = self.rename_hwnd;
        self.rename_hwnd = std::ptr::null_mut();
        let note_id = self.rename_note_id.take();

        if commit {
            if let Some(id) = note_id {
                let len = SendMessageW(edit, WM_GETTEXTLENGTH, 0, 0) as usize;
                let mut buf = vec![0u16; len + 2];
                let n = SendMessageW(edit, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as LPARAM) as usize;
                let new_title = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
                let payload = Box::into_raw(Box::new(RenamePayload {
                    note_id: id,
                    new_title,
                }));
                PostMessageW(self.host_hwnd, WM_APP_STICKY_RENAME_TAB, 0, payload as LPARAM);
            }
        }
        DestroyWindow(edit);
        SetFocus(self.edit_hwnd);
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }

    unsafe fn report_bounds(&self, hwnd: HWND, flush: bool) {
        let mut wr: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut wr) != 0 {
            let p = Box::into_raw(Box::new(BoundsPayload {
                x: wr.left,
                y: wr.top,
                w: wr.right - wr.left,
                h: wr.bottom - wr.top,
                flush,
            }));
            PostMessageW(self.host_hwnd, WM_APP_STICKY_BOUNDS, 0, p as LPARAM);
        }
    }
}

unsafe extern "system" fn sticky_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StickyState;

    match msg {
        WM_NCCALCSIZE => {
            if wparam != 0 {
                return 0;
            }
        }
        WM_GETMINMAXINFO => {
            let mmi = lparam as *mut MINMAXINFO;
            if !mmi.is_null() {
                let dpi = if !ptr.is_null() { (*ptr).dpi } else { 96 };
                (*mmi).ptMinTrackSize.x = scale_dpi(400, dpi);
                (*mmi).ptMinTrackSize.y = scale_dpi(300, dpi);
            }
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            if !ptr.is_null() {
                let w = (lparam & 0xFFFF) as i32;
                let h = ((lparam >> 16) & 0xFFFF) as i32;
                (*ptr).layout(w, h);
                (*ptr).report_bounds(hwnd, false);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            return 0;
        }
        WM_MOVE => {
            if !ptr.is_null() {
                (*ptr).report_bounds(hwnd, false);
            }
            return 0;
        }
        WM_EXITSIZEMOVE => {
            if !ptr.is_null() {
                (*ptr).report_bounds(hwnd, true);
            }
            return 0;
        }
        WM_ACTIVATE => {
            if !ptr.is_null() && (wparam & 0xFFFF) as u32 == WA_INACTIVE {
                (*ptr).flush_save(hwnd);
            }
            return 0;
        }
        WM_CLOSE => {
            if !ptr.is_null() {
                (*ptr).flush_save(hwnd);
                PostMessageW((*ptr).host_hwnd, WM_APP_STICKY_OS_CLOSE, 0, 0);
            }
            return 0;
        }
        WM_TIMER => {
            if wparam == AUTOSAVE_TIMER_ID && !ptr.is_null() {
                (*ptr).flush_save(hwnd);
                return 0;
            }
        }
        WM_COMMAND => {
            if !ptr.is_null() {
                let id = (wparam & 0xFFFF) as isize;
                let notif = ((wparam >> 16) & 0xFFFF) as u32;
                if id == EDIT_CTRL_ID && notif == EN_CHANGE {
                    (*ptr).schedule_save(hwnd);
                }
            }
            return 0;
        }
        WM_NOTIFY => {
            if !ptr.is_null() && lparam != 0 {
                let nm = &*(lparam as *const NMHDR);
                if nm.code == EN_SELCHANGE {
                    (*ptr).refresh_fmt(hwnd);
                }
            }
            return 0;
        }
        WM_APP_FMT_CHANGED => {
            if !ptr.is_null() {
                (*ptr).refresh_fmt(hwnd);
                (*ptr).schedule_save(hwnd);
            }
            return 0;
        }
        WM_APP_SHORTCUT_NEW => {
            if !ptr.is_null() {
                (*ptr).handle_button_click(hwnd, BtnId::New);
            }
            return 0;
        }
        WM_APP_SHORTCUT_CLOSE_TAB => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.flush_save(hwnd);
                let boxed = Box::into_raw(Box::new(st.note_id.clone()));
                PostMessageW(st.host_hwnd, WM_APP_STICKY_CLOSE_TAB, 0, boxed as LPARAM);
            }
            return 0;
        }
        WM_APP_SHORTCUT_CYCLE_TAB => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.flush_save(hwnd);
                PostMessageW(st.host_hwnd, WM_APP_STICKY_CYCLE_TAB, wparam, 0);
            }
            return 0;
        }
        WM_APP_SHORTCUT_LIST => {
            if !ptr.is_null() {
                (*ptr).handle_button_click(hwnd, BtnId::List);
            }
            return 0;
        }
        WM_APP_SHORTCUT_PIN => {
            if !ptr.is_null() {
                (*ptr).handle_button_click(hwnd, BtnId::Pin);
            }
            return 0;
        }
        WM_APP_SHORTCUT_SAVE => {
            if !ptr.is_null() {
                (*ptr).dirty = true;
                (*ptr).flush_save(hwnd);
            }
            return 0;
        }
        WM_APP_POPOVER_RESULT => {
            if !ptr.is_null() {
                (*ptr).handle_popover_action(hwnd, wparam, lparam);
            }
            return 0;
        }
        WM_MOUSEWHEEL => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let mut pt = POINT {
                    x: (lparam & 0xFFFF) as i16 as i32,
                    y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                if pt_in_rect(&st.tabs_viewport, pt.x, pt.y) && st.tab_max_scroll > 0 {
                    let delta = ((wparam >> 16) as i16) as i32;
                    st.tab_scroll_x = (st.tab_scroll_x - delta / 2).clamp(0, st.tab_max_scroll);
                    let mut rc: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut rc);
                    st.layout(rc.right - rc.left, rc.bottom - rc.top);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    return 0;
                }
            }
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

                // Empty space on top bar (outside tabs & buttons) = native 144Hz OS drag!
                if pt.y < st.header_h() && st.hit_target(pt.x, pt.y).is_none() {
                    return HTCAPTION as LRESULT;
                }
                return HTCLIENT as LRESULT;
            }
        }
        WM_SETCURSOR => {
            if !ptr.is_null() && (lparam & 0xFFFF) as u32 == HTCLIENT {
                if (*ptr).hovered.is_some() {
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
                let next_hov = st.hit_target(x, y);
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
        WM_MBUTTONUP => {
            // Middle-click on any tab closes it cleanly!
            if !ptr.is_null() {
                let st = &mut *ptr;
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                if let Some(HoverTarget::Tab(idx) | HoverTarget::TabClose(idx)) = st.hit_target(x, y) {
                    if let Some(tab) = st.tab_layouts.get(idx) {
                        let id = tab.id.clone();
                        st.flush_save(hwnd);
                        let boxed = Box::into_raw(Box::new(id));
                        PostMessageW(st.host_hwnd, WM_APP_STICKY_CLOSE_TAB, 0, boxed as LPARAM);
                    }
                }
            }
            return 0;
        }
        WM_CTLCOLOREDIT => {
            if !ptr.is_null() {
                let st = &*ptr;
                if (lparam as HWND) == st.rename_hwnd {
                    let hdc = wparam as windows_sys::Win32::Graphics::Gdi::HDC;
                    SetBkColor(hdc, st.theme.elevated);
                    SetTextColor(hdc, st.theme.ink);
                    return st.brushes.elevated as LRESULT;
                }
            }
        }
        WM_APP_RENAME_COMMIT => {
            if !ptr.is_null() {
                (*ptr).finish_tab_rename(hwnd, true);
            }
            return 0;
        }
        WM_APP_RENAME_CANCEL => {
            if !ptr.is_null() {
                (*ptr).finish_tab_rename(hwnd, false);
            }
            return 0;
        }
        WM_LBUTTONDBLCLK => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                if let Some(HoverTarget::Tab(idx)) = st.hit_target(x, y) {
                    st.begin_tab_rename(hwnd, idx);
                    return 0;
                }
            }
        }
        WM_LBUTTONUP => {
            if !ptr.is_null() {
                let st = &mut *ptr;
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                match st.hit_target(x, y) {
                    Some(HoverTarget::Button(btn_id)) => {
                        st.handle_button_click(hwnd, btn_id);
                    }
                    Some(HoverTarget::Tab(idx)) => {
                        if let Some(tab) = st.tab_layouts.get(idx) {
                            if tab.id != st.note_id {
                                let id = tab.id.clone();
                                st.flush_save(hwnd);
                                let boxed = Box::into_raw(Box::new(id));
                                PostMessageW(st.host_hwnd, WM_APP_STICKY_SELECT_TAB, 0, boxed as LPARAM);
                            } else {
                                SetFocus(st.edit_hwnd);
                            }
                        }
                    }
                    Some(HoverTarget::TabClose(idx)) => {
                        if let Some(tab) = st.tab_layouts.get(idx) {
                            let id = tab.id.clone();
                            st.flush_save(hwnd);
                            let boxed = Box::into_raw(Box::new(id));
                            PostMessageW(st.host_hwnd, WM_APP_STICKY_CLOSE_TAB, 0, boxed as LPARAM);
                        }
                    }
                    None => {}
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

struct RenameSubclass {
    orig_proc: isize,
    parent: HWND,
}

unsafe extern "system" fn rename_edit_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RenameSubclass;
    if ptr.is_null() {
        return 0;
    }
    let sub = &*ptr;

    if msg == WM_KEYDOWN {
        if wparam as u16 == VK_RETURN {
            PostMessageW(sub.parent, WM_APP_RENAME_COMMIT, 0, 0);
            return 0;
        }
        if wparam as u16 == VK_ESCAPE {
            PostMessageW(sub.parent, WM_APP_RENAME_CANCEL, 0, 0);
            return 0;
        }
    } else if msg == WM_KILLFOCUS {
        PostMessageW(sub.parent, WM_APP_RENAME_COMMIT, 0, 0);
    }

    let orig: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(sub.orig_proc);

    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let res = CallWindowProcW(Some(orig), hwnd, msg, wparam, lparam);
        drop(Box::from_raw(ptr));
        return res;
    }

    CallWindowProcW(Some(orig), hwnd, msg, wparam, lparam)
}
