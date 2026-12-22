//! Pure Rust + Win32 Native API UI for DevVault v2 (Bare-Metal).
//! - Double-buffered GDI chrome + virtualized left list + native dark EDIT editor controls.
//! - First Frame rendered before deferred init (tray, hotkey, dark chrome, async writer).
//! - Single-Instance + Tray Resident + Global Hotkey Ctrl+Alt+V (< 1 ms toggle) + Working Set trim.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DT_CENTER, DT_LEFT, DT_RIGHT, EndPaint, HDC, InvalidateRect, PAINTSTRUCT,
    SetBkColor, SetTextColor, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::Controls::EM_SETCUEBANNER;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, SetFocus, TrackMouseEvent,
    TRACKMOUSEEVENT, TME_LEAVE, UnregisterHotKey,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CW_USEDEFAULT, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN,
    GetClientRect, GetCursorPos, GetForegroundWindow, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, GWLP_USERDATA, HICON, IDC_ARROW,
    IMAGE_ICON, IsWindowVisible, LR_DEFAULTSIZE, LR_SHARED, LoadCursorW, LoadImageW,
    MF_SEPARATOR, MF_STRING, MINMAXINFO, MSG, MoveWindow, PostMessageW, PostQuitMessage,
    RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_RESTORE, SW_SHOW, SendMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowTextW, ShowWindow, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_DESTROY, WM_DPICHANGED, WM_ENDSESSION, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_RBUTTONUP, WM_SIZE, WM_VSCROLL, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_CLIENTEDGE,
    WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::gdi::{
    self, ACCENT_SOFT, AMBER_SOFT, BG_CARD, BackBuffer, EMERALD_SOFT, ROSE_SOFT, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY, ThemeGdi, pt_in, rect, s,
};
use crate::store::{self, FLAG_PROMPT, VaultEntry, set_bit};
use crate::win_clip::{
    self, WINDOW_CLASS, WINDOW_TITLE, WM_APP_WAKE, local_timestamp, to_wide,
};

const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_POST_INIT: u32 = WM_APP + 3;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_SETFONT: u32 = 0x0030;
const WM_SETICON: u32 = 0x0080;
const EN_CHANGE: u32 = 0x0300;
const HOTKEY_ID: i32 = 1;

const IDC_SEARCH: usize = 3001;
const IDC_TITLE: usize = 3002;
const IDC_CATEGORY: usize = 3003;
const IDC_BODY: usize = 3004;

const TRAY_SHOW: usize = 4001;
const TRAY_QUIT: usize = 4002;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Commands,
    Prompts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    None,
    Tab(Tab),
    NewItem,
    HideTray,
    Select(usize),
    CopySelected,
    ToggleFav(usize),
    SaveSelected,
    DeleteSelected,
    ToggleFavFilter,
}

struct Hit {
    r: RECT,
    a: Action,
}

struct App {
    hwnd: HWND,
    hinst: HINSTANCE,
    icon: HICON,
    gdi: ThemeGdi,
    back: BackBuffer,
    tray_nid: NOTIFYICONDATAW,
    tray_added: bool,
    quit_flag: bool,

    entries: Vec<VaultEntry>,
    active_tab: Tab,
    fav_only: bool,
    filter_lower: String,
    filtered_idxs: Vec<usize>,
    selected_idx: Option<usize>,
    list_scroll: i32,
    max_scroll: i32,

    ed_search: HWND,
    ed_title: HWND,
    ed_cat: HWND,
    ed_body: HWND,
    editors_ready: bool,
    suppress_change: bool,
    dirty_editor: bool,

    toast: Option<(String, bool, Instant)>,
    hits: Vec<Hit>,
    hover_action: Action,
    tracking_mouse: bool,
    first_frame_us: u64,
    t_start: Instant,
    report_bench: bool,
    start_minimized: bool,
}

#[inline]
unsafe fn get_app(hwnd: HWND) -> Option<&'static mut App> {
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;
    if p.is_null() { None } else { Some(unsafe { &mut *p }) }
}

#[inline]
fn trim_ws() {
    unsafe { let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); }
}

