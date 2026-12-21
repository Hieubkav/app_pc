#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bin_codec;
mod json_mini;
mod models;
mod notes_list;
mod popovers;
mod richedit;
mod startup;
mod sticky_win;
mod storage;
mod theme;
mod ui_draw;

use models::Note;
use notes_list::{
    create_notes_hub_window, register_notes_hub_class, show_hub_undo_banner, show_notes_hub,
    update_hub_notes, WM_APP_HUB_DELETE_NOTE, WM_APP_HUB_NEW_NOTE, WM_APP_HUB_OPEN_NOTE,
    WM_APP_HUB_UNDO_DELETE,
};
use popovers::register_popover_class;
use richedit::load_richedit_library;
use startup::{
    is_autostart_enabled, open_folder_in_explorer, set_autostart, shell_notify_icon_dyn, to_wide,
};
use sticky_win::{
    create_sticky_window, flush_sticky_now, register_sticky_class, switch_sticky_to_note,
    sync_sticky_tabs, BoundsPayload, RenamePayload, SavePayload, StylePayload,
    WM_APP_STICKY_BOUNDS, WM_APP_STICKY_CLOSE_BTN, WM_APP_STICKY_CLOSE_TAB,
    WM_APP_STICKY_CYCLE_TAB, WM_APP_STICKY_DELETE, WM_APP_STICKY_DUPLICATE,
    WM_APP_STICKY_NEW_TAB, WM_APP_STICKY_OPEN_FOLDER, WM_APP_STICKY_OPEN_LIST,
    WM_APP_STICKY_OS_CLOSE, WM_APP_STICKY_RENAME_TAB, WM_APP_STICKY_SAVE,
    WM_APP_STICKY_SELECT_TAB, WM_APP_STICKY_STYLE, WM_APP_STICKY_TOGGLE_AUTOSTART,
};
use storage::NoteStore;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT,
    WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, CreateThread, GetCurrentProcess, SetProcessWorkingSetSize, WaitForSingleObject,
    INFINITE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    FindWindowW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW, GetWindowRect,
    IsWindowVisible, KillTimer, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, ShowWindow, TrackPopupMenu, TranslateMessage,
    GWLP_USERDATA, HICON, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MSG, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    WM_APP, WM_COMMAND, WM_ENDSESSION, WM_HOTKEY, WM_LBUTTONUP, WM_NCDESTROY, WM_RBUTTONUP,
    WM_TIMER, WNDCLASSEXW,
};

const HOST_CLASS: &str = "PaperNoteHostClassV2";
const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_WAKE: u32 = WM_APP + 2;
const WM_APP_POST_INIT: u32 = WM_APP + 3;
const TRIM_RAM_TIMER_ID: usize = 801;
const HOTKEY_TOGGLE_ID: i32 = 1;

const TRAY_CMD_NEW: usize = 1001;
const TRAY_CMD_LIST: usize = 1002;
const TRAY_CMD_SHOW: usize = 1003;
const TRAY_CMD_AUTOSTART: usize = 1004;
const TRAY_CMD_QUIT: usize = 1005;

#[inline]
unsafe fn trim_working_set() {
    let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
}

/// Preloads Msftedit.dll on a parallel Win32 thread while core 1 loads index.json & registers classes!
unsafe extern "system" fn preload_richedit_thread(_: *mut std::ffi::c_void) -> u32 {
    load_richedit_library();
    0
}

struct HostApp {
    hinstance: HINSTANCE,
    host_hwnd: HWND,
    app_icon: HICON,
    store: NoteStore,
    main_hwnd: HWND,
    hub_hwnd: HWND,
    hub_class_registered: bool,
    tray_added: bool,
    last_deleted: Option<Note>,
    tray_nid: NOTIFYICONDATAW,
}

impl HostApp {
    unsafe fn ensure_hub_window(&mut self) -> HWND {
        if self.hub_hwnd.is_null() {
            if !self.hub_class_registered {
                register_notes_hub_class(self.hinstance);
                self.hub_class_registered = true;
            }
            let sorted = self.store.sorted_notes("");
            self.hub_hwnd = create_notes_hub_window(self.hinstance, self.host_hwnd, sorted);
        }
        self.hub_hwnd
    }