pub fn run_app(start_minimized: bool, t_start: Instant) {
    let report_bench = std::env::args().any(|a| a == "--bench-startup");
    let (entries, initial_hash) = store::load_or_migrate_vault();

    let hinst = unsafe { GetModuleHandleW(null()) };
    let cls_w = to_wide(WINDOW_CLASS);
    let title_w = to_wide(WINDOW_TITLE);

    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls_w.as_ptr(),
        hIconSm: null_mut(),
    };
    unsafe { RegisterClassExW(&wc) };

    let sys_dpi = unsafe { GetDpiForSystem() }.max(96);
    let sx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let win_w = s(1040, sys_dpi).min((sx - 24).max(800));
    let win_h = s(700, sys_dpi).min((sy - 48).max(560));
    let px = if sx > win_w { (sx - win_w) / 2 } else { CW_USEDEFAULT };
    let py = if sy > win_h { (sy - win_h) / 2 } else { CW_USEDEFAULT };

    let hwnd = unsafe {
        CreateWindowExW(
            0, cls_w.as_ptr(), title_w.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            px, py, win_w, win_h,
            null_mut(), null_mut(), hinst, null(),
        )
    };
    if hwnd.is_null() {
        return;
    }

    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let gdi = unsafe { ThemeGdi::new(dpi) };

    let mut app = Box::new(App {
        hwnd,
        hinst,
        icon: null_mut(),
        gdi,
        back: BackBuffer::new(),
        tray_nid: unsafe { zeroed() },
        tray_added: false,
        quit_flag: false,
        entries,
        active_tab: Tab::Commands,
        fav_only: false,
        filter_lower: String::new(),
        filtered_idxs: Vec::with_capacity(64),
        selected_idx: None,
        list_scroll: 0,
        max_scroll: 0,
        ed_search: null_mut(),
        ed_title: null_mut(),
        ed_cat: null_mut(),
        ed_body: null_mut(),
        editors_ready: false,
        suppress_change: false,
        dirty_editor: false,
        toast: None,
        hits: Vec::with_capacity(64),
        hover_action: Action::None,
        tracking_mouse: false,
        first_frame_us: 0,
        t_start,
        report_bench,
        start_minimized,
    });
    app.rebuild_filter();
    app.selected_idx = app.filtered_idxs.first().copied();

    let ptr = Box::into_raw(app);
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize) };

    // First Frame painted BEFORE tray, hotkey, icon decode, DWM, or background writer!
    if !start_minimized {
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
        }
    }
    let ff = t_start.elapsed().as_micros() as u64;
    unsafe {
        (*ptr).first_frame_us = ff;
        if report_bench {
            println!("FIRST_FRAME_US={ff}");
        }
        PostMessageW(hwnd, WM_APP_POST_INIT, initial_hash as usize, 0);
    }

    let mut msg: MSG = unsafe { zeroed() };
    loop {
        if unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } <= 0 {
            break;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let _ = unsafe { Box::from_raw(ptr) };
    store::shutdown_writer();
}

impl App {
    unsafe fn deferred_init(&mut self, initial_hash: u64) {
        store::init_writer(initial_hash);

        let icon = unsafe {
            LoadImageW(self.hinst, 1usize as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE | LR_SHARED) as HICON
        };
        if !icon.is_null() {
            self.icon = icon;
            unsafe {
                SendMessageW(self.hwnd, WM_SETICON, 1, icon as isize);
                SendMessageW(self.hwnd, WM_SETICON, 0, icon as isize);
            }
        }

        if !self.start_minimized {
            unsafe { win_clip::apply_dark_window_chrome(self.hwnd, gdi::BORDER) };
        }

        // Native System Tray (dynamic shell32.dll)
        let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = self.icon;
        for (i, ch) in "DevVault v2 — Ctrl+Alt+V bật nhanh".encode_utf16().take(127).enumerate() {
            nid.szTip[i] = ch;
        }
        if unsafe { win_clip::shell_notify_icon(NIM_ADD, &nid) } {
            self.tray_nid = nid;
            self.tray_added = true;
        }

        // Global Hotkey Ctrl+Alt+V (< 1 ms show/hide!)
        unsafe {
            let _ = RegisterHotKey(self.hwnd, HOTKEY_ID, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'V' as u32);
        }

        unsafe {
            self.ensure_editors();
            self.load_selected_into_editors();
            self.layout_editors();
        }
        if self.start_minimized {
            unsafe { self.back.destroy() };
            trim_ws();
        }
        if self.report_bench {
            println!(
                "STARTUP_REPORT: first_frame_ms={:.2} deferred_init_ms={:.2}",
                self.first_frame_us as f64 / 1000.0,
                self.t_start.elapsed().as_micros() as f64 / 1000.0
            );
        }
        self.invalidate();
    }

    unsafe fn ensure_editors(&mut self) {
        if self.editors_ready { return; }
        let cls = to_wide("EDIT");
        let mk = |id: usize, extra_style: u32| -> HWND {
            unsafe {
                CreateWindowExW(
                    WS_EX_CLIENTEDGE, cls.as_ptr(), null(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | extra_style,
                    0, 0, 10, 10, self.hwnd, id as _, self.hinst, null(),
                )
            }
        };
        self.ed_search = mk(IDC_SEARCH, ES_AUTOHSCROLL as u32);
        self.ed_title = mk(IDC_TITLE, ES_AUTOHSCROLL as u32);
        self.ed_cat = mk(IDC_CATEGORY, ES_AUTOHSCROLL as u32);
        self.ed_body = mk(IDC_BODY, (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32 | WS_VSCROLL);
        unsafe {
            self.apply_editor_fonts();
            let q = to_wide("Tìm nhanh Command / Prompt...");
            SendMessageW(self.ed_search, EM_SETCUEBANNER, 1, q.as_ptr() as isize);
            let t = to_wide("Tiêu đề...");
            SendMessageW(self.ed_title, EM_SETCUEBANNER, 1, t.as_ptr() as isize);
            let c = to_wide("Nhóm (Git, Docker, SQL...)");
            SendMessageW(self.ed_cat, EM_SETCUEBANNER, 1, c.as_ptr() as isize);
        }
        self.editors_ready = true;
    }

    unsafe fn apply_editor_fonts(&self) {
        unsafe {
            SendMessageW(self.ed_search, WM_SETFONT, self.gdi.f_body as usize, 1);
            SendMessageW(self.ed_title, WM_SETFONT, self.gdi.f_body_bold as usize, 1);
            SendMessageW(self.ed_cat, WM_SETFONT, self.gdi.f_body as usize, 1);
            SendMessageW(self.ed_body, WM_SETFONT, self.gdi.f_mono as usize, 1);
        }
    }

    unsafe fn layout_editors(&self) {
        if !self.editors_ready { return; }
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let cw = rc.right - rc.left;
        let ch = rc.bottom - rc.top;
        let dpi = self.gdi.dpi;
        let pad = s(16, dpi);
        let hdr_h = s(56, dpi);
        let list_w = s(310, dpi);
        let search_y = hdr_h + s(12, dpi);
        let search_w = list_w - s(40, dpi);
        unsafe {
            MoveWindow(self.ed_search, pad, search_y, search_w, s(28, dpi), 1);
        }

        let rx = pad + list_w + s(14, dpi);
        let rw = (cw - pad - rx).max(160);
        let ry = hdr_h + s(12, dpi);
        let cat_w = s(150, dpi);
        let title_w = (rw - cat_w - s(8, dpi)).max(100);
        unsafe {
            MoveWindow(self.ed_title, rx, ry + s(24, dpi), title_w, s(28, dpi), 1);
            MoveWindow(self.ed_cat, rx + title_w + s(8, dpi), ry + s(24, dpi), cat_w, s(28, dpi), 1);
            let body_y = ry + s(74, dpi);
            let body_h = (ch - pad - s(48, dpi) - body_y).max(80);
            MoveWindow(self.ed_body, rx, body_y, rw, body_h, 1);
        }
    }

    fn read_edit(&self, h: HWND) -> String {
        if h.is_null() { return String::new(); }
        let len = unsafe { GetWindowTextLengthW(h) };
        if len <= 0 { return String::new(); }
        let mut buf = vec![0u16; (len as usize) + 1];
        let got = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }

    fn set_edit(&self, h: HWND, text: &str) {
        if h.is_null() { return; }
        let w = to_wide(text);
        unsafe { SetWindowTextW(h, w.as_ptr()) };
    }

    fn load_selected_into_editors(&mut self) {
        if !self.editors_ready { return; }
        self.suppress_change = true;
        let data = if let Some(idx) = self.selected_idx
            && let Some(e) = self.entries.get_mut(idx)
        {
            let body = store::load_body_lazy(e).to_string();
            let body_crlf = if body.contains("\r\n") {
                body
            } else {
                body.replace('\n', "\r\n")
            };
            Some((e.title.clone(), e.category.clone(), body_crlf))
        } else {
            None
        };
        if let Some((title, cat, body_crlf)) = data {
            self.set_edit(self.ed_title, &title);
            self.set_edit(self.ed_cat, &cat);
            self.set_edit(self.ed_body, &body_crlf);
        } else {
            self.set_edit(self.ed_title, "");
            self.set_edit(self.ed_cat, "");
            self.set_edit(self.ed_body, "");
        }
        self.dirty_editor = false;
        self.suppress_change = false;
    }

    fn rebuild_filter(&mut self) {
        let want_prompt = self.active_tab == Tab::Prompts;
        self.filtered_idxs.clear();
        for (i, e) in self.entries.iter().enumerate() {
            if e.is_prompt() != want_prompt {
                continue;
            }
            if self.fav_only && !e.is_favorite() {
                continue;
            }
            if !self.filter_lower.is_empty() && !e.search_lower.contains(&self.filter_lower) {
                continue;
            }
            self.filtered_idxs.push(i);
        }
    }

    fn set_toast(&mut self, msg: String, is_err: bool) {
        self.toast = Some((msg, is_err, Instant::now()));
    }

    fn invalidate(&self) {
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    fn save_current_item(&mut self) {
        let Some(idx) = self.selected_idx else { return };
        let title = self.read_edit(self.ed_title).trim().to_string();
        let cat = self.read_edit(self.ed_cat).trim().to_string();
        let body = self.read_edit(self.ed_body).replace("\r\n", "\n");
        if title.is_empty() {
            self.set_toast("Tiêu đề không được để trống.".into(), true);
            self.invalidate();
            return;
        }
        if let Some(e) = self.entries.get_mut(idx) {
            e.title = title;
            e.category = if cat.is_empty() {
                if e.is_prompt() { "Prompt".into() } else { "Custom".into() }
            } else {
                cat
            };
            e.updated_at = local_timestamp();
            e.rebuild_search_and_preview(&body);
            e.body = Some(body.clone());
            store::write_shard_async(e.id.clone(), e.content_hash, body);
        }
        let target_id = self.entries[idx].id.clone();
        store::sort_entries(&mut self.entries);
        store::save_index_async(&self.entries);
        self.rebuild_filter();
        self.selected_idx = self.entries.iter().position(|e| e.id == target_id);
        self.dirty_editor = false;
        self.set_toast("Đã lưu (Async Binary O(1)).".into(), false);
        self.invalidate();
    }

    fn create_new_item(&mut self) {
        let is_prompt = self.active_tab == Tab::Prompts;
        let now = local_timestamp();
        let mut e = VaultEntry {
            id: store::new_id(if is_prompt { "prm" } else { "cmd" }),
            flags: set_bit(0, FLAG_PROMPT, is_prompt),
            content_hash: 0,
            title: if is_prompt { "Prompt mới".into() } else { "Command mới".into() },
            category: if is_prompt { "Prompt".into() } else { "Custom".into() },
            description: String::new(),
            preview: String::new(),
            updated_at: now.clone(),
            created_at: now,
            search_lower: String::new(),
            body: Some(String::new()),
        };
        e.rebuild_search_and_preview("");
        let id = e.id.clone();
        self.entries.insert(0, e);
        store::save_index_async(&self.entries);
        self.rebuild_filter();
        self.selected_idx = self.entries.iter().position(|x| x.id == id);
        self.list_scroll = 0;
        self.load_selected_into_editors();
        unsafe { SetFocus(self.ed_title) };
        self.set_toast("Đã tạo mục mới — nhập xong bấm Lưu.".into(), false);
        self.invalidate();
    }

    fn delete_selected_item(&mut self) {
        let Some(idx) = self.selected_idx else { return };
        if idx >= self.entries.len() { return; }
        let removed = self.entries.remove(idx);
        store::delete_shard_async(removed.id);
        store::save_index_async(&self.entries);
        self.rebuild_filter();
        self.selected_idx = self.filtered_idxs.first().copied();
        self.load_selected_into_editors();
        self.set_toast(format!("Đã xóa: {}", removed.title), false);
        self.invalidate();
    }

    fn copy_selected(&mut self) {
        let body = if self.editors_ready {
            self.read_edit(self.ed_body).replace("\r\n", "\n")
        } else if let Some(idx) = self.selected_idx {
            store::load_body_lazy(&mut self.entries[idx]).to_string()
        } else {
            return;
        };
        if body.trim().is_empty() {
            self.set_toast("Nội dung trống, không có gì để copy.".into(), true);
        } else if win_clip::copy_text_to_clipboard(&body) {
            self.set_toast(format!("Đã copy {} ký tự vào Clipboard!", body.chars().count()), false);
        } else {
            self.set_toast("Không mở được Clipboard.".into(), true);
        }
        self.invalidate();
    }

    unsafe fn hide_to_tray(&mut self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
            self.back.destroy();
        }
        trim_ws();
    }

    unsafe fn show_fast(&mut self) {
        unsafe {
            ShowWindow(self.hwnd, SW_RESTORE);
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    unsafe fn toggle_hotkey(&mut self) {
        let vis = unsafe { IsWindowVisible(self.hwnd) != 0 };
        let fg = unsafe { GetForegroundWindow() == self.hwnd };
        if vis && fg {
            unsafe { self.hide_to_tray() };
        } else {
            unsafe { self.show_fast() };
        }
    }

    unsafe fn handle_action(&mut self, a: Action) {
        match a {
            Action::None => {}
            Action::Tab(t) => {
                if self.active_tab != t {
                    self.active_tab = t;
                    self.list_scroll = 0;
                    self.rebuild_filter();
                    self.selected_idx = self.filtered_idxs.first().copied();
                    self.load_selected_into_editors();
                    self.invalidate();
                }
            }
            Action::NewItem => self.create_new_item(),
            Action::HideTray => unsafe { self.hide_to_tray() },
            Action::ToggleFavFilter => {
                self.fav_only = !self.fav_only;
                self.list_scroll = 0;
                self.rebuild_filter();
                self.invalidate();
            }
            Action::Select(idx) => {
                if self.selected_idx != Some(idx) {
                    self.selected_idx = Some(idx);
                    self.load_selected_into_editors();
                    self.invalidate();
                }
            }
            Action::ToggleFav(idx) => {
                if let Some(e) = self.entries.get_mut(idx) {
                    e.toggle_favorite();
                    e.updated_at = local_timestamp();
                    let id = e.id.clone();
                    store::sort_entries(&mut self.entries);
                    store::save_index_async(&self.entries);
                    self.rebuild_filter();
                    self.selected_idx = self.entries.iter().position(|x| x.id == id);
                    self.invalidate();
                }
            }
            Action::CopySelected => self.copy_selected(),
            Action::SaveSelected => self.save_current_item(),
            Action::DeleteSelected => self.delete_selected_item(),
        }
    }

    unsafe fn paint(&mut self, screen_dc: HDC) {
        let mut rc: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut rc) };
        let cw = rc.right - rc.left;
        let ch = rc.bottom - rc.top;
        if cw <= 0 || ch <= 0 { return; }

        let dpi = self.gdi.dpi;
        let hdc = unsafe { self.back.ensure(screen_dc, cw, ch) };
        self.hits.clear();

        unsafe { self.gdi.fill_rect(hdc, &rc, self.gdi.br_canvas) };

        let pad = s(16, dpi);
        let hdr_h = s(56, dpi);

        // Top Header
        unsafe {
            self.gdi.fill_rect(hdc, &rect(0, 0, cw, hdr_h), self.gdi.br_shell);
            self.gdi.hline(hdc, 0, cw, hdr_h - 1, self.gdi.pen_border);
            self.gdi.text(hdc, "DevVault", &rect(pad, s(12, dpi), pad + s(96, dpi), hdr_h - s(12, dpi)), self.gdi.f_brand, TEXT_PRIMARY, DT_LEFT);
        }

        // Segmented Tabs
        let cmd_cnt = self.entries.iter().filter(|e| !e.is_prompt()).count();
        let prm_cnt = self.entries.iter().filter(|e| e.is_prompt()).count();
        let t1 = rect(pad + s(106, dpi), s(13, dpi), pad + s(238, dpi), hdr_h - s(13, dpi));
        let t2 = rect(t1.right + s(6, dpi), s(13, dpi), t1.right + s(132, dpi), hdr_h - s(13, dpi));
        unsafe {
            self.draw_tab(hdc, t1, &format!("Commands ({cmd_cnt})"), self.active_tab == Tab::Commands, Action::Tab(Tab::Commands));
            self.draw_tab(hdc, t2, &format!("Prompts ({prm_cnt})"), self.active_tab == Tab::Prompts, Action::Tab(Tab::Prompts));
        }

        // Right Header Buttons
        let hide_r = rect(cw - pad - s(102, dpi), s(14, dpi), cw - pad, hdr_h - s(14, dpi));
        let new_r = rect(hide_r.left - s(106, dpi), s(14, dpi), hide_r.left - s(8, dpi), hdr_h - s(14, dpi));
        unsafe {
            self.draw_btn(hdc, new_r, "+ Thêm mới", true, false, Action::NewItem);
            self.draw_btn(hdc, hide_r, "Ẩn khay", false, false, Action::HideTray);
        }

        // Left Sidebar: Search (native EDIT sits at pad, hdr_h+12) + Fav star + Virtualized list
        let list_w = s(310, dpi);
        let fav_btn = rect(pad + list_w - s(32, dpi), hdr_h + s(12, dpi), pad + list_w, hdr_h + s(40, dpi));
        unsafe {
            self.gdi.round_box(
                hdc, &fav_btn, s(6, dpi),
                if self.fav_only { self.gdi.br_accent_tint } else { self.gdi.br_card },
                Some(if self.fav_only { self.gdi.pen_accent } else { self.gdi.pen_border }),
            );
            self.gdi.text(hdc, "★", &fav_btn, self.gdi.f_body_bold, if self.fav_only { AMBER_SOFT } else { TEXT_MUTED }, DT_CENTER);
        }
        self.hits.push(Hit { r: fav_btn, a: Action::ToggleFavFilter });

        let list_r = rect(pad, hdr_h + s(48, dpi), pad + list_w, ch - pad);
        unsafe {
            self.gdi.round_box(hdc, &list_r, s(8, dpi), self.gdi.br_card, Some(self.gdi.pen_border));
        }

        let row_h = s(52, dpi);
        let vis_rows = ((list_r.bottom - list_r.top - s(8, dpi)) / row_h).max(1) as usize;
        self.max_scroll = self.filtered_idxs.len().saturating_sub(vis_rows) as i32;
        self.list_scroll = self.list_scroll.clamp(0, self.max_scroll);

        if self.filtered_idxs.is_empty() {
            unsafe {
                self.gdi.text(
                    hdc, "Không có mục nào khớp.",
                    &rect(list_r.left + s(12, dpi), list_r.top + s(12, dpi), list_r.right - s(12, dpi), list_r.top + s(40, dpi)),
                    self.gdi.f_small, TEXT_MUTED, DT_LEFT,
                );
            }
        } else {
            let mut slice_copy = Vec::with_capacity(vis_rows);
            for &idx in self.filtered_idxs.iter().skip(self.list_scroll as usize).take(vis_rows) {
                let e = &self.entries[idx];
                slice_copy.push((idx, e.title.clone(), e.preview.clone(), e.category.clone(), e.is_favorite(), e.has_vars()));
            }
            for (k, (orig_idx, title, preview, cat, fav, has_vars)) in slice_copy.iter().enumerate() {
                let y = list_r.top + s(4, dpi) + (k as i32) * row_h;
                let rr = rect(list_r.left + s(4, dpi), y, list_r.right - s(4, dpi), y + row_h - s(2, dpi));
                let sel = self.selected_idx == Some(*orig_idx);
                let hov = self.hover_action == Action::Select(*orig_idx);
                if sel || hov {
                    unsafe {
                        self.gdi.round_box(hdc, &rr, s(6, dpi), if sel { self.gdi.br_selected } else { self.gdi.br_hover }, if sel { Some(self.gdi.pen_accent) } else { None });
                    }
                }
                let star_r = rect(rr.right - s(28, dpi), y + s(4, dpi), rr.right - s(4, dpi), y + s(26, dpi));
                unsafe {
                    self.gdi.text(hdc, title, &rect(rr.left + s(10, dpi), y + s(4, dpi), star_r.left, y + s(26, dpi)), self.gdi.f_body_bold, TEXT_PRIMARY, DT_LEFT);
                    self.gdi.text(hdc, if *fav { "★" } else { "☆" }, &star_r, self.gdi.f_small_bold, if *fav { AMBER_SOFT } else { TEXT_MUTED }, DT_CENTER);
                    let sub = if *has_vars { format!("[{}]  ·  {preview}", cat) } else { preview.clone() };
                    self.gdi.text(hdc, &sub, &rect(rr.left + s(10, dpi), y + s(26, dpi), rr.right - s(10, dpi), y + row_h - s(4, dpi)), self.gdi.f_small, TEXT_MUTED, DT_LEFT);
                }
                self.hits.push(Hit { r: rr, a: Action::Select(*orig_idx) });
                self.hits.push(Hit { r: star_r, a: Action::ToggleFav(*orig_idx) });
            }
        }

        // Right Pane Labels & Action Bar (native EDIT boxes sit cleanly inside!)
        let rx = pad + list_w + s(14, dpi);
        let rw = (cw - pad - rx).max(160);
        let ry = hdr_h + s(12, dpi);
        let cat_w = s(150, dpi);
        let title_w = (rw - cat_w - s(8, dpi)).max(100);
        unsafe {
            self.gdi.text(hdc, "Tiêu đề", &rect(rx, ry, rx + title_w, ry + s(20, dpi)), self.gdi.f_small_bold, TEXT_SECONDARY, DT_LEFT);
            self.gdi.text(hdc, "Phân loại", &rect(rx + title_w + s(8, dpi), ry, rx + rw, ry + s(20, dpi)), self.gdi.f_small_bold, TEXT_SECONDARY, DT_LEFT);
            let body_lbl = if self.active_tab == Tab::Prompts { "Nội dung Prompt (hỗ trợ <biến> / [biến])" } else { "Lệnh Command (hỗ trợ <biến> / [biến])" };
            self.gdi.text(hdc, body_lbl, &rect(rx, ry + s(54, dpi), rx + rw, ry + s(72, dpi)), self.gdi.f_small_bold, TEXT_SECONDARY, DT_LEFT);
        }

        // Bottom Action Bar inside Right Pane
        let bar_y = ch - pad - s(38, dpi);
        let b_copy = rect(rx, bar_y, rx + s(142, dpi), bar_y + s(38, dpi));
        let b_save = rect(b_copy.right + s(8, dpi), bar_y, b_copy.right + s(106, dpi), bar_y + s(38, dpi));
        let b_del = rect(b_save.right + s(8, dpi), bar_y, b_save.right + s(84, dpi), bar_y + s(38, dpi));
        unsafe {
            self.draw_btn(hdc, b_copy, "Copy Clipboard", true, false, Action::CopySelected);
            self.draw_btn(hdc, b_save, if self.dirty_editor { "Lưu *" } else { "Lưu" }, false, false, Action::SaveSelected);
            self.draw_btn(hdc, b_del, "Xóa", false, true, Action::DeleteSelected);
        }

        let st_r = rect(b_del.right + s(10, dpi), bar_y, cw - pad, bar_y + s(38, dpi));
        if let Some((msg, is_err, ts)) = &self.toast
            && ts.elapsed() < Duration::from_secs(12)
        {
            unsafe { self.gdi.text(hdc, msg, &st_r, self.gdi.f_small_bold, if *is_err { ROSE_SOFT } else { EMERALD_SOFT }, DT_RIGHT) };
        } else {
            let txt = format!("Sharded Bin · Ctrl+Alt+V · {}µs", self.first_frame_us);
            unsafe { self.gdi.text(hdc, &txt, &st_r, self.gdi.f_small, TEXT_MUTED, DT_RIGHT) };
        }

        unsafe { self.back.blit_to(screen_dc) };
    }

    unsafe fn draw_tab(&mut self, hdc: HDC, r: RECT, label: &str, active: bool, a: Action) {
        let hov = self.hover_action == a;
        let br = if active { self.gdi.br_accent_tint } else if hov { self.gdi.br_card } else { self.gdi.br_shell };
        let pen = if active { Some(self.gdi.pen_accent) } else { None };
        unsafe {
            self.gdi.round_box(hdc, &r, s(6, self.gdi.dpi), br, pen);
            self.gdi.text(hdc, label, &r, self.gdi.f_small_bold, if active { ACCENT_SOFT } else { TEXT_SECONDARY }, DT_CENTER);
        }
        self.hits.push(Hit { r, a });
    }

    unsafe fn draw_btn(&mut self, hdc: HDC, r: RECT, label: &str, primary: bool, danger: bool, a: Action) {
        let hov = self.hover_action == a;
        let (br, pen, col) = if primary {
            (self.gdi.br_accent, None, TEXT_PRIMARY)
        } else if danger {
            (self.gdi.br_rose_tint, if hov { Some(self.gdi.pen_rose) } else { None }, ROSE_SOFT)
        } else {
            (if hov { self.gdi.br_hover } else { self.gdi.br_card }, Some(self.gdi.pen_border), TEXT_PRIMARY)
        };
        unsafe {
            self.gdi.round_box(hdc, &r, s(6, self.gdi.dpi), br, pen);
            self.gdi.text(hdc, label, &r, self.gdi.f_small_bold, col, DT_CENTER);
        }
        self.hits.push(Hit { r, a });
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<Action> {
        for h in self.hits.iter().rev() {
            if pt_in(&h.r, x, y) {
                return Some(h.a);
            }
        }
        None
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_GETMINMAXINFO => {
            let mmi = lp as *mut MINMAXINFO;
            if !mmi.is_null() {
                let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
                unsafe {
                    (*mmi).ptMinTrackSize.x = s(860, dpi);
                    (*mmi).ptMinTrackSize.y = s(560, dpi);
                }
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if let Some(app) = unsafe { get_app(hwnd) } {
                unsafe { app.paint(hdc) };
            }
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_SIZE => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                unsafe { app.layout_editors() };
                app.invalidate();
            }
            0
        }
        WM_DPICHANGED => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let new_dpi = (wp & 0xFFFF) as u32;
                unsafe {
                    app.gdi.rebuild_for_dpi(new_dpi.max(96));
                    app.apply_editor_fonts();
                }
                let sug = lp as *const RECT;
                if !sug.is_null() {
                    let r = unsafe { *sug };
                    unsafe { MoveWindow(hwnd, r.left, r.top, r.right - r.left, r.bottom - r.top, 1) };
                }
                unsafe { app.layout_editors() };
                app.invalidate();
            }
            0
        }
        WM_CTLCOLOREDIT => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let hdc = wp as HDC;
                unsafe {
                    SetTextColor(hdc, TEXT_PRIMARY);
                    SetBkColor(hdc, BG_CARD as COLORREF);
                }
                return app.gdi.br_card as LRESULT;
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as usize;
            let code = ((wp >> 16) & 0xFFFF) as u32;
            if let Some(app) = unsafe { get_app(hwnd) } {
                if code == EN_CHANGE && !app.suppress_change {
                    if id == IDC_SEARCH {
                        app.filter_lower = app.read_edit(app.ed_search).trim().to_ascii_lowercase();
                        app.list_scroll = 0;
                        app.rebuild_filter();
                        app.invalidate();
                    } else if id == IDC_TITLE || id == IDC_CATEGORY || id == IDC_BODY {
                        if !app.dirty_editor {
                            app.dirty_editor = true;
                            app.invalidate();
                        }
                    }
                    return 0;
                }
                match id {
                    TRAY_SHOW => unsafe { app.show_fast() },
                    TRAY_QUIT => {
                        app.quit_flag = true;
                        unsafe { DestroyWindow(hwnd) };
                    }
                    _ => {}
                }
            }
            0
        }
        WM_MOUSEMOVE => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let x = (lp & 0xFFFF) as i16 as i32;
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                if !app.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    unsafe { TrackMouseEvent(&mut tme) };
                    app.tracking_mouse = true;
                }
                let next = app.hit_test(x, y).unwrap_or(Action::None);
                if next != app.hover_action {
                    app.hover_action = next;
                    app.invalidate();
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                app.tracking_mouse = false;
                if app.hover_action != Action::None {
                    app.hover_action = Action::None;
                    app.invalidate();
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let x = (lp & 0xFFFF) as i16 as i32;
                let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
                if let Some(a) = app.hit_test(x, y) {
                    unsafe { app.handle_action(a) };
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                let d = ((wp >> 16) & 0xFFFF) as i16 as i32;
                let step = if d > 0 { -2 } else { 2 };
                app.list_scroll = (app.list_scroll + step).clamp(0, app.max_scroll);
                app.invalidate();
            }
            0
        }
        WM_APP_TRAY => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                match (lp & 0xFFFF) as u32 {
                    windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP | WM_LBUTTONDBLCLK => unsafe { app.show_fast() },
                    WM_RBUTTONUP => {
                        let m = unsafe { CreatePopupMenu() };
                        if !m.is_null() {
                            let s1 = to_wide("Mở DevVault  (Ctrl+Alt+V)");
                            let s2 = to_wide("Thoát hẳn");
                            unsafe {
                                AppendMenuW(m, MF_STRING, TRAY_SHOW, s1.as_ptr());
                                AppendMenuW(m, MF_SEPARATOR, 0, null());
                                AppendMenuW(m, MF_STRING, TRAY_QUIT, s2.as_ptr());
                                let mut pt: POINT = zeroed();
                                GetCursorPos(&mut pt);
                                SetForegroundWindow(hwnd);
                                TrackPopupMenu(m, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, null());
                                DestroyMenu(m);
                            }
                        }
                    }
                    _ => {}
                }
            }
            0
        }
        WM_HOTKEY => {
            if wp as i32 == HOTKEY_ID && let Some(app) = unsafe { get_app(hwnd) } {
                unsafe { app.toggle_hotkey() };
            }
            0
        }
        WM_APP_WAKE => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                unsafe { app.show_fast() };
            }
            0
        }
        WM_APP_POST_INIT => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                unsafe { app.deferred_init(wp as u64) };
            }
            0
        }
        WM_CLOSE => {
            if let Some(app) = unsafe { get_app(hwnd) } && !app.quit_flag {
                unsafe { app.hide_to_tray() };
                return 0;
            }
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_ENDSESSION => {
            if wp != 0 {
                store::shutdown_writer();
            }
            0
        }
        WM_DESTROY => {
            if let Some(app) = unsafe { get_app(hwnd) } {
                unsafe {
                    let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
                    if app.tray_added {
                        let _ = win_clip::shell_notify_icon(NIM_DELETE, &app.tray_nid);
                        app.tray_added = false;
                    }
                    app.back.destroy();
                    app.gdi.destroy();
                }
            }
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_VSCROLL => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