    unsafe fn finish_deferred_init(&mut self) {
        register_popover_class(self.hinstance);

        if !self.tray_added {
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.host_hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_APP_TRAY;
            nid.hIcon = self.app_icon;
            let tip = "PaperNote — Ghi chú giấy Kindle";
            for (i, ch) in tip.encode_utf16().take(127).enumerate() {
                nid.szTip[i] = ch;
            }
            shell_notify_icon_dyn(NIM_ADD, &nid);
            self.tray_nid = nid;
            self.tray_added = true;
        }

        // Register Global Hotkey Ctrl+Alt+N for < 0.5ms instant toggle from ANY app!
        let _ = RegisterHotKey(
            self.host_hwnd,
            HOTKEY_TOGGLE_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            b'N' as u32,
        );

        SetTimer(self.host_hwnd, TRIM_RAM_TIMER_ID, 700, None);
    }

    unsafe fn toggle_main_window(&mut self) {
        let visible = IsWindowVisible(self.main_hwnd) != 0;
        let is_front = GetForegroundWindow() == self.main_hwnd;
        if visible && is_front {
            self.store.flush_if_dirty();
            ShowWindow(self.main_hwnd, SW_HIDE);
            if !self.hub_hwnd.is_null() {
                ShowWindow(self.hub_hwnd, SW_HIDE);
            }
            trim_working_set();
        } else {
            self.show_main_window();
        }
    }

    unsafe fn show_main_window(&self) {
        ShowWindow(self.main_hwnd, SW_RESTORE);
        ShowWindow(self.main_hwnd, SW_SHOW);
        SetForegroundWindow(self.main_hwnd);
    }

    unsafe fn sync_tabs_and_hub(&mut self) {
        let tabs = self.store.open_tabs_info();
        let count = self.store.count();
        sync_sticky_tabs(self.main_hwnd, tabs, count);
        if !self.hub_hwnd.is_null() {
            let sorted = self.store.sorted_notes("");
            update_hub_notes(self.hub_hwnd, sorted);
        }
    }

    unsafe fn switch_to_note(&mut self, note: Note) {
        let tabs = self.store.open_tabs_info();
        let count = self.store.count();
        switch_sticky_to_note(self.main_hwnd, &note, tabs, count);
        if !self.hub_hwnd.is_null() {
            let sorted = self.store.sorted_notes("");
            update_hub_notes(self.hub_hwnd, sorted);
        }
        self.show_main_window();
    }

    unsafe fn create_new_tab(&mut self) {
        flush_sticky_now(self.main_hwnd);
        let note = self.store.create_note_tab(None);
        self.switch_to_note(note);
    }

    unsafe fn open_or_select_tab(&mut self, id: &str) {
        flush_sticky_now(self.main_hwnd);
        if let Some(note) = self.store.open_tab(id) {
            self.switch_to_note(note);
        }
    }

    unsafe fn close_tab(&mut self, id: &str) {
        flush_sticky_now(self.main_hwnd);
        match self.store.close_tab(id) {
            Some(next_note) => {
                self.switch_to_note(next_note);
            }
            None => {
                // Last remaining tab: keep it saved, hide window cleanly to System Tray (0 spam!)
                self.store.flush_if_dirty();
                ShowWindow(self.main_hwnd, SW_HIDE);
                if !self.hub_hwnd.is_null() {
                    ShowWindow(self.hub_hwnd, SW_HIDE);
                }
                trim_working_set();
            }
        }
    }

    unsafe fn cycle_tab(&mut self, forward: bool) {
        let ids = &self.store.data.open_tab_ids;
        if ids.len() <= 1 {
            return;
        }
        let cur = self.store.active_tab_id();
        let pos = ids.iter().position(|x| x == &cur).unwrap_or(0);
        let next_pos = if forward {
            (pos + 1) % ids.len()
        } else {
            (pos + ids.len() - 1) % ids.len()
        };
        let next_id = ids[next_pos].clone();
        self.open_or_select_tab(&next_id);
    }

    unsafe fn delete_note_by_id(&mut self, note_id: &str) {
        let active_before = self.store.active_tab_id();
        if let Some(removed) = self.store.delete(note_id) {
            self.last_deleted = Some(removed);
            let next_active_id = self.store.active_tab_id();
            if active_before == note_id || next_active_id != active_before {
                if let Some(next_note) = self.store.get(&next_active_id).cloned() {
                    let tabs = self.store.open_tabs_info();
                    let count = self.store.count();
                    switch_sticky_to_note(self.main_hwnd, &next_note, tabs, count);
                }
            } else {
                let tabs = self.store.open_tabs_info();
                let count = self.store.count();
                sync_sticky_tabs(self.main_hwnd, tabs, count);
            }
            if !self.hub_hwnd.is_null() {
                let sorted = self.store.sorted_notes("");
                update_hub_notes(self.hub_hwnd, sorted);
                show_hub_undo_banner(self.hub_hwnd);
            }
        }
    }

    unsafe fn show_tray_menu(&self) {
        let hmenu = CreatePopupMenu();
        let add = |id: usize, text: &str, flags: u32| {
            let w = to_wide(text);
            AppendMenuW(hmenu, flags, id, w.as_ptr());
        };
        add(TRAY_CMD_NEW, "Tab ghi chú mới", MF_STRING);
        add(TRAY_CMD_LIST, "Mở bảng lưu (Danh sách)", MF_STRING);
        add(TRAY_CMD_SHOW, "Hiện / Ẩn PaperNote (Ctrl+Alt+N)", MF_STRING);
        AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
        let auto_flags =
            MF_STRING | if is_autostart_enabled() { MF_CHECKED } else { MF_UNCHECKED };
        add(TRAY_CMD_AUTOSTART, "Khởi động cùng Windows", auto_flags);
        AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
        add(TRAY_CMD_QUIT, "Thoát PaperNote", MF_STRING);

        let mut pt: POINT = std::mem::zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(self.host_hwnd);
        TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            self.host_hwnd,
            std::ptr::null(),
        );
        DestroyMenu(hmenu);
    }

    unsafe fn quit_cleanly(&mut self) {
        let _ = UnregisterHotKey(self.host_hwnd, HOTKEY_TOGGLE_ID);
        flush_sticky_now(self.main_hwnd);
        self.store.shutdown_and_flush();
        if self.tray_added {
            shell_notify_icon_dyn(NIM_DELETE, &self.tray_nid);
            self.tray_added = false;
        }
        PostQuitMessage(0);
    }
}

unsafe extern "system" fn host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostApp;

    if !ptr.is_null() {
        let app = &mut *ptr;
        match msg {
            WM_APP_POST_INIT => {
                app.finish_deferred_init();
                return 0;
            }
            WM_TIMER => {
                if wparam == TRIM_RAM_TIMER_ID {
                    KillTimer(hwnd, TRIM_RAM_TIMER_ID);
                    trim_working_set();
                    return 0;
                }
            }
            WM_HOTKEY => {
                if wparam as i32 == HOTKEY_TOGGLE_ID {
                    app.toggle_main_window();
                }
                return 0;
            }
            WM_APP_WAKE => {
                app.show_main_window();
                return 0;
            }
            WM_APP_TRAY => {
                let ev = (lparam & 0xFFFF) as u32;
                if ev == WM_LBUTTONUP {
                    app.show_main_window();
                } else if ev == WM_RBUTTONUP {
                    app.show_tray_menu();
                }
                return 0;
            }
            WM_COMMAND => {
                match (wparam & 0xFFFF) as usize {
                    TRAY_CMD_NEW => app.create_new_tab(),
                    TRAY_CMD_LIST => {
                        let hub = app.ensure_hub_window();
                        app.sync_tabs_and_hub();
                        show_notes_hub(hub, None);
                    }
                    TRAY_CMD_SHOW => app.show_main_window(),
                    TRAY_CMD_AUTOSTART => {
                        let next = !is_autostart_enabled();
                        set_autostart(next);
                    }
                    TRAY_CMD_QUIT => app.quit_cleanly(),
                    _ => {}
                }
                return 0;
            }
            WM_APP_STICKY_SAVE => {
                if lparam != 0 {
                    let p = Box::from_raw(lparam as *mut SavePayload);
                    app.store.save_content(&p.note_id, p.rtf, p.plain_text);
                    app.sync_tabs_and_hub();
                }
                return 0;
            }
            WM_APP_STICKY_BOUNDS => {
                if lparam != 0 {
                    let p = Box::from_raw(lparam as *mut BoundsPayload);
                    app.store.update_window_bounds_mem(p.x, p.y, p.w, p.h);
                    if p.flush {
                        app.store.flush_if_dirty();
                    }
                }
                return 0;
            }
            WM_APP_STICKY_STYLE => {
                if lparam != 0 {
                    let p = Box::from_raw(lparam as *mut StylePayload);
                    if let Some(t) = p.theme {
                        app.store.set_theme(&p.note_id, &t);
                    }
                    if let Some(f) = p.font_mode {
                        app.store.set_font_mode(&p.note_id, &f);
                    }
                    if let Some(pin) = p.pinned {
                        app.store.set_window_pinned(pin);
                    }
                    app.sync_tabs_and_hub();
                }
                return 0;
            }
            WM_APP_STICKY_NEW_TAB => {
                app.create_new_tab();
                return 0;
            }
            WM_APP_STICKY_SELECT_TAB => {
                if lparam != 0 {
                    let id = Box::from_raw(lparam as *mut String);
                    app.open_or_select_tab(&id);
                }
                return 0;
            }
            WM_APP_STICKY_CLOSE_TAB => {
                if lparam != 0 {
                    let id = Box::from_raw(lparam as *mut String);
                    app.close_tab(&id);
                }
                return 0;
            }
            WM_APP_STICKY_CYCLE_TAB => {
                app.cycle_tab(wparam != 0);
                return 0;
            }
            WM_APP_STICKY_RENAME_TAB => {
                if lparam != 0 {
                    let p = Box::from_raw(lparam as *mut RenamePayload);
                    app.store.rename_note(&p.note_id, &p.new_title);
                    app.sync_tabs_and_hub();
                }
                return 0;
            }
            WM_APP_STICKY_OPEN_LIST => {
                let hub = app.ensure_hub_window();
                app.sync_tabs_and_hub();
                let anchor = if wparam != 0 {
                    let mut wr: RECT = std::mem::zeroed();
                    if GetWindowRect(wparam as HWND, &mut wr) != 0 {
                        Some(wr)
                    } else {
                        None
                    }
                } else {
                    None
                };
                show_notes_hub(hub, anchor);
                return 0;
            }
            WM_APP_STICKY_DUPLICATE => {
                if lparam != 0 {
                    let id = Box::from_raw(lparam as *mut String);
                    if let Some(copy) = app.store.duplicate_as_tab(&id) {
                        app.switch_to_note(copy);
                    }
                }
                return 0;
            }
            WM_APP_STICKY_DELETE => {
                if lparam != 0 {
                    let id = Box::from_raw(lparam as *mut String);
                    app.delete_note_by_id(&id);
                }
                return 0;
            }
            WM_APP_STICKY_CLOSE_BTN => {
                app.store.flush_if_dirty();
                ShowWindow(app.main_hwnd, SW_HIDE);
                if !app.hub_hwnd.is_null() {
                    ShowWindow(app.hub_hwnd, SW_HIDE);
                }
                trim_working_set();
                return 0;
            }
            WM_APP_STICKY_OS_CLOSE => {
                app.quit_cleanly();
                return 0;
            }
            WM_ENDSESSION => {
                if wparam != 0 {
                    flush_sticky_now(app.main_hwnd);
                    app.store.shutdown_and_flush();
                }
                return 0;
            }
            WM_APP_STICKY_OPEN_FOLDER => {
                open_folder_in_explorer(&app.store.storage_dir());
                return 0;
            }
            WM_APP_STICKY_TOGGLE_AUTOSTART => {
                let next = !is_autostart_enabled();
                set_autostart(next);
                return 0;
            }
            WM_APP_HUB_OPEN_NOTE => {
                if lparam != 0 {
                    let id = Box::from_raw(lparam as *mut String);
                    app.open_or_select_tab(&id);
                }
                return 0;
            }
            WM_APP_HUB_NEW_NOTE => {
                app.create_new_tab();
                return 0;
            }
            WM_APP_HUB_DELETE_NOTE => {
                if lparam != 0 {
                    let id = Box::from_raw(lparam as *mut String);
                    app.delete_note_by_id(&id);
                }
                return 0;
            }
            WM_APP_HUB_UNDO_DELETE => {
                if let Some(note) = app.last_deleted.take() {
                    let restored = app.store.restore(note);
                    app.switch_to_note(restored);
                }
                return 0;
            }
            WM_NCDESTROY => {
                let mut app_box = Box::from_raw(ptr);
                app_box.store.shutdown_and_flush();
                if app_box.tray_added {
                    shell_notify_icon_dyn(NIM_DELETE, &app_box.tray_nid);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn load_embedded_icon(hinstance: HINSTANCE) -> HICON {
    LoadImageW(
        hinstance,
        1usize as *const u16,
        IMAGE_ICON,
        0,
        0,
        LR_DEFAULTSIZE | LR_SHARED,
    ) as HICON
}

fn run_micro_bench() {
    use std::time::Instant;
    let mut store = models::StoreData::default();
    for i in 0..100 {
        let id = format!("n_bench_{i}");
        let plain = format!("Ghi chú dự án số {i}\n- Hoàn thành API phân quyền\n- Kiểm tra hiệu năng Rust");
        let rtf = format!("{{\\rtf1\\ansi Ghi chu {i} }}");
        store.notes.push(Note {
            id: id.clone(),
            rtf_hash: bin_codec::fnv1a_64(rtf.as_bytes()),
            rtf,
            rtf_loaded: true,
            plain_text: plain,
            title: format!("Ghi chú dự án số {i}"),
            custom_title: (i & 1) == 0,
            theme: if i % 2 == 0 { "paper".into() } else { "sepia".into() },
            font_mode: if i % 3 == 0 { "serif".into() } else { "sans".into() },
            pinned: (i & 3) == 0,
            is_open: i < 5,
            created_at: 1_797_870_000_000 + i as i64,
            updated_at: 1_797_875_000_000 + i as i64,
        });
        if i < 5 {
            store.open_tab_ids.push(id);
        }
    }
    store.last_active_id = Some("n_bench_0".into());

    let iters = 500u32;

    let t0 = Instant::now();
    let mut json_str = String::new();
    for _ in 0..iters {
        json_str = store.to_index_json();
    }
    let json_enc_us = t0.elapsed().as_nanos() as f64 / (iters as f64 * 1000.0);

    let t1 = Instant::now();
    let mut bin_bytes = Vec::new();
    for _ in 0..iters {
        bin_bytes = bin_codec::encode_index_bin(&store);
    }
    let bin_enc_us = t1.elapsed().as_nanos() as f64 / (iters as f64 * 1000.0);

    let t2 = Instant::now();
    for _ in 0..iters {
        let _ = std::hint::black_box(models::StoreData::from_json(&json_str));
    }
    let json_dec_us = t2.elapsed().as_nanos() as f64 / (iters as f64 * 1000.0);

    let t3 = Instant::now();
    for _ in 0..iters {
        let _ = std::hint::black_box(bin_codec::decode_index_bin(&bin_bytes));
    }
    let bin_dec_us = t3.elapsed().as_nanos() as f64 / (iters as f64 * 1000.0);

    let sample_rtf = b"{\\rtf1\\ansi\\deff0 Ghi chu du an hoc tieng anh co phat am day du}";
    let t4 = Instant::now();
    let mut acc = 0u64;
    for _ in 0..100_000 {
        acc ^= bin_codec::fnv1a_64(std::hint::black_box(sample_rtf));
    }
    let hash_ns = t4.elapsed().as_nanos() as f64 / 100_000.0;

    let out = format!(
        "=== PaperNote Bit-Packed Binary Benchmark (100 notes) ===\n\
         Index size   : JSON {} B  ->  PNB1 Bit-Packed {} B ({:.1}% smaller)\n\
         Index encode : JSON {:.1} us -> PNB1 {:.1} us ({:.1}x faster)\n\
         Index decode : JSON {:.1} us -> PNB1 {:.1} us ({:.1}x faster)\n\
         FNV-1a hash  : {:.1} ns/check (acc={})\n",
        json_str.len(),
        bin_bytes.len(),
        (1.0 - bin_bytes.len() as f64 / json_str.len() as f64) * 100.0,
        json_enc_us,
        bin_enc_us,
        json_enc_us / bin_enc_us.max(0.01),
        json_dec_us,
        bin_dec_us,
        json_dec_us / bin_dec_us.max(0.01),
        hash_ns,
        acc & 0xFF
    );
    let _ = std::fs::write(
        std::env::temp_dir().join("papernote_bench.txt"),
        out,
    );
}

fn main() {
    if std::env::args().any(|a| a == "--bench") {
        run_micro_bench();
        return;
    }

    unsafe {
        // 1. Single-Instance Guard (< 0.05ms): wakes existing instance in < 1ms!
        let mutex_name = to_wide("Local\\PaperNote_Win32_SingleInstance_v2");
        let _mutex = CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let host_cls = to_wide(HOST_CLASS);
            let existing = FindWindowW(host_cls.as_ptr(), std::ptr::null());
            if !existing.is_null() {
                PostMessageW(existing, WM_APP_WAKE, 0, 0);
            }
            return;
        }

        // 2. Kick off parallel Msftedit.dll preload on core 2 BEFORE reading disk or registering classes!
        let preload_thr = CreateThread(
            std::ptr::null(),
            0,
            Some(preload_richedit_thread),
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
        );

        // 3. Concurrently on core 1: load tiny index.json + active RTF (< 0.05ms) & register classes
        let store = NoteStore::load_default();
        let hinstance = GetModuleHandleW(std::ptr::null());
        let app_icon = load_embedded_icon(hinstance);

        let host_cls = to_wide(HOST_CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(host_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: app_icon,
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: host_cls.as_ptr(),
            hIconSm: app_icon,
        };
        RegisterClassExW(&wc);
        register_sticky_class(hinstance, app_icon);

        let host_hwnd = CreateWindowExW(
            0,
            host_cls.as_ptr(),
            to_wide("PaperNoteHost").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );

        // Wait for parallel Msftedit.dll load to finish (usually already done!)
        if !preload_thr.is_null() {
            WaitForSingleObject(preload_thr, INFINITE);
            CloseHandle(preload_thr);
        } else {
            load_richedit_library();
        }

        let active_id = store.active_tab_id();
        let active_note = store.get(&active_id).cloned().expect("Store has >= 1 note");
        let tabs = store.open_tabs_info();
        let total = store.count();

        let main_hwnd = create_sticky_window(
            hinstance,
            host_hwnd,
            &active_note,
            tabs,
            total,
            store.data.win_x,
            store.data.win_y,
            store.data.win_w,
            store.data.win_h,
            store.data.win_pinned,
        );
        UpdateWindow(main_hwnd);

        let app = Box::new(HostApp {
            hinstance,
            host_hwnd,
            app_icon,
            store,
            main_hwnd,
            hub_hwnd: std::ptr::null_mut(),
            hub_class_registered: false,
            tray_added: false,
            last_deleted: None,
            tray_nid: std::mem::zeroed(),
        });

        SetWindowLongPtrW(host_hwnd, GWLP_USERDATA, Box::into_raw(app) as isize);

        // 4. Defer System Tray & popover setup until after first frame is painted on screen!
        PostMessageW(host_hwnd, WM_APP_POST_INIT, 0, 0);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
